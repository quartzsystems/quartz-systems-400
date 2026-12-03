// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The writer: canonical encodings (minimal lengths and integers).

use crate::oid::Oid;

/// Appends elements to a buffer.
#[derive(Debug, Default, Clone)]
pub struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    /// An empty writer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The bytes written.
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    /// The bytes written so far.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf
    }

    /// A tag and a minimal length.
    pub fn header(&mut self, tag: u8, len: usize) {
        self.buf.push(tag);
        if len < 0x80 {
            // Below 0x80, so it fits.
            self.buf.push(u8::try_from(len).unwrap_or(0));
        } else {
            let bytes = len.to_be_bytes();
            let skip = bytes.iter().take_while(|&&b| b == 0).count();
            let n = bytes.len() - skip;
            self.buf.push(0x80 | u8::try_from(n).unwrap_or(0));
            self.buf.extend_from_slice(&bytes[skip..]);
        }
    }

    /// A signed integer in its fewest bytes.
    pub fn integer(&mut self, tag: u8, v: i64) {
        let bytes = v.to_be_bytes();
        let mut s = 0;
        while s < 7
            && ((bytes[s] == 0 && bytes[s + 1] & 0x80 == 0)
                || (bytes[s] == 0xff && bytes[s + 1] & 0x80 != 0))
        {
            s += 1;
        }
        self.octets(tag, &bytes[s..]);
    }

    /// An unsigned integer in its fewest bytes (a leading zero when the
    /// top bit is set).
    pub fn unsigned(&mut self, tag: u8, v: u64) {
        let bytes = v.to_be_bytes();
        let s = bytes.iter().take_while(|&&b| b == 0).count().min(7);
        if bytes[s] & 0x80 != 0 {
            let mut c = Vec::with_capacity(9 - s);
            c.push(0);
            c.extend_from_slice(&bytes[s..]);
            self.octets(tag, &c);
        } else {
            self.octets(tag, &bytes[s..]);
        }
    }

    /// A primitive element with `content`.
    pub fn octets(&mut self, tag: u8, content: &[u8]) {
        self.header(tag, content.len());
        self.buf.extend_from_slice(content);
    }

    /// An element with no content (NULL, an exception).
    pub fn null(&mut self, tag: u8) {
        self.header(tag, 0);
    }

    /// An object identifier. Fewer than two arcs are padded with zeros.
    pub fn oid(&mut self, tag: u8, oid: &Oid) {
        let a = oid.arcs();
        let a0 = u64::from(a.first().copied().unwrap_or(0));
        let a1 = u64::from(a.get(1).copied().unwrap_or(0));
        let mut c = Vec::with_capacity(a.len() + 4);
        push_subid(&mut c, a0 * 40 + a1);
        for &x in a.iter().skip(2) {
            push_subid(&mut c, u64::from(x));
        }
        self.octets(tag, &c);
    }

    /// A constructed element whose content `f` writes.
    pub fn constructed(&mut self, tag: u8, f: impl FnOnce(&mut Writer)) {
        let mut inner = Writer::new();
        f(&mut inner);
        self.octets(tag, &inner.buf);
    }
}

fn push_subid(c: &mut Vec<u8>, v: u64) {
    let mut tmp = [0u8; 10];
    let mut n = 0;
    let mut x = v;
    loop {
        // Seven bits at a time; the mask keeps it in a byte.
        tmp[n] = u8::try_from(x & 0x7f).unwrap_or(0);
        n += 1;
        x >>= 7;
        if x == 0 {
            break;
        }
    }
    for i in (0..n).rev() {
        c.push(if i > 0 { tmp[i] | 0x80 } else { tmp[i] });
    }
}
