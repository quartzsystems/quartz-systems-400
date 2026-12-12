// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! What a select is checked and typed with before its rows are read: the
//! column names its clauses use (`SQL0206`, `SQL0205` for a known table's
//! missing column, as the primary answers even over an empty table) and
//! the type of each scalar subquery in its select list.

use std::rc::Rc;

use store::txn::Txn;

use super::super::eval::{Env, Schema};
use super::super::restype::{Scope, SqlType, of_field};
use super::super::{SqlContext, registers};
use super::run_body;
use crate::ast::{Expr, Function, Query};
use crate::error::{Result, SqlError};
use crate::value::Value;

/// Every column `e` names is in `scope`, a global variable, or a word a
/// function takes in its place; else the error IBM gives.
pub(super) fn known(e: &Expr, scope: &Scope<'_>) -> Result<()> {
    match e {
        Expr::Column(c) => {
            let table = c.table.as_ref().map(|t| t.value.as_str());
            let name = c.column.value.as_str();
            if scope.has(table, name)
                || scope
                    .variables
                    .iter()
                    .any(|(q, n, _)| q.as_deref() == table && n == name)
                || (table.is_none()
                    && !c.column.delimited
                    && registers::global(Some("QSYS2"), name).is_some())
            {
                return Ok(());
            }
            match table {
                // A table of the query without the column.
                Some(t) if scope.frames.iter().any(|s| s.has_table(t)) => Err(SqlError::Coded {
                    code: -205,
                    state: "42703",
                    what: format!("column {name} is not in table {t}"),
                }),
                Some(t) => Err(SqlError::ColumnNotFound {
                    name: format!("{t}.{name}"),
                }),
                None => Err(SqlError::ColumnNotFound { name: name.into() }),
            }
        }
        // A subquery checks its own names when it is planned.
        Expr::Subquery(_) | Expr::Exists(..) => Ok(()),
        Expr::Function(f) => {
            for (i, a) in f.args.iter().enumerate() {
                if !keyword(f, i, a) {
                    known(a, scope)?;
                }
            }
            Ok(())
        }
        e => crate::ast::visit::children(e)
            .into_iter()
            .try_for_each(|c| known(c, scope)),
    }
}

/// Whether argument `pos` of `func` is a word the function reads as a keyword
/// or a name of its own (as the evaluator does).
fn keyword(func: &Function, pos: usize, arg: &Expr) -> bool {
    let name = func.name.as_str();
    // JSON and XML functions, arrays and RRN read their arguments their own way.
    if name.starts_with("JSON") || name.starts_with("XML") || name.starts_with('*') || name == "RRN"
    {
        return true;
    }
    let Expr::Column(col) = arg else {
        return false;
    };
    if col.table.is_some() || col.column.delimited {
        return false;
    }
    let w = col.column.value.as_str();
    (pos == 0 && name == "EXTRACT")
        || (pos == 1
            && matches!(name, "CHAR" | "VARCHAR")
            && matches!(w, "ISO" | "USA" | "EUR" | "JIS" | "LOCAL"))
        || (pos == 1
            && name == "STRIP"
            && matches!(w, "B" | "L" | "T" | "BOTH" | "LEADING" | "TRAILING"))
        || (pos == 3
            && matches!(name, "SUBSTRING" | "SUBSTR")
            && matches!(w, "OCTETS" | "CODEUNITS16" | "CODEUNITS32"))
}

/// The scalar subqueries of `exprs`, outside other subqueries.
fn scalar<'q>(e: &'q Expr, out: &mut Vec<&'q Query>) {
    if let Expr::Subquery(q) = e {
        out.push(q);
        return;
    }
    for c in crate::ast::visit::children(e) {
        scalar(c, out);
    }
}

/// The type of each scalar subquery of `exprs`: its column's as the
/// subquery is planned against a row of nulls of `schema`, null-capable
/// (no row is a null). A subquery whose column has no type is left out.
pub(super) fn subqueries<'q>(
    txn: &mut Txn<'_>,
    ctx: &mut SqlContext,
    params: &[Value],
    exprs: impl Iterator<Item = &'q Expr>,
    outer: &Env,
    schema: &Rc<Schema>,
) -> Result<Vec<(&'q Query, SqlType)>> {
    let mut found = Vec::new();
    for e in exprs {
        scalar(e, &mut found);
    }
    if found.is_empty() {
        return Ok(Vec::new());
    }
    let env = outer.with(schema.clone(), vec![Value::Null; schema.cols.len()]);
    let mut out = Vec::with_capacity(found.len());
    for q in found {
        let kept = (std::mem::take(&mut ctx.explain), ctx.warning.take());
        let r = run_body(txn, ctx, params, q, &env, true);
        (ctx.explain, ctx.warning) = kept;
        let (s, _) = r?;
        let mut visible = s.cols.iter().filter(|c| !c.hidden);
        if let (Some(c), None) = (visible.next(), visible.next())
            && let Some(f) = &c.field
        {
            out.push((q, of_field(f).nullable(true)));
        }
    }
    Ok(out)
}
