// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `INSTEAD OF` triggers: an `INSERT`, `UPDATE` or `DELETE` of a view
//! that has one for its event changes nothing itself. Its rows are found
//! first (the values inserted; the view's rows the condition selects, and
//! for an update their new values), then the trigger is called for each
//! row, or once for a statement trigger, as an after trigger of a table
//! is ([`super::fire`]). The count is the rows the statement named. The
//! view's records are in [`super::subject_format`], every column
//! nullable: a column an insert leaves out is null.

use std::rc::Rc;

use db::file::MemberEntry;
use db::trg::buffer::{self, Header};
use db::trg::{Call, Event, Time, Trigger};
use qsname::MemberSpec;
use store::obj::ObjectId;
use store::txn::Txn;

use crate::ast::{
    Assignment, Expr, Ident, ObjectName, Query, QueryBody, Select, SelectItem, TableRef, Where,
};
use crate::error::{Result, SqlError};
use crate::exec::dml::{assignments, build_record};
use crate::exec::eval::{Env, Evaluator};
use crate::exec::query::{run_query, table_schema};
use crate::exec::{SqlContext, TableInfo};
use crate::value::Value;

/// A view with an `INSTEAD OF` trigger for the statement's event.
pub struct View {
    /// The view as a table: its format is the trigger's.
    pub table: TableInfo,
    /// The trigger.
    pub trigger: Trigger,
}

/// The view `name` names, when it has an `INSTEAD OF` trigger for
/// `event`; `None` sends the statement its usual way.
///
/// # Errors
///
/// The view cannot be described.
pub fn target(
    txn: &mut Txn<'_>,
    ctx: &SqlContext,
    name: &ObjectName,
    event: Event,
) -> Result<Option<View>> {
    let Ok(id) = ctx.resolve_file(txn, name) else {
        return Ok(None);
    };
    if !crate::exec::view::is_view(txn, id) {
        return Ok(None);
    }
    let Some(trigger) = super::instead_of(txn, id, event)? else {
        return Ok(None);
    };
    if ctx.captured.is_some() {
        // BLOCKED(rel): a data change table reference over a view whose
        // change an INSTEAD OF trigger makes.
        return Err(SqlError::Unsupported {
            what: "a data change table reference to a view with an INSTEAD OF trigger".into(),
        });
    }
    let desc = db::file::describe(txn, id)?;
    let member = desc
        .member(MemberSpec::First)
        .copied()
        .unwrap_or(MemberEntry {
            name: desc.name(),
            srctype: None,
            object: ObjectId::NONE,
        });
    let format = super::subject_format(txn, id)?;
    Ok(Some(View {
        table: TableInfo {
            id,
            desc,
            member,
            format,
        },
        trigger,
    }))
}

/// Whether view `name` has an `INSTEAD OF` trigger for any event.
pub fn any(txn: &mut Txn<'_>, ctx: &SqlContext, name: &ObjectName) -> Result<bool> {
    let Ok(id) = ctx.resolve_file(txn, name) else {
        return Ok(false);
    };
    Ok(db::trg::list(txn, id)?
        .iter()
        .any(|t| t.time == Time::InsteadOf && t.enabled))
}

type Image = (Vec<u8>, Vec<u8>);

/// The call for one row (or none: `old` and `new` both `None`).
fn call_for(v: &View, event: Event, old: Option<&Image>, new: Option<&Image>) -> Call {
    let t = &v.table;
    let h = Header {
        file: t.desc.name(),
        library: t.desc.library_name,
        member: t.member.name,
        event,
        time: Time::InsteadOf,
        commit_level: 0,
        ccsid: 37,
        rrn: 0,
    };
    let buf = buffer::build(
        &h,
        &t.format,
        old.map(|(r, n)| (r.as_slice(), n.as_slice())),
        new.map(|(r, n)| (r.as_slice(), n.as_slice())),
    );
    Call {
        empty: old.is_none() && new.is_none(),
        ..db::trg::fire::call_of(&v.trigger, t.id, &h, buf)
    }
}

/// Make the calls; the rows' count.
fn fire(txn: &mut Txn<'_>, ctx: &SqlContext, v: &View, mut calls: Vec<Call>) -> Result<u64> {
    let n = u64::try_from(calls.len()).unwrap_or(u64::MAX);
    if calls.is_empty() && v.trigger.statement {
        calls.push(call_for(v, v.trigger.event, None, None));
    }
    super::fire::fire_calls(txn, ctx, calls)?;
    Ok(n)
}

/// `INSERT` into the view: `rows` hold values for the fields `idx`,
/// `None` for `DEFAULT` (null).
///
/// # Errors
///
/// A value does not fit its column; a call failed.
pub fn insert(
    txn: &mut Txn<'_>,
    ctx: &mut SqlContext,
    v: &View,
    idx: &[usize],
    rows: Vec<Vec<Option<Value>>>,
) -> Result<u64> {
    let width = v.table.format.format.fields.len();
    let mut calls = Vec::with_capacity(rows.len());
    for r in rows {
        let mut per_field = vec![Some(Value::Null); width];
        for (k, &fi) in idx.iter().enumerate() {
            per_field[fi] = Some(r.get(k).cloned().flatten().unwrap_or(Value::Null));
        }
        let new = build_record(txn, &v.table, &per_field, None)?;
        calls.push(call_for(v, Event::Insert, None, Some(&new)));
    }
    fire(txn, ctx, v, calls)
}

/// `UPDATE` (with `set`) or `DELETE` of the view's rows `w` selects.
///
/// # Errors
///
/// `WHERE CURRENT OF`; a value does not fit its column; a call failed.
pub fn change(
    txn: &mut Txn<'_>,
    ctx: &mut SqlContext,
    params: &[Value],
    v: &View,
    (name, alias): (&ObjectName, Option<&Ident>),
    w: &Where,
    set: Option<&[Assignment]>,
) -> Result<u64> {
    let cond: Option<Expr> = match w {
        Where::All => None,
        Where::Cond(c) => Some(c.clone()),
        Where::CurrentOf(_) => {
            // BLOCKED(rel): a positioned change of a view through its
            // INSTEAD OF trigger.
            return Err(SqlError::Unsupported {
                what: "WHERE CURRENT OF on a view with an INSTEAD OF trigger".into(),
            });
        }
    };
    let alias = alias.cloned().unwrap_or_else(|| name.name.clone());
    let q = Query::of(QueryBody::Select(Box::new(Select {
        distinct: false,
        items: vec![SelectItem::Star],
        from: vec![TableRef::Table {
            name: name.clone(),
            alias: Some(alias.clone()),
            columns: Vec::new(),
            period: None,
        }],
        where_clause: cond,
        group_by: Vec::new(),
        having: None,
    })));
    let rs = run_query(txn, ctx, params, &q, &Env::default())?;
    let schema = Rc::new(table_schema(&v.table, &alias.value));
    let event = if set.is_some() {
        Event::Update
    } else {
        Event::Delete
    };
    let mut calls = Vec::with_capacity(rs.rows.len());
    for r in rs.rows {
        let mut per_field: Vec<Option<Value>> = r.iter().cloned().map(Some).collect();
        per_field.resize(v.table.format.format.fields.len(), Some(Value::Null));
        let old = build_record(txn, &v.table, &per_field, None)?;
        let new = match set {
            None => None,
            Some(set) => {
                let mut row = Vec::with_capacity(r.len() + 1);
                row.push(Value::Null);
                row.extend(r);
                let env = Env::default().with(schema.clone(), row);
                let mut ev = Evaluator { ctx, params };
                for (i, val) in assignments(txn, &mut ev, &v.table, set, &env)? {
                    per_field[i] = Some(val.unwrap_or(Value::Null));
                }
                Some(build_record(txn, &v.table, &per_field, None)?)
            }
        };
        calls.push(call_for(v, event, Some(&old), new.as_ref()));
    }
    fire(txn, ctx, v, calls)
}
