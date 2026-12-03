// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The calls a statement makes once it has changed every row: `MODE
//! DB2SQL` after triggers, statement triggers and a view's `INSTEAD OF`
//! triggers. They go trigger by trigger in `ACTION_ORDER` (the primary:
//! a statement trigger made first fires before a row trigger made after
//! it, each row trigger over every row before the next); a statement
//! trigger is called once, with no record, however many rows there were;
//! a trigger with transition tables finds them filled with the
//! statement's rows (`db::trg::transition`) before its first call.
//!
//! A trigger's statements may fire the same trigger again, which fills
//! the same tables: when the inner calls end, the outer statement's rows
//! are put back.

use std::cell::RefCell;

use db::FormatDef;
use db::trg::transition::{self, Tables};
use db::trg::{Call, Failure, buffer};
use qsname::Name;
use store::obj::ObjectId;
use store::txn::Txn;

use crate::error::{Result, SqlError};
use crate::exec::SqlContext;
use crate::exec::routine::midcall;

/// One filled transition table: the job's `QTEMP`, the table, its
/// format and rows.
struct Filled {
    qtemp: ObjectId,
    name: Name,
    fmt: FormatDef,
    rows: Vec<(Vec<u8>, Vec<u8>)>,
}

thread_local! {
    /// The transition tables of the triggers being called, innermost last.
    static FILLED: RefCell<Vec<Filled>> = const { RefCell::new(Vec::new()) };
}

/// Fill `tables` with the rows of `group`; how many entries were pushed
/// on [`FILLED`].
fn fill(txn: &mut Txn<'_>, ctx: &SqlContext, tables: &Tables, group: &[Call]) -> Result<usize> {
    let qtemp = ctx.make_qtemp(txn)?;
    let fmt = super::subject_format(txn, group[0].subject)?;
    let mut pushed = 0;
    for (name, new) in [(tables.old, false), (tables.new, true)] {
        let Some(name) = name else { continue };
        let rows = transition::rows_of(&fmt, &group.iter().collect::<Vec<_>>(), new);
        transition::fill(
            txn,
            ctx.job,
            ctx.locks.clone(),
            qtemp,
            name,
            &fmt,
            &rows,
            ctx.clock(),
        )?;
        FILLED.with(|f| {
            f.borrow_mut().push(Filled {
                qtemp,
                name,
                fmt: fmt.clone(),
                rows,
            });
        });
        pushed += 1;
    }
    Ok(pushed)
}

/// The `n` innermost tables are done with: an outer trigger's rows in
/// the same tables are put back.
fn unfill(txn: &mut Txn<'_>, ctx: &SqlContext, n: usize) -> Result<()> {
    let done: Vec<Filled> = FILLED.with(|f| {
        let mut f = f.borrow_mut();
        let at = f.len().saturating_sub(n);
        f.split_off(at)
    });
    for d in done {
        let outer = FILLED.with(|f| {
            f.borrow()
                .iter()
                .rev()
                .find(|o| o.qtemp == d.qtemp && o.name == d.name)
                .map(|o| (o.fmt.clone(), o.rows.clone()))
        });
        if let Some((fmt, rows)) = outer {
            transition::fill(
                txn,
                ctx.job,
                ctx.locks.clone(),
                d.qtemp,
                d.name,
                &fmt,
                &rows,
                ctx.clock(),
            )?;
        }
    }
    Ok(())
}

/// Make one call through the context's caller.
fn call_one(txn: &mut Txn<'_>, ctx: &SqlContext, call: &mut Call) -> Result<()> {
    call.deferred = false;
    let r: std::result::Result<(), Failure> = if let Some(c) = &ctx.triggers {
        c.borrow_mut().call(txn, call)
    } else if let Some(m) = &ctx.midcall {
        midcall::call_now(m, txn, call)
    } else {
        return Err(db::DbError::TriggerNotCallable {
            file: call.file.to_string(),
        }
        .into());
    };
    r.map_err(|f| SqlError::from(db::trg::fire::failed(call.file, &call.trigger, false, f)))
}

/// Make `calls`, as the module says.
///
/// # Errors
///
/// A call failed (`SQL0723`, `SQL0443`, `SQL0204`): the later ones are
/// not made; a transition table could not be filled.
pub fn fire_calls(txn: &mut Txn<'_>, ctx: &SqlContext, mut calls: Vec<Call>) -> Result<()> {
    if calls.is_empty() {
        return Ok(());
    }
    let mut subjects: Vec<ObjectId> = Vec::new();
    for c in &calls {
        if !subjects.contains(&c.subject) {
            subjects.push(c.subject);
        }
    }
    // Stable: a row trigger's calls stay in the order the rows changed.
    calls.sort_by_key(|c| (subjects.iter().position(|s| *s == c.subject), c.order));
    let mut rest = calls.as_mut_slice();
    while let Some(first) = rest.first() {
        let key = (first.subject, first.order);
        let n = rest
            .iter()
            .take_while(|c| (c.subject, c.order) == key)
            .count();
        let (group, tail) = rest.split_at_mut(n);
        rest = tail;
        let pushed = match group[0].tables.clone() {
            Some(t) => fill(txn, ctx, &t, group)?,
            None => 0,
        };
        let r = if group[0].statement {
            // Once, with no record: the first call that had a row, or the
            // one for no row.
            let at = group.iter().position(|c| !c.empty).unwrap_or(0);
            let mut c = group[at].clone();
            buffer::blank_images(&mut c.buffer);
            call_one(txn, ctx, &mut c)
        } else {
            group
                .iter_mut()
                .filter(|c| !c.empty)
                .try_for_each(|c| call_one(txn, ctx, c))
        };
        let u = unfill(txn, ctx, pushed);
        r?;
        u?;
    }
    Ok(())
}
