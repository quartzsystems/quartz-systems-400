// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `ALTER TABLE` of a temporal or history table: what it may not do
//! (checked before anything changes), `ADD` and `DROP VERSIONING`, and
//! after the format changed the definition kept in step, the rows there
//! given their system times, and the history table given the columns
//! its table was.

use db::sqlinf::temporal::{self as tdef, TemporalDef};
use store::txn::Txn;

use super::{add_column, def_of, history_owner, kind_of, reason, save_def, set_period};
use crate::ast::{AlterAction, AlterTable, ColumnDef, ObjectName};
use crate::error::{Result, SqlError};
use crate::exec::{SqlContext, TableInfo};

/// What an `ALTER TABLE` statement may do to a temporal or history
/// table, before anything changes. `ADD` and `DROP VERSIONING` (alone in
/// their statement) are done here: true then.
pub fn before(
    txn: &mut Txn<'_>,
    ctx: &mut SqlContext,
    table: &TableInfo,
    stmt: &AlterTable,
) -> Result<bool> {
    match stmt.actions.as_slice() {
        [AlterAction::AddVersioning { history, extra_row }] => {
            add_versioning(txn, ctx, table, history, *extra_row)?;
            return Ok(true);
        }
        [AlterAction::DropVersioning] => {
            drop_versioning(txn, ctx, table)?;
            return Ok(true);
        }
        _ => {}
    }
    let def = def_of(txn, table.id)?;
    let versioned = def.as_ref().is_some_and(|d| d.history.is_some());
    let history = history_owner(txn, table.id)?.is_some();
    let in_def = |c: &crate::ast::Ident| -> bool {
        let Some(d) = &def else { return false };
        table
            .field(&c.value)
            .is_some_and(|(_, f)| [d.row_begin, d.row_end, d.trans_start].contains(&Some(f.name)))
    };
    for act in &stmt.actions {
        match act {
            AlterAction::AddColumn(_) if history => {
                return Err(reason(
                    -20525,
                    "428HZ",
                    13,
                    "a column is added to a history table through its table",
                ));
            }
            AlterAction::AddConstraint(c) if history && is_primary(c) => {
                return Err(reason(
                    -20525,
                    "428HZ",
                    11,
                    "a history table has no primary key",
                ));
            }
            AlterAction::AddPeriod(..) if history => {
                return Err(reason(-20525, "428HZ", 1, "a history table has no period"));
            }
            AlterAction::DropPeriod if versioned => {
                return Err(reason(
                    -20525,
                    "428HZ",
                    2,
                    "the period of a versioned table stays while versioning is on",
                ));
            }
            AlterAction::DropPeriod if !def.as_ref().is_some_and(|d| d.period) => {
                return Err(SqlError::Coded {
                    code: -204,
                    state: "42704",
                    what: format!("{} has no SYSTEM_TIME period", stmt.name),
                });
            }
            AlterAction::DropColumn { .. } if versioned || history => {
                return Err(reason(
                    -196,
                    "42817",
                    if history { 6 } else { 5 },
                    "a column of a versioned table or its history table stays",
                ));
            }
            AlterAction::DropColumn { name, .. }
                if in_def(name) && def.as_ref().is_some_and(|d| d.period) =>
            {
                return Err(reason(
                    -196,
                    "42817",
                    5,
                    format!("column {} is in the SYSTEM_TIME period", name.value),
                ));
            }
            AlterAction::SetDefault(name, _) | AlterAction::DropIdentity(name) if in_def(name) => {
                return Err(SqlError::Integrity {
                    sqlcode: -574,
                    sqlstate: "42894",
                    what: format!("column {} is generated: it has no default", name.value),
                });
            }
            AlterAction::DropGenerated(name) if in_def(name) => {
                return Err(SqlError::Integrity {
                    sqlcode: -190,
                    sqlstate: "42837",
                    what: format!("column {} stays a system-time column", name.value),
                });
            }
            AlterAction::AddVersioning { .. } | AlterAction::DropVersioning => {
                return Err(SqlError::Coded {
                    code: -104,
                    state: "42601",
                    what: "ADD or DROP VERSIONING is alone in its statement".into(),
                });
            }
            _ => {}
        }
    }
    Ok(false)
}

fn is_primary(c: &crate::ast::Constraint) -> bool {
    matches!(c, crate::ast::Constraint::PrimaryKey { .. })
}

/// After the format changed: the definition takes the system-time
/// columns added, the period added or dropped and the columns dropped;
/// rows there take their system times; a versioned table's history
/// table takes the columns added and the types changed.
pub fn after(
    txn: &mut Txn<'_>,
    ctx: &mut SqlContext,
    table: &TableInfo,
    stmt: &AlterTable,
) -> Result<()> {
    let adds = stmt.actions.iter().any(|a| {
        matches!(a, AlterAction::AddPeriod(..))
            || matches!(a, AlterAction::AddColumn(c) if kind_of(c.generated.as_ref()).is_some())
    });
    let before = def_of(txn, table.id)?.unwrap_or_default();
    if before.is_empty() && !adds {
        return Ok(());
    }
    let desc = db::file::describe(txn, table.id)?;
    let fields = &desc.formats[0].format.fields;
    let mut d = before.clone();
    // Columns the statement dropped leave the definition.
    for slot in [&mut d.row_begin, &mut d.row_end, &mut d.trans_start] {
        if slot.is_some_and(|n| !fields.iter().any(|f| f.name == n)) {
            *slot = None;
        }
    }
    let mut added = Vec::new();
    for act in &stmt.actions {
        if let AlterAction::AddColumn(c) = act
            && let Some(k) = kind_of(c.generated.as_ref())
        {
            let f = fields
                .iter()
                .find(|f| {
                    f.alias.as_deref() == Some(c.name.value.as_str())
                        || f.name.to_string() == c.name.value
                })
                .ok_or_else(|| SqlError::ColumnNotFound {
                    name: c.name.value.clone(),
                })?;
            add_column(&mut d, k, f.name)?;
            added.push(f.name);
        }
    }
    for act in &stmt.actions {
        match act {
            AlterAction::AddPeriod(b, e) => {
                if d.period {
                    return Err(reason(
                        -20491,
                        "428HN",
                        6,
                        "a table has one SYSTEM_TIME period",
                    ));
                }
                set_period(&mut d, fields, &stmt.name.name.value, (b, e))?;
            }
            AlterAction::DropPeriod => d.period = false,
            _ => {}
        }
    }
    if d != before {
        save_def(txn, ctx, table.id, &d)?;
    }
    if !added.is_empty() {
        fill_rows(txn, table.id, &d)?;
    }
    if let Some((_, h)) = d.history {
        follow(txn, ctx, table, stmt, h)?;
    }
    Ok(())
}

/// Give every row there the system times of [`db::temporal::Temporal::fill_existing`].
fn fill_rows(txn: &mut Txn<'_>, id: store::obj::ObjectId, d: &TemporalDef) -> Result<()> {
    let desc = db::file::describe(txn, id)?;
    let Some(t) = db::temporal::Temporal::of(d, &desc.formats[0]) else {
        return Ok(());
    };
    for e in &desc.members {
        let mut m = db::member::Member::open(txn, &desc, e)?;
        let fmt = m.format().clone();
        let mut rrn = 1;
        loop {
            let slots = m.scan(txn, rrn, 256)?;
            let Some(last) = slots.last() else { break };
            rrn = last.rrn + 1;
            for s in &slots {
                let (mut rec, mut nulls) = (s.record.clone(), s.null_map.clone());
                t.fill_existing(&fmt, &mut rec, &mut nulls)?;
                m.update(txn, s.rrn, &rec, &nulls)?;
            }
        }
    }
    Ok(())
}

/// The history table takes the columns added (plain: a history table
/// generates nothing) and the types changed.
fn follow(
    txn: &mut Txn<'_>,
    ctx: &mut SqlContext,
    table: &TableInfo,
    stmt: &AlterTable,
    history: qsname::Name,
) -> Result<()> {
    let actions: Vec<AlterAction> = stmt
        .actions
        .iter()
        .filter_map(|a| match a {
            AlterAction::AddColumn(c) => Some(AlterAction::AddColumn(ColumnDef {
                generated: None,
                identity: None,
                default: c.default.clone(),
                constraints: Vec::new(),
                ..c.clone()
            })),
            AlterAction::SetDataType(..) => Some(a.clone()),
            _ => None,
        })
        .collect();
    if actions.is_empty() {
        return Ok(());
    }
    let name = ObjectName {
        schema: Some(crate::ast::Ident {
            value: table.desc.library_name.to_string(),
            delimited: true,
        }),
        name: crate::ast::Ident {
            value: history.to_string(),
            delimited: true,
        },
    };
    crate::exec::alter::alter_table_as(txn, ctx, &AlterTable { name, actions }, true)
}

/// `ADD VERSIONING USE HISTORY TABLE h [ON DELETE ADD EXTRA ROW]`.
fn add_versioning(
    txn: &mut Txn<'_>,
    ctx: &mut SqlContext,
    table: &TableInfo,
    history: &ObjectName,
    extra_row: bool,
) -> Result<()> {
    let mut d = def_of(txn, table.id)?.unwrap_or_default();
    if d.history.is_some() || history_owner(txn, table.id)?.is_some() {
        return Err(reason(
            -20490,
            "428HM",
            1,
            "the table is already versioned or is a history table",
        ));
    }
    if !d.period || d.trans_start.is_none() {
        return Err(reason(
            -20490,
            "428HM",
            2,
            "a versioned table has a SYSTEM_TIME period and a transaction start ID column",
        ));
    }
    // The history table is found first (`SQL0204`).
    let hid = ctx.resolve_file(txn, history)?;
    let bad = |n: u8, what: &str| reason(-20523, "428HX", n, what.to_string());
    if crate::exec::view::is_view(txn, hid) {
        return Err(bad(1, "a history table is a table, not a view"));
    }
    let h = ctx.resolve_table(txn, history)?;
    if h.desc.attr.kind != db::file::FileKind::Physical || history_owner(txn, h.id)?.is_some() {
        return Err(bad(1, "the history table is not a table that can be one"));
    }
    if h.id == table.id {
        return Err(bad(5, "a table is not its own history table"));
    }
    if let Some(hd) = def_of(txn, h.id)? {
        return Err(if hd.period {
            bad(5, "the history table has a period")
        } else {
            bad(4, "the history table has a generated column")
        });
    }
    let generated = h.format.format.fields.iter().any(|f| f.identity.is_some())
        || db::sqlinf::seq::columns(txn, h.id)?
            .iter()
            .any(|c| !matches!(c.kind, db::sqlinf::seq::ColumnKind::Plain));
    if generated {
        return Err(bad(4, "the history table has a generated column"));
    }
    let (tf, hf) = (&table.format.format.fields, &h.format.format.fields);
    if tf.len() != hf.len() {
        return Err(bad(7, "the history table has another number of columns"));
    }
    for (a, b) in tf.iter().zip(hf) {
        let same = a.name == b.name
            && a.alias == b.alias
            && a.data_type == b.data_type
            && a.length == b.length
            && a.decimals == b.decimals
            && a.allow_null == b.allow_null;
        if !same {
            return Err(bad(
                10,
                &format!("column {} of the history table is not the table's", b.name),
            ));
        }
    }
    if h.desc.header.library != table.desc.header.library {
        return Err(SqlError::Unsupported {
            what: "a history table in another schema; BLOCKED(rel): history tables beside their table only".into(),
        });
    }
    d.history = Some((h.desc.library_name, h.desc.name()));
    d.extra_row = extra_row;
    save_def(txn, ctx, table.id, &d)?;
    let of = (table.desc.library_name, table.desc.name());
    super::update_info(txn, ctx, h.id, |info| tdef::set_history_of(info, Some(of)))
}

/// `DROP VERSIONING`: both tables are plain again (the history table
/// keeps its rows).
fn drop_versioning(txn: &mut Txn<'_>, ctx: &mut SqlContext, table: &TableInfo) -> Result<()> {
    let Some(mut d) = def_of(txn, table.id)?.filter(|d| d.history.is_some()) else {
        return Err(reason(-20525, "428HZ", 4, "the table is not versioned"));
    };
    let (_, h) = d.history.take().expect("versioned");
    d.extra_row = false;
    save_def(txn, ctx, table.id, &d)?;
    if let Some(hid) = db::temporal::sibling(txn, &table.desc, h)? {
        super::update_info(txn, ctx, hid, |info| tdef::set_history_of(info, None))?;
    }
    Ok(())
}
