// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The `TEMPORAL` and `HISTORY` entries: a table's row begin, row end
//! and transaction start ID columns, its `SYSTEM_TIME` period and the
//! history table it versions into; and on a history table, the table it
//! keeps the history of. See `docs/DB_FORMAT.md` §8.1.

use qsname::Name;

use super::{SqlInfo, tag};
use crate::error::{DbError, Result};
use crate::spec::{Layout, field};

/// Bytes of an `SqlTemporal`.
pub const TEMPORAL_LEN: usize = 64;
/// Bytes of an `SqlHistory`.
pub const HISTORY_LEN: usize = 32;

/// `SqlTemporal` layout.
pub static TEMPORAL_LAYOUT: Layout = Layout {
    name: "SqlTemporal",
    size: Some(TEMPORAL_LEN),
    fields: &[
        field("row_begin", 0, 10),
        field("row_end", 10, 10),
        field("trans_start", 20, 10),
        field("flags", 30, 1),
        field("reserved", 31, 1),
        field("history_library", 32, 10),
        field("history_file", 42, 10),
        field("reserved2", 52, 12),
    ],
};

/// `SqlHistory` layout.
pub static HISTORY_LAYOUT: Layout = Layout {
    name: "SqlHistory",
    size: Some(HISTORY_LEN),
    fields: &[
        field("library", 0, 10),
        field("file", 10, 10),
        field("reserved", 20, 12),
    ],
};

/// Blanks in CP037: no column.
const BLANKS: [u8; 10] = [0x40; 10];

/// A table's system-time columns, period and versioning.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TemporalDef {
    /// The `ROW BEGIN` column (system name).
    pub row_begin: Option<Name>,
    /// The `ROW END` column.
    pub row_end: Option<Name>,
    /// The `TRANSACTION START ID` column.
    pub trans_start: Option<Name>,
    /// `PERIOD SYSTEM_TIME (row_begin, row_end)` is defined.
    pub period: bool,
    /// The history table (library, file) while versioning is on.
    pub history: Option<(Name, Name)>,
    /// `ON DELETE ADD EXTRA ROW`.
    pub extra_row: bool,
}

fn col(b: &[u8]) -> Option<Name> {
    let a: [u8; 10] = b.try_into().expect("10");
    (a != BLANKS).then(|| Name::from_bytes(a))
}

fn put(out: &mut [u8], n: Option<&Name>) {
    out.copy_from_slice(n.map_or(&BLANKS, |n| n.as_bytes()));
}

impl TemporalDef {
    /// Whether the entry says anything.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The entry body.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut b = vec![0u8; TEMPORAL_LEN];
        put(&mut b[0..10], self.row_begin.as_ref());
        put(&mut b[10..20], self.row_end.as_ref());
        put(&mut b[20..30], self.trans_start.as_ref());
        b[30] = u8::from(self.period)
            | u8::from(self.history.is_some()) << 1
            | u8::from(self.extra_row) << 2;
        let (l, f) = self
            .history
            .map_or((None, None), |(l, f)| (Some(l), Some(f)));
        put(&mut b[32..42], l.as_ref());
        put(&mut b[42..52], f.as_ref());
        b
    }

    /// From the entry body; flags it does not know are ignored.
    pub fn decode(b: &[u8]) -> Result<Self> {
        if b.len() < TEMPORAL_LEN {
            return Err(DbError::Corrupt {
                what: "SQL information: temporal entry".into(),
            });
        }
        let flags = b[30];
        let history = if flags & 2 != 0 {
            match (col(&b[32..42]), col(&b[42..52])) {
                (Some(l), Some(f)) => Some((l, f)),
                _ => {
                    return Err(DbError::Corrupt {
                        what: "SQL information: temporal entry's history table".into(),
                    });
                }
            }
        } else {
            None
        };
        Ok(Self {
            row_begin: col(&b[0..10]),
            row_end: col(&b[10..20]),
            trans_start: col(&b[20..30]),
            period: flags & 1 != 0,
            history,
            extra_row: flags & 4 != 0,
        })
    }
}

/// The table whose history a history table keeps (library, file).
pub fn encode_history(of: (Name, Name)) -> Vec<u8> {
    let mut b = vec![0u8; HISTORY_LEN];
    b[0..10].copy_from_slice(of.0.as_bytes());
    b[10..20].copy_from_slice(of.1.as_bytes());
    b
}

/// From a `HISTORY` entry body.
pub fn decode_history(b: &[u8]) -> Result<(Name, Name)> {
    match (b.get(0..10).and_then(col), b.get(10..20).and_then(col)) {
        (Some(l), Some(f)) => Ok((l, f)),
        _ => Err(DbError::Corrupt {
            what: "SQL information: history entry".into(),
        }),
    }
}

/// The table's temporal definition in `info`, `None` without one.
pub fn get(info: &SqlInfo) -> Result<Option<TemporalDef>> {
    info.first(tag::TEMPORAL)
        .map(TemporalDef::decode)
        .transpose()
}

/// Set (or, when empty, drop) the table's temporal definition.
pub fn set(info: &mut SqlInfo, t: &TemporalDef) {
    if t.is_empty() {
        info.remove(tag::TEMPORAL);
    } else {
        info.set(tag::TEMPORAL, t.encode());
    }
}

/// The table a history table keeps the history of, in `info`.
pub fn history_of(info: &SqlInfo) -> Result<Option<(Name, Name)>> {
    info.first(tag::HISTORY).map(decode_history).transpose()
}

/// Mark (or, with `None`, unmark) a history table.
pub fn set_history_of(info: &mut SqlInfo, of: Option<(Name, Name)>) {
    match of {
        Some(of) => info.set(tag::HISTORY, encode_history(of)),
        None => info.remove(tag::HISTORY),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bodies_round_trip() {
        let n = |s: &str| Name::parse(s).unwrap();
        let t = TemporalDef {
            row_begin: Some(n("SB")),
            row_end: Some(n("SE")),
            trans_start: None,
            period: true,
            history: Some((n("LIB"), n("T_H"))),
            extra_row: true,
        };
        assert_eq!(TemporalDef::decode(&t.encode()).unwrap(), t);
        assert!(TemporalDef::default().is_empty());
        let h = (n("LIB"), n("T"));
        assert_eq!(decode_history(&encode_history(h)).unwrap(), h);
    }
}
