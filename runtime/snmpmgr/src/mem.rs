// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The program's storage: fat pointers, big-endian integers, strings
//! in the job's CCSID, and the structures `QSYSINC/H(QTOMEAPI)` lays
//! out.

use mi::{FatPtr, Job};

/// Longest string read from the program.
pub const MAX_STR: usize = 64 * 1024;

/// `snmppdu` and `snmppdu_bulk`: the type at 0, two `int`s at 4 and 8,
/// the bindings at 16.
pub const PDU: usize = 32;
/// `varBind`: `next` at 0, `oid` at 16, `asn_type` at 32, `val_len` at
/// 36, `val` at 48.
pub const VARBIND: usize = 64;

/// A pointer argument.
#[must_use]
pub fn fat(v: u128) -> FatPtr {
    FatPtr::from_bytes(&v.to_le_bytes())
}

/// A pointer result.
#[must_use]
pub fn raw(p: FatPtr) -> u128 {
    u128::from_le_bytes(p.to_bytes())
}

/// Whether a pointer argument is null.
#[must_use]
pub fn is_null(p: u128) -> bool {
    fat(p).is_null()
}

/// `len` bytes behind a pointer; none for null, dead or short.
pub fn bytes(j: &Job, p: u128, len: usize) -> Option<&'static mut [u8]> {
    if is_null(p) {
        return None;
    }
    let (at, avail) = j.spaces.extent(fat(p)).ok()?;
    if (len as u64) > avail {
        return None;
    }
    Some(mi::storage::view(at, len))
}

/// How many bytes a pointer reaches (0 for null or dead).
pub fn room(j: &Job, p: u128) -> usize {
    if is_null(p) {
        return 0;
    }
    j.spaces
        .extent(fat(p))
        .map_or(0, |(_, n)| usize::try_from(n).unwrap_or(usize::MAX))
}

/// The native address a pointer reaches.
pub fn native(j: &Job, p: u128) -> Option<u64> {
    if is_null(p) {
        return None;
    }
    j.spaces.deref(fat(p)).ok()
}

/// The bytes of a NUL-terminated string.
pub fn cbytes(j: &Job, p: u128) -> Option<Vec<u8>> {
    let n = room(j, p).min(MAX_STR);
    if n == 0 {
        return None;
    }
    let b = bytes(j, p, n)?;
    let end = b.iter().position(|&c| c == 0).unwrap_or(n);
    Some(b[..end].to_vec())
}

/// A big-endian `int` at `off` in `b`.
#[must_use]
pub fn be_i32(b: &[u8], off: usize) -> i32 {
    i32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// The pointer at `off` in `b`.
#[must_use]
pub fn ptr_at(b: &[u8], off: usize) -> u128 {
    let mut a = [0u8; 16];
    a.copy_from_slice(&b[off..off + 16]);
    u128::from_le_bytes(a)
}

/// Stores a pointer; false if the target is null or short.
pub fn put_ptr(j: &Job, p: u128, v: FatPtr) -> bool {
    match bytes(j, p, 16) {
        Some(b) => {
            b.copy_from_slice(&v.to_bytes());
            true
        }
        None => false,
    }
}

/// The pointer stored behind a pointer.
pub fn get_ptr(j: &Job, p: u128) -> Option<u128> {
    bytes(j, p, 16).map(|b| ptr_at(b, 0))
}

/// How text crosses: the job's CCSID, with ASCII digits and dots read
/// as they are (an OID or address written in ASCII).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Codec {
    /// The job's CCSID.
    pub ccsid: u16,
}

impl Codec {
    /// The program's bytes as text.
    #[must_use]
    pub fn text(self, b: &[u8]) -> String {
        if b.iter().all(|c| c.is_ascii_graphic() || *c == b' ') && self.ascii_like(b) {
            return String::from_utf8_lossy(b).into_owned();
        }
        if self.ccsid == 1208 {
            return String::from_utf8_lossy(b).into_owned();
        }
        ccsid::conv::to_string(self.ccsid, b).unwrap_or_else(|_| ccsid::from_ebcdic(b))
    }

    /// Text as the program's bytes.
    #[must_use]
    pub fn bytes(self, s: &str) -> Vec<u8> {
        if self.ccsid == 1208 {
            return s.as_bytes().to_vec();
        }
        ccsid::conv::from_str(self.ccsid, s)
            .unwrap_or_else(|_| ccsid::to_ebcdic(s).unwrap_or_default())
    }

    /// Whether bytes that are all printable ASCII are meant as ASCII:
    /// in an EBCDIC CCSID, ASCII digits, letters and `.:-[]` are not
    /// printable, so text of them is ASCII.
    fn ascii_like(self, b: &[u8]) -> bool {
        self.ccsid == 1208
            || b.iter()
                .all(|c| c.is_ascii_alphanumeric() || b".:-_[]".contains(c))
    }

    /// A NUL-terminated string argument as text.
    pub fn arg(self, j: &Job, p: u128) -> Option<String> {
        cbytes(j, p).map(|b| self.text(&b))
    }
}
