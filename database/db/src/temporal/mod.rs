// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! System-period temporal tables at the record level: the row begin,
//! row end and transaction start ID values a change gives a record, and
//! the history rows an update or delete of a versioned table writes
//! (`odp`'s physical changes call these, so SQL and native I/O alike
//! keep the history). The definitions are the table's `TEMPORAL` entry
//! (`sqlinf::temporal`).

pub mod clock;

use qsname::{MemberSpec, Name};
use store::obj::{ObjectId, types};
use store::txn::Txn;

pub use clock::{END_OF_TIME, SysTime};

/// `0001-01-01-00.00.00.000000000000`: the row begin of a row that was
/// there before the table had the column.
pub const START_OF_TIME: &str = "0001-01-01-00.00.00.000000000000";

use crate::error::{DbError, Result};
use crate::file::{self, FileDesc};
use crate::format::FormatDef;
use crate::member::Member;
use crate::record::{self, Value};
use crate::sqlinf::SqlInfo;
use crate::sqlinf::temporal::TemporalDef;

/// A physical member's system-time columns, by field index, and its
/// versioning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Temporal {
    /// The row begin field.
    pub begin: Option<usize>,
    /// The row end field.
    pub end: Option<usize>,
    /// The transaction start ID field.
    pub trans: Option<usize>,
    /// The history file (in the table's library) while versioning is on.
    pub history: Option<Name>,
    /// `ON DELETE ADD EXTRA ROW`.
    pub extra_row: bool,
}

impl Temporal {
    /// The runtime form of a table's definition over its format; `None`
    /// when it has no system-time column.
    #[must_use]
    pub fn of(def: &TemporalDef, fmt: &FormatDef) -> Option<Self> {
        let at = |n: Option<Name>| n.and_then(|n| fmt.format.field(&n).map(|(i, _)| i));
        let t = Self {
            begin: at(def.row_begin),
            end: at(def.row_end),
            trans: at(def.trans_start),
            history: def.history.map(|(_, f)| f),
            extra_row: def.extra_row,
        };
        (t.begin.is_some() || t.end.is_some() || t.trans.is_some()).then_some(t)
    }

    /// The definition a member's SQL information holds, resolved.
    pub fn load(info: &SqlInfo, fmt: &FormatDef) -> Result<Option<Self>> {
        Ok(crate::sqlinf::temporal::get(info)?.and_then(|d| Self::of(&d, fmt)))
    }

    /// Put the generated values of a record inserted or updated at `now`:
    /// row begin `now`, row end the end of time, the transaction start
    /// ID `now` (null when the column takes nulls, as the primary of
    /// pub400 leaves it).
    pub fn stamp(
        &self,
        fmt: &FormatDef,
        rec: &mut [u8],
        nulls: &mut [u8],
        now: SysTime,
    ) -> Result<()> {
        let text = now.text();
        if let Some(i) = self.begin {
            put(fmt, i, rec, nulls, Some(&text))?;
        }
        if let Some(i) = self.end {
            put(fmt, i, rec, nulls, Some(END_OF_TIME))?;
        }
        if let Some(i) = self.trans {
            let null = fmt.format.fields[i].allow_null;
            put(fmt, i, rec, nulls, (!null).then_some(text.as_str()))?;
        }
        Ok(())
    }

    /// The values a row there before its system-time columns were added
    /// takes: row begin the start of time, row end the end of time, the
    /// transaction start ID null (the start of time when it takes none).
    pub fn fill_existing(&self, fmt: &FormatDef, rec: &mut [u8], nulls: &mut [u8]) -> Result<()> {
        if let Some(i) = self.begin {
            put(fmt, i, rec, nulls, Some(START_OF_TIME))?;
        }
        if let Some(i) = self.end {
            put(fmt, i, rec, nulls, Some(END_OF_TIME))?;
        }
        if let Some(i) = self.trans {
            let null = fmt.format.fields[i].allow_null;
            put(fmt, i, rec, nulls, (!null).then_some(START_OF_TIME))?;
        }
        Ok(())
    }

    /// A record's row begin as text, `None` without the column.
    #[must_use]
    pub fn begin_of(&self, fmt: &FormatDef, rec: &[u8]) -> Option<String> {
        let f = &fmt.format.fields[self.begin?];
        Some(ccsid::from_ebcdic(record::field_bytes(f, rec)))
    }
}

/// Write `text` (`None`: null) into field `i`.
fn put(
    fmt: &FormatDef,
    i: usize,
    rec: &mut [u8],
    nulls: &mut [u8],
    text: Option<&str>,
) -> Result<()> {
    let f = &fmt.format.fields[i];
    let v = match text {
        // A TIMESTAMP(p) field keeps the digits it has room for.
        Some(t) => {
            let len = usize::try_from(f.length).unwrap_or(32).min(t.len());
            Value::Char(ccsid::to_ebcdic(&t[..len]).map_err(|_| DbError::Corrupt {
                what: "a system time".into(),
            })?)
        }
        None => Value::Null,
    };
    record::write_field(f, rec, &v)?;
    if let Some(ni) = fmt.null_index(i) {
        record::set_null(nulls, ni, text.is_none());
    }
    Ok(())
}

/// The history file of a versioned table: its description.
pub fn history_desc(txn: &mut Txn<'_>, table: &FileDesc, history: Name) -> Result<FileDesc> {
    let lib = store::obj::library::Library::load(txn, table.header.library)?;
    let id = lib
        .lookup(txn, types::FILE, history)?
        .ok_or_else(|| DbError::Definition {
            what: format!(
                "history file {history} of {} is not in {}",
                table.name(),
                table.library_name
            ),
        })?;
    file::describe(txn, id)
}

/// Open the history file's member, journaled as `jrn` says.
pub fn open_history(
    txn: &mut Txn<'_>,
    table: &FileDesc,
    history: Name,
    jrn: crate::journal::JrnCtx,
) -> Result<Member> {
    let desc = history_desc(txn, table, history)?;
    let mut m = Member::open_by(txn, desc.id, MemberSpec::First)?;
    m.jrn = jrn;
    Ok(m)
}

/// The history row of `old` (a record of `fmt`) ended at `end`, and
/// with `begin` its row begin too (the extra row of a delete).
pub fn history_row(
    t: &Temporal,
    fmt: &FormatDef,
    old: (&[u8], &[u8]),
    begin: Option<SysTime>,
    end: SysTime,
) -> Result<(Vec<u8>, Vec<u8>)> {
    let (mut rec, mut nulls) = (old.0.to_vec(), old.1.to_vec());
    if let (Some(i), Some(b)) = (t.begin, begin) {
        put(fmt, i, &mut rec, &mut nulls, Some(&b.text()))?;
    }
    if let Some(i) = t.end {
        put(fmt, i, &mut rec, &mut nulls, Some(&end.text()))?;
    }
    Ok((rec, nulls))
}

/// Whether a file is journaled (versioning's changes need both files to be).
#[must_use]
pub fn journaled(desc: &FileDesc) -> bool {
    !desc.attr.journal.is_none()
}

/// The object of a file named in the same library as `table`, if any.
pub fn sibling(txn: &mut Txn<'_>, table: &FileDesc, name: Name) -> Result<Option<ObjectId>> {
    let lib = store::obj::library::Library::load(txn, table.header.library)?;
    Ok(lib.lookup(txn, types::FILE, name)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stamp_reads_back() {
        let t = SysTime {
            secs: 1_700_000_000,
            picos: 12,
        };
        assert!(t.text().starts_with("2023-11-14-22.13.20.0000000000"));
        assert!(t.text().as_str() < END_OF_TIME);
    }
}
