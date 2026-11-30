// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `SqlFailure` by the connection's version (version 13, draft): from
//! version 13 it ends with `position`, before it has version 4's three
//! fields. Wire structs are positional, so both sides pick the form by
//! the version `Hello` agreed.

use ipc::{Dec, Wire, WireError, wire_struct};

use super::sql::SqlFailure;

/// The first version whose `SqlFailure` carries `position`.
pub const POSITION_SINCE: u16 = 13;

/// A place in a statement's text as the client sent it: lines end at
/// LF, CR LF or CR; a column counts characters from its line's start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SqlPosition {
    /// Line, from 1.
    pub line: u32,
    /// Column, from 1.
    pub column: u32,
}

wire_struct!(SqlPosition { line, column });

impl SqlFailure {
    /// The body for a peer at `version`: without `position` before
    /// version 13.
    #[must_use]
    pub fn encode_for(&self, version: u16) -> Vec<u8> {
        let mut out = Vec::new();
        self.sqlstate.put(&mut out);
        self.sqlcode.put(&mut out);
        self.row.put(&mut out);
        if version >= POSITION_SINCE {
            self.position.put(&mut out);
        }
        out
    }

    /// The body as a server at `version` sends it.
    ///
    /// # Errors
    /// The body is not that version's form.
    pub fn decode_for(body: &[u8], version: u16) -> Result<Self, WireError> {
        let mut d = Dec::new(body);
        let f = Self {
            sqlstate: Wire::get(&mut d)?,
            sqlcode: Wire::get(&mut d)?,
            row: Wire::get(&mut d)?,
            position: if version >= POSITION_SINCE {
                Wire::get(&mut d)?
            } else {
                None
            },
        };
        match d.remaining() {
            0 => Ok(f),
            extra => Err(WireError::Trailing { extra }),
        }
    }
}
