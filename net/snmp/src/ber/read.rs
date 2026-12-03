// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The reader: elements of a buffer in order, each checked.

use super::{BerError, MAX_DEPTH};
use crate::oid::{MAX_ARCS, Oid};

/// Reads the elements of a buffer in order. Offsets are kept relative to
/// the outermost buffer, so USM can find its parameters in the message.
#[derive(Debug, Clone)]
pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    base: usize,
    depth: usize,
}

impl<'a> Reader<'a> {
    /// A reader over a whole buffer.
    #[must_use]
    pub fn new(data: &'a [u8]) -> Self {
        Self::at(data, 0, 0)
    }

    /// A reader over `data` found at `base` in an outer buffer, `depth`
    /// levels down.
    #[must_use]
    pub fn at(data: &'a [u8], base: usize, depth: usize) -> Self {
        Self {
            data,
            pos: 0,
            base,
            depth,
        }
    }

    /// Whether every element was read.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pos >= self.data.len()
    }

    /// The offset of the next element in the outermost buffer.
    #[must_use]
    pub fn offset(&self) -> usize {
        self.base + self.pos
    }

    /// The bytes not read yet.
    #[must_use]
    pub fn rest(&self) -> &'a [u8] {
        &self.data[self.pos..]
    }

    /// The next element's tag.
    #[must_use]
    pub fn peek_tag(&self) -> Option<u8> {
        self.data.get(self.pos).copied()
    }

    /// Errors unless every element was read.
    ///
    /// # Errors
    /// [`BerError::Trailing`].
    pub fn finish(&self) -> Result<(), BerError> {
        if self.is_empty() {
            Ok(())
        } else {
            Err(BerError::Trailing)
        }
    }

    /// The next element: its tag, its content and the content's offset
    /// in the outermost buffer.
    ///
    /// # Errors
    /// [`BerError`] when the header is not a definite length that fits.
    pub fn element(&mut self) -> Result<(u8, &'a [u8], usize), BerError> {
        let d = self.data;
        let mut p = self.pos;
        let t = *d.get(p).ok_or(BerError::Truncated)?;
        if t & 0x1f == 0x1f {
            return Err(BerError::HighTag);
        }
        p += 1;
        let first = *d.get(p).ok_or(BerError::Truncated)?;
        p += 1;
        let len = match first {
            0..0x80 => usize::from(first),
            0x80 => return Err(BerError::Indefinite),
            0x81..=0x84 => {
                let n = usize::from(first & 0x7f);
                let bytes = d.get(p..p + n).ok_or(BerError::Truncated)?;
                p += n;
                bytes.iter().fold(0usize, |a, &b| (a << 8) | usize::from(b))
            }
            _ => return Err(BerError::LengthForm),
        };
        let end = p.checked_add(len).ok_or(BerError::Truncated)?;
        if end > d.len() {
            return Err(BerError::Truncated);
        }
        self.pos = end;
        Ok((t, &d[p..end], self.base + p))
    }

    /// The next element's content, which must carry `tag`.
    ///
    /// # Errors
    /// [`BerError::Tag`] for another tag, or a header error.
    pub fn expect(&mut self, want: u8) -> Result<(&'a [u8], usize), BerError> {
        let save = self.pos;
        let (t, c, off) = self.element()?;
        if t != want {
            self.pos = save;
            return Err(BerError::Tag {
                expected: want,
                found: t,
            });
        }
        Ok((c, off))
    }

    /// A constructed element's content as a reader one level down.
    ///
    /// # Errors
    /// [`BerError::Depth`] past [`MAX_DEPTH`], or as [`Reader::expect`].
    pub fn sequence(&mut self, want: u8) -> Result<Reader<'a>, BerError> {
        if self.depth >= MAX_DEPTH {
            return Err(BerError::Depth);
        }
        let (c, off) = self.expect(want)?;
        Ok(Reader::at(c, off, self.depth + 1))
    }

    /// A signed integer of at most 32 bits (`INTEGER`, `Integer32`).
    ///
    /// # Errors
    /// [`BerError::NonMinimal`], [`BerError::Range`] or a tag error.
    pub fn integer(&mut self, want: u8) -> Result<i32, BerError> {
        let (c, _) = self.expect(want)?;
        let v = signed(c, 4)?;
        i32::try_from(v).map_err(|_| BerError::Range)
    }

    /// A signed integer of at most 64 bits, for checks the caller makes
    /// (a version number).
    ///
    /// # Errors
    /// As [`Reader::integer`].
    pub fn integer64(&mut self, want: u8) -> Result<i64, BerError> {
        let (c, _) = self.expect(want)?;
        signed(c, 8)
    }

    /// An unsigned 32-bit integer (`Counter32`, `Gauge32`, `TimeTicks`).
    ///
    /// # Errors
    /// [`BerError::Range`] when negative or above 2^32-1.
    pub fn unsigned(&mut self, want: u8) -> Result<u32, BerError> {
        let (c, _) = self.expect(want)?;
        let v = unsigned(c, 5)?;
        u32::try_from(v).map_err(|_| BerError::Range)
    }

    /// An unsigned 64-bit integer (`Counter64`).
    ///
    /// # Errors
    /// As [`Reader::unsigned`].
    pub fn unsigned64(&mut self, want: u8) -> Result<u64, BerError> {
        let (c, _) = self.expect(want)?;
        unsigned(c, 9)
    }

    /// An octet string's bytes.
    ///
    /// # Errors
    /// A tag or header error.
    pub fn octets(&mut self, want: u8) -> Result<&'a [u8], BerError> {
        self.expect(want).map(|(c, _)| c)
    }

    /// A NULL (or an exception, which is NULL under a context tag).
    ///
    /// # Errors
    /// [`BerError::Length`] when it has content.
    pub fn null(&mut self, want: u8) -> Result<(), BerError> {
        let (c, _) = self.expect(want)?;
        if c.is_empty() {
            Ok(())
        } else {
            Err(BerError::Length)
        }
    }

    /// An object identifier.
    ///
    /// # Errors
    /// [`BerError::Oid`] or [`BerError::NonMinimal`].
    pub fn oid(&mut self, want: u8) -> Result<Oid, BerError> {
        let (c, _) = self.expect(want)?;
        decode_oid(c)
    }
}

/// A two's complement integer in at most `max` bytes, minimal.
fn signed(c: &[u8], max: usize) -> Result<i64, BerError> {
    check_minimal(c)?;
    if c.len() > max {
        return Err(BerError::Range);
    }
    let init: i64 = if c[0] & 0x80 != 0 { -1 } else { 0 };
    Ok(c.iter().fold(init, |a, &b| (a << 8) | i64::from(b)))
}

/// A non-negative integer in at most `max` bytes (a leading zero byte
/// counts), minimal.
fn unsigned(c: &[u8], max: usize) -> Result<u64, BerError> {
    check_minimal(c)?;
    if c[0] & 0x80 != 0 || c.len() > max || (c.len() == max && c[0] != 0) {
        return Err(BerError::Range);
    }
    Ok(c.iter().fold(0u64, |a, &b| (a << 8) | u64::from(b)))
}

fn check_minimal(c: &[u8]) -> Result<(), BerError> {
    match c {
        [] => Err(BerError::NonMinimal),
        [0, b, ..] if b & 0x80 == 0 => Err(BerError::NonMinimal),
        [0xff, b, ..] if b & 0x80 != 0 => Err(BerError::NonMinimal),
        _ => Ok(()),
    }
}

/// The arcs of an OID's content octets.
pub(crate) fn decode_oid(c: &[u8]) -> Result<Oid, BerError> {
    if c.is_empty() {
        return Err(BerError::Oid);
    }
    let mut arcs = Vec::with_capacity(c.len() + 1);
    let mut first = true;
    let mut i = 0;
    while i < c.len() {
        if c[i] == 0x80 {
            return Err(BerError::NonMinimal);
        }
        let mut v: u64 = 0;
        loop {
            let b = *c.get(i).ok_or(BerError::Oid)?;
            i += 1;
            v = (v << 7) | u64::from(b & 0x7f);
            // The first sub-identifier carries two arcs, so it may
            // exceed 32 bits by 80.
            if v > u64::from(u32::MAX) + 80 {
                return Err(BerError::Oid);
            }
            if b & 0x80 == 0 {
                break;
            }
        }
        if first {
            first = false;
            let (a, b) = match v {
                0..40 => (0, v),
                40..80 => (1, v - 40),
                _ => (2, v - 80),
            };
            arcs.push(a);
            arcs.push(u32::try_from(b).map_err(|_| BerError::Oid)?);
        } else {
            arcs.push(u32::try_from(v).map_err(|_| BerError::Oid)?);
        }
        if arcs.len() > MAX_ARCS {
            return Err(BerError::Oid);
        }
    }
    Oid::new(arcs).map_err(|_| BerError::Oid)
}
