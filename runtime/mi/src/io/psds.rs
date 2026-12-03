// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! What the runtime writes into an RPG module's program status data
//! structure when a file operation fails: the file and the operation's
//! status, name, routine and statement (positions 201 to 243; the rest
//! of the structure is `qrpgrt::exc`'s).

/// The file, `(offset, length)` from 0.
pub const LAST_FILE: (usize, usize) = (200, 8);
/// The operation's status, name, routine and statement.
pub const LAST_FILE_STATUS: (usize, usize) = (208, 35);

/// Note a failed file operation in the structure at `buf`.
pub fn note(buf: &mut [u8], file: &str, status: u16, opcode: &str, stmt: u32) {
    let text = format!("{file:<8.8}{status:05}{opcode:<6.6}{:<8}{stmt:08}", "*DETC");
    let mut b = ccsid::to_ebcdic(&text).unwrap_or_default();
    b.resize(LAST_FILE.1 + LAST_FILE_STATUS.1, 0x40);
    let at = LAST_FILE.0;
    if buf.len() >= at + b.len() {
        buf[at..at + b.len()].copy_from_slice(&b);
    }
}
