// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `FOR SYSTEM_TIME` (and `CURRENT TEMPORAL SYSTEM_TIME`, which stands
//! for `AS OF` it): a versioned table's rows over a time are its current
//! rows and its history table's whose period meets the time, the
//! period's bounds included as Db2 includes them.
//!
//! - `AS OF t`: begin <= t and end > t.
//! - `FROM t1 TO t2`: begin < t2 and end > t1.
//! - `BETWEEN t1 AND t2`: begin <= t2 and end > t1.
//!
//! A row whose period is empty (begin = end: a delete's extra row) is
//! in none.

use qsname::Name;
use store::txn::Txn;

use super::change::register_applies;
use super::{def_of, reason};
use crate::ast::{Expr, Literal, SystemTime};
use crate::error::{Result, SqlError};
use crate::exec::eval::{Env, Evaluator, Row};
use crate::exec::{SqlContext, TableInfo};
use crate::value::{Timestamp, Value};

/// A period a scan of a versioned table reads over.
#[derive(Clone, Debug)]
pub struct Period {
    /// What was written; `None` for the register's `AS OF`.
    pub spec: Option<SystemTime>,
    /// The history table (in the table's library).
    pub history: Name,
    /// The row begin and row end fields.
    pub fields: (usize, usize),
}

/// The period a `FROM` item over `t` reads over: the one written (the
/// table versioned, `SQ20524` reason 2; not with the register set,
/// reason 6), else the register's when it applies; `None` for the
/// current rows.
pub fn period_of(
    txn: &mut Txn<'_>,
    ctx: &SqlContext,
    t: &TableInfo,
    written: Option<&SystemTime>,
) -> Result<Option<Period>> {
    let def = if t.desc.header.sql.is_none() {
        None
    } else {
        def_of(txn, t.id)?
    };
    let versioned = def.as_ref().and_then(|d| {
        let (_, h) = d.history?;
        let b = t.format.format.field(&d.row_begin?)?.0;
        let e = t.format.format.field(&d.row_end?)?.0;
        Some((h, (b, e)))
    });
    match (written, versioned) {
        (Some(_), None) => Err(reason(
            -20524,
            "428HY",
            2,
            format!("{} is not a system-period temporal table", t.desc.name()),
        )),
        (Some(_), Some(_)) if register_applies(ctx) => Err(reason(
            -20524,
            "428HY",
            6,
            "a period is not given while CURRENT TEMPORAL SYSTEM_TIME is set",
        )),
        (Some(p), Some((history, fields))) => {
            check_bounds(p)?;
            Ok(Some(Period {
                spec: Some(p.clone()),
                history,
                fields,
            }))
        }
        (None, Some((history, fields))) if register_applies(ctx) => Ok(Some(Period {
            spec: None,
            history,
            fields,
        })),
        (None, _) => Ok(None),
    }
}

/// A bound is a value, not a column or a number (`SQ20524` reason 3);
/// the null keyword is a column there (`SQL0206`).
fn check_bounds(p: &SystemTime) -> Result<()> {
    let one = |e: &Expr| -> Result<()> {
        match e {
            Expr::Literal(Literal::Null) => Err(SqlError::ColumnNotFound {
                name: "NULL".into(),
            }),
            Expr::Column(_) | Expr::Literal(Literal::Num(_)) => Err(reason(
                -20524,
                "428HY",
                3,
                "a period's bound is a timestamp value",
            )),
            _ => Ok(()),
        }
    };
    match p {
        SystemTime::AsOf(a) => one(a),
        SystemTime::FromTo(a, b) | SystemTime::Between(a, b) => {
            one(a)?;
            one(b)
        }
    }
}

/// A bound's value (`None`: null, no rows).
fn bound(
    txn: &mut Txn<'_>,
    ev: &mut Evaluator<'_>,
    e: &Expr,
    outer: &Env,
) -> Result<Option<Timestamp>> {
    let v = ev.eval(txn, e, outer)?;
    crate::exec::registers::temporal_value(&v)
}

/// Whether a row's period `(begin, end)` meets the scan's.
fn meets(spec: &(u8, String, String), begin: &str, end: &str) -> bool {
    let (kind, a, b) = spec;
    begin < end
        && match kind {
            0 => begin <= a.as_str() && end > a.as_str(),
            1 => begin < b.as_str() && end > a.as_str(),
            _ => begin <= b.as_str() && end > a.as_str(),
        }
}

/// The rows of `t` over the period: the current ones, then the history
/// table's, as rows of `t`'s schema (the hidden RRN first).
pub fn rows(
    txn: &mut Txn<'_>,
    ev: &mut Evaluator<'_>,
    table: &TableInfo,
    period: &Period,
    outer: &Env,
) -> Result<Vec<Row>> {
    // The bounds as keys that order as the times do (12 digits).
    let spec = match &period.spec {
        None => {
            let at = ev.ctx.registers.temporal.expect("applies");
            (0, at.key(), String::new())
        }
        Some(SystemTime::AsOf(a)) => match bound(txn, ev, a, outer)? {
            Some(a) => (0, a.key(), String::new()),
            None => return Ok(Vec::new()),
        },
        Some(SystemTime::FromTo(a, b) | SystemTime::Between(a, b)) => {
            let kind = if matches!(period.spec, Some(SystemTime::FromTo(..))) {
                1
            } else {
                2
            };
            match (bound(txn, ev, a, outer)?, bound(txn, ev, b, outer)?) {
                (Some(a), Some(b)) => (kind, a.key(), b.key()),
                _ => return Ok(Vec::new()),
            }
        }
    };
    let hdesc = db::temporal::history_desc(txn, &table.desc, period.history)?;
    db::auth::check_open(txn, table.id, db::Usage::INPUT)?;
    db::auth::check_open(txn, hdesc.id, db::Usage::INPUT)?;
    let hmember =
        *hdesc
            .member(qsname::MemberSpec::First)
            .ok_or_else(|| SqlError::ObjectNotFound {
                name: format!("{} (no member)", hdesc.name()),
                kind: "table",
            })?;
    let history = TableInfo {
        id: hdesc.id,
        format: hdesc.formats[0].clone(),
        member: hmember,
        desc: hdesc,
    };
    let mut out = Vec::new();
    for src in [table, &history] {
        let m = db::Member::open(txn, &src.desc, &src.member)?;
        let mut rrn = 1;
        loop {
            let slots = m.scan(txn, rrn, 256)?;
            let Some(last) = slots.last() else { break };
            rrn = last.rrn + 1;
            for s in &slots {
                let row = crate::exec::query::row_of(txn, src, s)?;
                let key = |v: &Value| v.as_timestamp().map(|t| t.key()).unwrap_or_default();
                let (b, e) = (
                    key(&row[period.fields.0 + 1]),
                    key(&row[period.fields.1 + 1]),
                );
                if meets(&spec, &b, &e) {
                    out.push(row);
                }
            }
        }
    }
    Ok(out)
}
