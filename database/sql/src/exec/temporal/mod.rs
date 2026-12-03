// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! System-period temporal tables (Db2 for i 7.3): the row begin, row end
//! and transaction start ID columns, `PERIOD SYSTEM_TIME`, versioning
//! into a history table, and the rules that keep both tables in step.
//! The definitions are the table's `TEMPORAL` entry and the history
//! table's `HISTORY` entry (`db::sqlinf::temporal`); the rows are
//! stamped and the history rows written by the database itself
//! (`db::temporal`), so native changes keep the history too. The SQLCODEs
//! and reason codes are pub400's (`oracle/probes/temporal/`).

pub mod alter;
pub mod change;
pub mod scan;

use db::sqlinf::temporal::{self as tdef, TemporalDef};
use db::sqlinf::{self, Kind, SqlInfo};
use qsname::Name;
use store::obj::ObjectId;
use store::txn::Txn;

use super::SqlContext;
use crate::ast::{CreateTable, Generated, Ident};
use crate::error::{Result, SqlError};

/// An error with a reason code, as IBM's temporal messages give one.
pub(crate) fn reason(code: i32, state: &'static str, n: u8, what: impl Into<String>) -> SqlError {
    SqlError::Coded {
        code,
        state,
        what: format!("{} (reason {n})", what.into()),
    }
}

/// A table's temporal definition, `None` without one.
pub fn def_of(txn: &mut Txn<'_>, id: ObjectId) -> Result<Option<TemporalDef>> {
    match sqlinf::load(txn, id)? {
        Some(info) => Ok(tdef::get(&info)?),
        None => Ok(None),
    }
}

/// The table a history table keeps the history of (library, file).
pub fn history_owner(txn: &mut Txn<'_>, id: ObjectId) -> Result<Option<(Name, Name)>> {
    match sqlinf::load(txn, id)? {
        Some(info) => Ok(tdef::history_of(&info)?),
        None => Ok(None),
    }
}

/// Change a file's SQL information and keep it.
pub(crate) fn update_info(
    txn: &mut Txn<'_>,
    ctx: &SqlContext,
    id: ObjectId,
    f: impl FnOnce(&mut SqlInfo),
) -> Result<()> {
    let mut info = sqlinf::load(txn, id)?.unwrap_or_else(|| SqlInfo::new(Kind::Table));
    f(&mut info);
    sqlinf::save(txn, id, &info, ctx.clock())?;
    Ok(())
}

/// Keep a table's temporal definition (none when it is empty).
pub(crate) fn save_def(
    txn: &mut Txn<'_>,
    ctx: &SqlContext,
    id: ObjectId,
    d: &TemporalDef,
) -> Result<()> {
    update_info(txn, ctx, id, |info| tdef::set(info, d))
}

/// Which system time a column's definition generates: 0 row begin, 1
/// row end, 2 transaction start ID.
pub(crate) fn kind_of(g: Option<&Generated>) -> Option<usize> {
    match g {
        Some(Generated::RowBegin) => Some(0),
        Some(Generated::RowEnd) => Some(1),
        Some(Generated::TransStart) => Some(2),
        _ => None,
    }
}

/// Put a system-time column (`kind` of [`kind_of`]) in a definition: a
/// second of a kind is `SQL0372`.
pub(crate) fn add_column(d: &mut TemporalDef, kind: usize, field: Name) -> Result<()> {
    let slot = match kind {
        0 => &mut d.row_begin,
        1 => &mut d.row_end,
        _ => &mut d.trans_start,
    };
    if slot.is_some() {
        return Err(SqlError::Coded {
            code: -372,
            state: "428C1",
            what: format!(
                "a table has one {} column at most",
                ["row begin", "row end", "transaction start ID"][kind]
            ),
        });
    }
    *slot = Some(field);
    Ok(())
}

/// `PERIOD SYSTEM_TIME (b, e)` over a definition: both columns the
/// table's (`SQL0205`), `b` its row begin and `e` its row end
/// (`SQ20491` reason 6).
pub(crate) fn set_period(
    d: &mut TemporalDef,
    fields: &[dds::FieldDef],
    table: &str,
    (b, e): (&Ident, &Ident),
) -> Result<()> {
    let field = |c: &Ident| -> Result<Name> {
        fields
            .iter()
            .find(|f| f.alias.as_deref() == Some(c.value.as_str()) || f.name.to_string() == c.value)
            .map(|f| f.name)
            .ok_or_else(|| SqlError::Coded {
                code: -205,
                state: "42703",
                what: format!("column {} is not in table {table}", c.value),
            })
    };
    let (b, e) = (field(b)?, field(e)?);
    if d.row_begin != Some(b) || d.row_end != Some(e) {
        return Err(reason(
            -20491,
            "428HN",
            6,
            "a SYSTEM_TIME period names the row begin column, then the row end column",
        ));
    }
    d.period = true;
    Ok(())
}

/// `CREATE TABLE`: the `TEMPORAL` entry of its system-time columns and
/// period.
pub fn create(txn: &mut Txn<'_>, ctx: &SqlContext, id: ObjectId, t: &CreateTable) -> Result<()> {
    let desc = db::file::describe(txn, id)?;
    let fields = &desc.formats[0].format.fields;
    let mut d = TemporalDef::default();
    for (c, f) in t.columns.iter().zip(fields) {
        if let Some(k) = kind_of(c.generated.as_ref()) {
            add_column(&mut d, k, f.name)?;
        }
    }
    if let Some((b, e)) = &t.period {
        set_period(&mut d, fields, &t.name.name.value, (b, e))?;
    }
    if d.is_empty() {
        return Ok(());
    }
    save_def(txn, ctx, id, &d)
}

/// `CREATE OR REPLACE TABLE` of a temporal or history table: refused
/// (`SQ20525` reason 21).
pub fn no_replace(txn: &mut Txn<'_>, id: ObjectId) -> Result<()> {
    if def_of(txn, id)?.is_some_and(|d| d.history.is_some()) || history_owner(txn, id)?.is_some() {
        return Err(reason(
            -20525,
            "428HZ",
            21,
            "a versioned table or its history table cannot be replaced",
        ));
    }
    Ok(())
}

/// `TRUNCATE` of a versioned table: refused (`SQ20525` reason 9).
pub fn no_truncate(txn: &mut Txn<'_>, id: ObjectId) -> Result<()> {
    if def_of(txn, id)?.is_some_and(|d| d.history.is_some()) {
        return Err(reason(
            -20525,
            "428HZ",
            9,
            "a versioned table cannot be truncated",
        ));
    }
    Ok(())
}

/// `DROP TABLE`: a history table while versioning is on is refused
/// (`SQL0156`); a versioned table's history table goes with it,
/// returned to be dropped after it.
pub fn dropping(txn: &mut Txn<'_>, id: ObjectId) -> Result<Option<ObjectId>> {
    if let Some((lib, file)) = history_owner(txn, id)? {
        return Err(SqlError::Coded {
            code: -156,
            state: "42809",
            what: format!("the table is the history table of {lib}/{file}"),
        });
    }
    let Some(d) = def_of(txn, id)? else {
        return Ok(None);
    };
    let Some((_, h)) = d.history else {
        return Ok(None);
    };
    let desc = db::file::describe(txn, id)?;
    let hid = db::temporal::sibling(txn, &desc, h)?;
    // The history table is no longer one, so it can be dropped.
    if let Some(hid) = hid
        && let Some(mut info) = sqlinf::load(txn, hid)?
    {
        tdef::set_history_of(&mut info, None);
        sqlinf::save(txn, hid, &info, 0)?;
    }
    Ok(hid)
}

/// `SYSTABLES.TEMPORAL_TYPE`: `S` a system-period temporal table, `H`
/// a history table, `N` neither.
pub fn temporal_type(info: Option<&SqlInfo>) -> &'static str {
    let Some(info) = info else { return "N" };
    if tdef::history_of(info).ok().flatten().is_some() {
        return "H";
    }
    match tdef::get(info).ok().flatten() {
        Some(d) if d.history.is_some() => "S",
        _ => "N",
    }
}
