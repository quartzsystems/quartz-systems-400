// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Access control as rows are read and written: the enabled permissions
//! of a table with row access control active as a filter, its enabled
//! masks (column access control active) over the values read, and the
//! check of a row inserted or updated.

use std::cell::Cell;
use std::rc::Rc;

use db::sqlinf::body::TableDef;
use db::sqlinf::control::{self, Control, ControlKind};
use db::sqlinf::{self, tag};
use store::txn::Txn;

use crate::ast::{Expr, Naming};
use crate::error::{Result, SqlError};
use crate::exec::TableInfo;
use crate::exec::eval::{Env, Evaluator, Row, Schema};

/// What is active on a table.
pub struct Active {
    /// Row access control is active: the enabled permissions' rules and
    /// the schema each reads rows by (none enabled: no rows).
    pub permits: Option<Vec<(Expr, Rc<Schema>)>>,
    /// Column access control is active: each enabled mask's field, rule
    /// and schema.
    pub masks: Vec<(usize, Expr, Rc<Schema>)>,
}

thread_local! {
    /// Masks are not applied (an `UPDATE` or `DELETE` choosing its rows).
    static UNMASKED: Cell<bool> = const { Cell::new(false) };
}

/// Reads with no masks until the guard drops.
pub struct Unmasked(bool);

impl Drop for Unmasked {
    fn drop(&mut self) {
        UNMASKED.with(|c| c.set(self.0));
    }
}

/// Read without masks while the guard lives.
#[must_use]
pub fn unmasked() -> Unmasked {
    Unmasked(UNMASKED.with(|c| c.replace(true)))
}

/// A rule parsed.
fn parse(c: &Control, naming: Naming) -> Result<Expr> {
    crate::parse::parse_expr(&c.rule, naming)
}

/// Check a permission's or mask's rule as it is made.
pub(super) fn check_rule(t: &TableInfo, c: &Control, naming: Naming) -> Result<()> {
    parse(c, naming)?;
    if let Some(col) = c.column
        && t.format.format.field(&col).is_none()
    {
        return Err(SqlError::ColumnNotFound {
            name: col.to_string(),
        });
    }
    Ok(())
}

/// The schema a rule reads a row of `t` by: its correlation name, else
/// the table's name.
fn schema_for(txn: &mut Txn<'_>, t: &TableInfo, c: &Control) -> Rc<Schema> {
    let alias = if c.correlation.is_empty() {
        crate::exec::names::sql_name(txn, t.id)
    } else {
        c.correlation.clone()
    };
    Rc::new(crate::exec::query::table_schema(t, &alias))
}

/// What is active on `t`; `None` when nothing is.
pub fn active(txn: &mut Txn<'_>, t: &TableInfo, naming: Naming) -> Result<Option<Active>> {
    if t.desc.header.sql.is_none() || t.desc.attr.kind != db::file::FileKind::Physical {
        return Ok(None);
    }
    let Some(info) = sqlinf::load(txn, t.id)? else {
        return Ok(None);
    };
    let d = info
        .first(tag::TABLE)
        .and_then(|b| TableDef::decode(b).ok())
        .unwrap_or_default();
    if !d.row_access && !d.column_access {
        return Ok(None);
    }
    let all = control::all(&info)?;
    let mut permits = Vec::new();
    let mut masks = Vec::new();
    for c in all.iter().filter(|c| c.enabled) {
        let e = parse(c, naming)?;
        match c.kind {
            ControlKind::Permission if d.row_access => permits.push((e, schema_for(txn, t, c))),
            ControlKind::Mask if d.column_access => {
                if let Some(i) = c
                    .column
                    .and_then(|n| t.format.format.field(&n))
                    .map(|(i, _)| i)
                {
                    masks.push((i, e, schema_for(txn, t, c)));
                }
            }
            _ => {}
        }
    }
    Ok(Some(Active {
        permits: d.row_access.then_some(permits),
        masks,
    }))
}

/// Whether a row (the hidden RRN first) is one a permission lets be seen.
fn permitted(
    txn: &mut Txn<'_>,
    ev: &mut Evaluator<'_>,
    permits: &[(Expr, Rc<Schema>)],
    row: &Row,
) -> Result<bool> {
    for (e, schema) in permits {
        let env = Env::default().with(schema.clone(), row.clone());
        if ev.truth(txn, e, &env)? == Some(true) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The rows the permissions let be seen.
pub fn permit_rows(
    txn: &mut Txn<'_>,
    ev: &mut Evaluator<'_>,
    a: &Active,
    rows: Vec<Row>,
) -> Result<Vec<Row>> {
    let Some(permits) = &a.permits else {
        return Ok(rows);
    };
    let mut kept = Vec::with_capacity(rows.len());
    for r in rows {
        if permitted(txn, ev, permits, &r)? {
            kept.push(r);
        }
    }
    Ok(kept)
}

/// The rows with each masked column's value its mask's (each mask over
/// the row as stored).
pub fn mask_rows(
    txn: &mut Txn<'_>,
    ev: &mut Evaluator<'_>,
    t: &TableInfo,
    a: &Active,
    mut rows: Vec<Row>,
) -> Result<Vec<Row>> {
    if a.masks.is_empty() || UNMASKED.with(Cell::get) {
        return Ok(rows);
    }
    for r in &mut rows {
        let stored = r.clone();
        for (i, e, schema) in &a.masks {
            let env = Env::default().with(schema.clone(), stored.clone());
            let v = ev.eval(txn, e, &env)?;
            let f = &t.format.format.fields[*i];
            // In the column's type, as IBM casts a mask's result.
            r[i + 1] = match v.to_field(f) {
                Ok(dv) => crate::value::Value::from_field(f, &dv).unwrap_or(v),
                Err(_) => v,
            };
        }
    }
    Ok(rows)
}

/// A row inserted or updated (the record and null map) must be one a
/// permission lets be seen (`SQ20471`).
pub fn check_row(
    txn: &mut Txn<'_>,
    ev: &mut Evaluator<'_>,
    t: &TableInfo,
    a: &Active,
    rec: &[u8],
    nulls: &[u8],
) -> Result<()> {
    let Some(permits) = &a.permits else {
        return Ok(());
    };
    let slot = db::Slot {
        rrn: 0,
        record: rec.to_vec(),
        null_map: nulls.to_vec(),
        deleted: false,
    };
    let row = crate::exec::query::row_of(txn, t, &slot)?;
    if permitted(txn, ev, permits, &row)? {
        return Ok(());
    }
    Err(SqlError::Coded {
        code: -20471,
        state: "22542",
        what: format!(
            "the row is not one the row permissions of {} let be seen",
            t.desc.name()
        ),
    })
}
