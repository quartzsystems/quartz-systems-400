// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A data change of a temporal or history table, before any row is
//! touched: what is refused, and the journals a versioned table's
//! update or delete needs (checked up front, as pub400 checks them
//! before the values given). The rows themselves are stamped and their
//! history written by the database (`db::odp::temporal`).

use db::trg::Event;
use store::txn::Txn;

use super::{def_of, history_owner};
use crate::error::{Result, SqlError};
use crate::exec::{SqlContext, TableInfo};
use crate::value::Value;

/// Whether `CURRENT TEMPORAL SYSTEM_TIME` applies to the statement: set,
/// and not `SYSTIME(*NO)`.
pub fn register_applies(ctx: &SqlContext) -> bool {
    ctx.registers.temporal.is_some() && !crate::options::current().systime_no
}

/// Check a change of `t` for `event` before it starts.
pub fn check(txn: &mut Txn<'_>, ctx: &SqlContext, t: &TableInfo, event: Event) -> Result<()> {
    if t.desc.header.sql.is_none() {
        return Ok(());
    }
    if matches!(event, Event::Insert | Event::Update) && history_owner(txn, t.id)?.is_some() {
        return Err(SqlError::Coded {
            code: -150,
            state: "42807",
            what: format!(
                "rows of history table {} are written by its table's changes",
                t.desc.name()
            ),
        });
    }
    let Some(d) = def_of(txn, t.id)? else {
        return Ok(());
    };
    let Some((_, h)) = d.history else {
        return Ok(());
    };
    if register_applies(ctx) {
        return Err(SqlError::Coded {
            code: -20535,
            state: "51046",
            what: format!(
                "{} is not changed while CURRENT TEMPORAL SYSTEM_TIME is set",
                t.desc.name()
            ),
        });
    }
    if matches!(event, Event::Update | Event::Delete) {
        // The history table is named first, as pub400 names it.
        let hd = db::temporal::history_desc(txn, &t.desc, h)?;
        for d in [&hd, &t.desc] {
            if !db::temporal::journaled(d) {
                return Err(db::DbError::VersioningNeedsJournal {
                    file: d.name().to_string(),
                }
                .into());
            }
        }
    }
    Ok(())
}

/// The fields of `t`'s system-time columns: their values are generated.
pub fn generated_fields(txn: &mut Txn<'_>, t: &TableInfo) -> Result<Vec<usize>> {
    let Some(d) = def_of(txn, t.id)? else {
        return Ok(Vec::new());
    };
    Ok([d.row_begin, d.row_end, d.trans_start]
        .into_iter()
        .flatten()
        .filter_map(|n| t.format.format.field(&n).map(|(i, _)| i))
        .collect())
}

/// What a system-time column holds until the database stamps it.
#[must_use]
pub fn placeholder(ctx: &SqlContext) -> Value {
    let (secs, picos) = ctx.clock_picos();
    let d = db::record::datetime::Date::from_unix(secs);
    let t = db::record::datetime::Time::from_unix(secs);
    Value::Timestamp(crate::value::Timestamp::new(d, t, picos).with_precision(12))
}

/// The path's system times follow a fixed clock when the context has
/// one (local time, as the database's clock gives it).
pub fn set_clock(ctx: &SqlContext, o: &mut db::Odp) {
    if let Some(utc) = ctx.now {
        o.set_clock(Some(
            utc.saturating_add_signed(ctx.registers.offset_at(utc)),
        ));
    }
}
