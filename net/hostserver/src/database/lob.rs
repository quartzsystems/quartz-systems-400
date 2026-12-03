// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! LOB locators of a connection, as the primary keeps them (trace
//! `database/lob`). A LOB column or marker larger than the client's LOB
//! threshold travels as a 4-byte handle: a result row's value is held
//! here when the row is fetched (the catalog's `DBCLOB` column too), a
//! marker's locator is made when the statement is described and the
//! client writes the value to it in pieces (write LOB data, `0x1817`)
//! before it executes. Retrieve LOB data (`0x1816`) reads a piece, free
//! LOB (`0x1819`) lets one go.
//!
//! A handle is the slot number times 256 plus how many times the slot
//! was taken before (`0x100`, `0x200`, then `0x101` when slot 1 is
//! taken again); the lowest free slot goes first, and a null value
//! takes a slot and gives it back at once. A LOB's bytes are kept as
//! the client sees them (a `CLOB` in its CCSID, a `DBCLOB` in UTF-16),
//! so a piece is a slice; offsets and sizes count characters.

use std::collections::BTreeSet;

use hostsvr::frame::Param;
use sql::value::Value;

use super::types::{ColType, lob_bytes, lob_value};
use crate::reply;

/// Request parameters.
pub mod req {
    /// The locator handle.
    pub const LOCATOR: u16 = 0x3818;
    /// Characters wanted or written.
    pub const SIZE: u16 = 0x3819;
    /// The first character, from 0.
    pub const OFFSET: u16 = 0x381A;
    /// Whether the reply gives the LOB's current length (`'1'`).
    pub const CURRENT_LENGTH: u16 = 0x3821;
    /// Write: `'0'` ends the LOB after the data written, `'1'` keeps
    /// what follows.
    pub const TRUNCATE: u16 = 0x3822;
    /// Write: the data (CCSID, length in bytes, the bytes).
    pub const DATA: u16 = 0x381D;
}

/// The reply's data: CCSID, length in characters, the bytes.
const DATA: u16 = 0x380F;
/// The reply's current length: the length field's size (4), then it.
const LENGTH: u16 = 0x3810;

/// The most bytes one connection's locators hold; past it a new
/// locator is refused (SQL0904).
const MAX_BYTES: usize = 512 << 20;

/// Who a locator belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// A marker of the statement in a request parameter block: it
    /// lives as long as the statement.
    Marker(u16),
    /// A value of a row fetched on a request parameter block: it lives
    /// to the end of the unit of work, or the cursor's close when the
    /// connection commits each statement.
    Row(u16),
}

/// A refusal: SQLCODE and SQLSTATE.
pub type Refusal = (i32, &'static str);

/// SQL0423: not a live locator.
pub const NOT_VALID: Refusal = (-423, "0F001");

#[derive(Debug)]
struct Lob {
    handle: u32,
    owner: Owner,
    /// The column's or marker's type (its CCSID, its largest size).
    col: ColType,
    bytes: Vec<u8>,
}

#[derive(Debug, Default)]
struct Slot {
    taken: u8,
    lob: Option<Lob>,
}

/// The locators of one connection.
#[derive(Debug, Default)]
pub struct Locators {
    slots: Vec<Slot>,
    free: BTreeSet<usize>,
    bytes: usize,
}

impl Locators {
    /// Take the lowest free slot for `lob`'s value; its handle.
    fn take(&mut self, owner: Owner, col: &ColType, bytes: Vec<u8>) -> Result<u32, Refusal> {
        if self.bytes + bytes.len() > MAX_BYTES {
            return Err((-904, "57011"));
        }
        let i = self.free.pop_first().unwrap_or_else(|| {
            self.slots.push(Slot::default());
            self.slots.len() - 1
        });
        let slot = &mut self.slots[i];
        let handle = (reply::len32(i + 1) << 8) | u32::from(slot.taken);
        slot.taken = slot.taken.wrapping_add(1);
        self.bytes += bytes.len();
        slot.lob = Some(Lob {
            handle,
            owner,
            col: col.clone(),
            bytes,
        });
        Ok(handle)
    }

    fn get(&self, h: u32) -> Option<&Lob> {
        let i = (h >> 8).checked_sub(1)? as usize;
        self.slots.get(i)?.lob.as_ref().filter(|l| l.handle == h)
    }

    fn get_mut(&mut self, h: u32) -> Option<&mut Lob> {
        let i = (h >> 8).checked_sub(1)? as usize;
        self.slots
            .get_mut(i)?
            .lob
            .as_mut()
            .filter(|l| l.handle == h)
    }

    /// A row's value `v` of a locator column `col`: its handle, or null
    /// for null (a slot taken and given back, as the primary does).
    pub fn hold(&mut self, v: Value, col: &ColType, owner: Owner) -> Result<Value, Refusal> {
        if v.is_null() {
            let h = self.take(owner, col, Vec::new())?;
            self.free(h);
            return Ok(Value::Null);
        }
        // Binary data moves in; text is converted once, here.
        let b = match v {
            Value::Bin(b) => b,
            v => lob_bytes(&v, col),
        };
        Ok(Value::int(i64::from(self.take(owner, col, b)?)))
    }

    /// A marker's locator: an empty LOB the client writes to.
    pub fn marker(&mut self, col: &ColType, owner: Owner) -> Result<u32, Refusal> {
        self.take(owner, col, Vec::new())
    }

    /// Let a handle go; whether it was live.
    pub fn free(&mut self, h: u32) -> bool {
        let Some(i) = (h >> 8).checked_sub(1).map(|i| i as usize) else {
            return false;
        };
        match self.slots.get_mut(i) {
            Some(s) if s.lob.as_ref().is_some_and(|l| l.handle == h) => {
                if let Some(l) = s.lob.take() {
                    self.bytes -= l.bytes.len();
                }
                self.free.insert(i);
                true
            }
            _ => false,
        }
    }

    /// Let every locator `which` picks go.
    pub fn free_where(&mut self, which: impl Fn(Owner) -> bool) {
        let gone: Vec<u32> = self
            .slots
            .iter()
            .filter_map(|s| s.lob.as_ref())
            .filter(|l| which(l.owner))
            .map(|l| l.handle)
            .collect();
        for h in gone {
            self.free(h);
        }
    }

    /// Live handles.
    pub fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }

    /// Whether none is live.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The value behind a marker's handle, for the statement it is
    /// bound to.
    pub fn value(&self, h: u32) -> Result<Value, Refusal> {
        let l = self.get(h).ok_or(NOT_VALID)?;
        Ok(lob_value(&l.bytes, &l.col))
    }

    /// Free LOB: the handle the request names.
    pub fn free_request(&mut self, params: &[Param]) -> Result<(), Refusal> {
        let h = num(params, req::LOCATOR).ok_or(NOT_VALID)?;
        if self.free(h) { Ok(()) } else { Err(NOT_VALID) }
    }

    /// Retrieve LOB data: the reply parameters (the current length when
    /// asked, then the piece).
    pub fn retrieve(&self, params: &[Param]) -> Result<Vec<Param>, Refusal> {
        let l = self
            .get(num(params, req::LOCATOR).ok_or(NOT_VALID)?)
            .ok_or(NOT_VALID)?;
        let unit = l.col.lob_unit();
        let chars = l.bytes.len() / unit;
        let from = (num(params, req::OFFSET).unwrap_or(0) as usize).min(chars);
        let n = (num(params, req::SIZE).unwrap_or(u32::MAX) as usize).min(chars - from);
        let mut out = Vec::new();
        if flag(params, req::CURRENT_LENGTH) == Some(0xF1) {
            let mut d = 4u16.to_be_bytes().to_vec();
            d.extend(reply::len32(chars).to_be_bytes());
            out.push(Param::new(LENGTH, d));
        }
        let mut d = l.col.ccsid.to_be_bytes().to_vec();
        d.extend(reply::len32(n).to_be_bytes());
        d.extend_from_slice(&l.bytes[from * unit..(from + n) * unit]);
        out.push(Param::new(DATA, d));
        Ok(out)
    }

    /// Write LOB data: a piece of a marker's value at the offset the
    /// request gives, the rest kept or cut off.
    pub fn write(&mut self, params: &[Param]) -> Result<(), Refusal> {
        let h = num(params, req::LOCATOR).ok_or(NOT_VALID)?;
        let data = params
            .iter()
            .find(|p| p.cp == req::DATA)
            .map_or(&[][..], |p| &p.data[..]);
        let given = reply::slice(data, 6, reply::be32(data, 2) as usize);
        let truncate = flag(params, req::TRUNCATE) != Some(0xF1);
        let l = self.get(h).ok_or(NOT_VALID)?;
        let unit = l.col.lob_unit();
        let n = (num(params, req::SIZE).map_or(given.len(), |s| s as usize * unit))
            .min(given.len())
            / unit
            * unit;
        let at = num(params, req::OFFSET).unwrap_or(0) as usize * unit;
        if at > l.bytes.len() {
            // SQL0138: the offset is past the LOB's end.
            return Err((-138, "22011"));
        }
        let end = at + n;
        if end > l.col.lob_max as usize * unit {
            // SQL0302: longer than the LOB can be.
            return Err((-302, "22001"));
        }
        let old = l.bytes.len();
        let new = if truncate { end } else { end.max(old) };
        if self.bytes - old + new > MAX_BYTES {
            return Err((-904, "57011"));
        }
        self.bytes = self.bytes - old + new;
        let l = self.get_mut(h).ok_or(NOT_VALID)?;
        l.bytes.resize(new, 0);
        l.bytes[at..end].copy_from_slice(&given[..n]);
        Ok(())
    }
}

fn num(params: &[Param], code: u16) -> Option<u32> {
    let p = params.iter().find(|p| p.cp == code)?;
    (p.data.len() >= 4).then(|| reply::be32(&p.data, 0))
}

fn flag(params: &[Param], code: u16) -> Option<u8> {
    params
        .iter()
        .find(|p| p.cp == code)
        .and_then(|p| p.data.first().copied())
}

#[cfg(test)]
mod tests {
    use super::super::types::sqltype;
    use super::*;

    fn retrieve(h: u32, size: u32, offset: u32) -> Vec<Param> {
        vec![
            Param::new(req::LOCATOR, h.to_be_bytes().to_vec()),
            Param::new(req::SIZE, size.to_be_bytes().to_vec()),
            Param::new(req::OFFSET, offset.to_be_bytes().to_vec()),
            Param::new(0x381B, vec![0xF0]),
            Param::new(req::CURRENT_LENGTH, vec![0xF1]),
        ]
    }

    fn write(h: u32, size: u32, offset: u32, truncate: u8, data: &[u8]) -> Vec<Param> {
        let mut d = vec![0xFF, 0xFF];
        d.extend(reply::len32(data.len()).to_be_bytes());
        d.extend_from_slice(data);
        vec![
            Param::new(req::TRUNCATE, vec![truncate]),
            Param::new(req::LOCATOR, h.to_be_bytes().to_vec()),
            Param::new(req::SIZE, size.to_be_bytes().to_vec()),
            Param::new(req::OFFSET, offset.to_be_bytes().to_vec()),
            Param::new(0x381B, vec![0xF0]),
            Param::new(req::DATA, d),
        ]
    }

    fn clob(threshold: u32) -> ColType {
        ColType::lob(409, 1 << 20, 37, "C", threshold)
    }

    /// The primary's exchange for the index column `ID` (trace
    /// `database/metadata`, frames 232 and 233).
    #[test]
    fn retrieves_as_the_primary() {
        let mut l = Locators::default();
        let col = ColType::from_describe(i64::from(sqltype::DBCLOB_LOCATOR), 4, "COLUMN_NAME");
        let v = l
            .hold(Value::Str("ID".into()), &col, Owner::Row(1))
            .unwrap();
        assert_eq!(v, Value::int(0x100));
        let mut params = retrieve(0x100, 0x2000_0000, 0);
        params.push(Param::new(0x3828, vec![0, 0, 0, 9]));
        let r = l.retrieve(&params).unwrap();
        assert_eq!(r[0], Param::new(LENGTH, vec![0, 4, 0, 0, 0, 2]));
        assert_eq!(
            r[1],
            Param::new(DATA, vec![0x04, 0xB0, 0, 0, 0, 2, 0, 0x49, 0, 0x44])
        );
        l.free_request(&params).unwrap();
        assert_eq!(l.retrieve(&params), Err(NOT_VALID));
        assert_eq!(l.free_request(&params), Err(NOT_VALID));
    }

    /// The `lob` trace's numbering: slots by the lowest free, each
    /// taken one more time; a null takes and gives back.
    #[test]
    fn numbers_as_the_primary() {
        let mut l = Locators::default();
        let c = clob(32768);
        assert!(c.is_locator());
        let m: Vec<u32> = (0..3)
            .map(|_| l.marker(&c, Owner::Marker(1)).unwrap())
            .collect();
        assert_eq!(m, [0x100, 0x200, 0x300]);
        l.free_where(|o| o == Owner::Marker(1));
        assert!(l.is_empty());
        let row = |l: &mut Locators, v: Value| l.hold(v, &c, Owner::Row(1)).unwrap();
        assert_eq!(row(&mut l, Value::Str("a".into())), Value::int(0x101));
        assert_eq!(row(&mut l, Value::Str("b".into())), Value::int(0x201));
        assert_eq!(row(&mut l, Value::Str("c".into())), Value::int(0x301));
        assert_eq!(row(&mut l, Value::Str("d".into())), Value::int(0x400));
        assert_eq!(row(&mut l, Value::Null), Value::Null);
        assert_eq!(row(&mut l, Value::Str("e".into())), Value::int(0x501));
        assert_eq!(row(&mut l, Value::Str("f".into())), Value::int(0x600));
        assert_eq!(l.len(), 6);
        l.free_where(|o| matches!(o, Owner::Row(_)));
        assert_eq!(row(&mut l, Value::Str("g".into())), Value::int(0x102));
    }

    /// Pieces in characters, the text in the column's CCSID; a
    /// `DBCLOB`'s in UTF-16.
    #[test]
    #[allow(clippy::many_single_char_names)]
    fn retrieves_pieces() {
        let mut l = Locators::default();
        let c = clob(0);
        let h = l
            .hold(Value::Str("ABCDEFGHIJ".into()), &c, Owner::Row(1))
            .unwrap();
        let h = u32::try_from(h.as_i64().unwrap()).unwrap();
        let r = l.retrieve(&retrieve(h, 3, 7)).unwrap();
        assert_eq!(r[0].data, [0, 4, 0, 0, 0, 10]);
        assert_eq!(r[1].data, [0, 37, 0, 0, 0, 3, 0xC8, 0xC9, 0xD1]);
        // Asked past the end: what there is.
        let r = l.retrieve(&retrieve(h, 100, 20)).unwrap();
        assert_eq!(r[1].data, [0, 37, 0, 0, 0, 0]);
        let d = ColType::lob(413, 100, 1200, "D", 0);
        let h = l.hold(Value::Str("xyz".into()), &d, Owner::Row(1)).unwrap();
        let h = u32::try_from(h.as_i64().unwrap()).unwrap();
        let r = l.retrieve(&retrieve(h, 2, 1)).unwrap();
        assert_eq!(r[0].data, [0, 4, 0, 0, 0, 3]);
        assert_eq!(r[1].data, [0x04, 0xB0, 0, 0, 0, 2, 0, b'y', 0, b'z']);
    }

    /// Writes in pieces, kept or cut off after; too long, past the end.
    #[test]
    fn writes_pieces() {
        let mut l = Locators::default();
        let b = ColType::lob(405, 8, 0, "B", 0);
        let h = l.marker(&b, Owner::Marker(1)).unwrap();
        l.write(&write(h, 4, 0, 0xF0, &[1, 2, 3, 4])).unwrap();
        l.write(&write(h, 2, 4, 0xF0, &[5, 6])).unwrap();
        assert_eq!(l.value(h).unwrap(), Value::Bin(vec![1, 2, 3, 4, 5, 6]));
        l.write(&write(h, 1, 1, 0xF1, &[9])).unwrap();
        assert_eq!(l.value(h).unwrap(), Value::Bin(vec![1, 9, 3, 4, 5, 6]));
        l.write(&write(h, 1, 1, 0xF0, &[8])).unwrap();
        assert_eq!(l.value(h).unwrap(), Value::Bin(vec![1, 8]));
        assert_eq!(l.write(&write(h, 1, 3, 0xF0, &[0])), Err((-138, "22011")));
        assert_eq!(
            l.write(&write(h, 9, 0, 0xF0, &[0; 9])),
            Err((-302, "22001"))
        );
        let d = ColType::lob(413, 100, 1200, "D", 0);
        let h = l.marker(&d, Owner::Marker(1)).unwrap();
        l.write(&write(h, 2, 0, 0xF0, &[0, b'h', 0, b'i'])).unwrap();
        assert_eq!(l.value(h).unwrap(), Value::Str("hi".into()));
        assert_eq!(l.value(0x999), Err(NOT_VALID));
    }

    /// A multi-megabyte value read back in 32 KiB pieces.
    #[test]
    fn pages_a_large_lob() {
        let mut l = Locators::default();
        let b = ColType::lob(405, 8 << 20, 0, "B", 32768);
        let data: Vec<u8> = (0..5_000_000u32)
            .map(|i| (i * 31).to_le_bytes()[0])
            .collect();
        let h = l.marker(&b, Owner::Marker(1)).unwrap();
        for (i, piece) in data.chunks(1 << 20).enumerate() {
            let at = u32::try_from(i << 20).unwrap();
            let n = u32::try_from(piece.len()).unwrap();
            l.write(&write(h, n, at, 0xF0, piece)).unwrap();
        }
        assert_eq!(l.value(h).unwrap(), Value::Bin(data.clone()));
        let mut back = Vec::new();
        let mut at = 0;
        loop {
            let r = l.retrieve(&retrieve(h, 32768, at)).unwrap();
            let piece = &r[1].data[6..];
            if piece.is_empty() {
                break;
            }
            back.extend_from_slice(piece);
            at += u32::try_from(piece.len()).unwrap();
        }
        assert_eq!(back, data);
    }
}
