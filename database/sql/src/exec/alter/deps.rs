// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! What depends on the columns an `ALTER TABLE` drops or changes: the
//! indexes, views and logical files over the table, the views whose
//! queries read it, its triggers. `DROP COLUMN ... CASCADE` (the
//! default) drops those that use a dropped column first, `RESTRICT`
//! refuses (`SQL0478`); a dependent that cannot take a changed column
//! refuses the statement. The rest are kept: `db::chg` re-derives the
//! logical files once the records are converted, and [`refresh`] gives
//! the views that run their queries the new column types.

use db::format::FormatDef;
use qsname::Name;
use store::obj::{ObjectId, ops};
use store::txn::Txn;

use super::super::{SqlContext, TableInfo, drop, names, view};
use crate::ast::{Ident, ObjectName};
use crate::error::{Result, SqlError};
use crate::lex::{Tok, tokenize};

/// A column the statement drops: its system name, its SQL name and
/// whether `CASCADE` applies.
pub struct Dropped {
    /// System name.
    pub field: Name,
    /// SQL name (the alias, else the system name).
    pub sql: String,
    /// `CASCADE`.
    pub cascade: bool,
}

fn refused(what: String) -> SqlError {
    SqlError::Integrity {
        sqlcode: -478,
        sqlstate: "42893",
        what,
    }
}

/// Drop or refuse what uses the dropped columns, and refuse a dependent
/// that cannot take the new format `new`.
pub fn settle(
    txn: &mut Txn<'_>,
    ctx: &mut SqlContext,
    table: &TableInfo,
    new: &FormatDef,
    dropped: &[Dropped],
) -> Result<()> {
    let id = table.id;
    // Logical files: indexes, views that are logical files, DDS files.
    for u in db::chg::deps::dependents_using(txn, id, new)? {
        let who = names::sql_name(txn, u.file);
        let d = dropped.iter().find(|d| d.field == u.field);
        match d {
            Some(d) if u.dropped && d.cascade => {
                if ops::read_header(txn, u.file).is_ok() {
                    drop::drop_with_dependents(txn, ctx, u.file)?;
                }
            }
            Some(d) if u.dropped => {
                return Err(refused(format!("column {} is used by {who}", d.sql)));
            }
            _ => {
                return Err(refused(format!(
                    "{who} cannot take the new definition of column {}",
                    u.field
                )));
            }
        }
    }
    if dropped.is_empty() {
        return Ok(());
    }
    // Views that run their queries over the table.
    for v in view::dependents(txn, ctx, id)? {
        if ops::read_header(txn, v).is_err() || is_logical(txn, v) {
            continue;
        }
        let Some((def, _)) = view::definition(txn, v) else {
            continue;
        };
        let Some(d) = dropped.iter().find(|d| reads(&def.query, d)) else {
            continue;
        };
        if !d.cascade {
            let who = names::sql_name(txn, v);
            return Err(refused(format!("column {} is used by {who}", d.sql)));
        }
        drop::drop_with_dependents(txn, ctx, v)?;
    }
    // The table's triggers.
    let lib = table.desc.library_name;
    let file = table.desc.name();
    for t in db::trg::list(txn, id)? {
        let Some(d) = dropped.iter().find(|d| {
            t.columns.contains(&d.field)
                || t.def.as_ref().is_some_and(|x| {
                    x.columns
                        .iter()
                        .any(|c| (c.0, c.1, c.2) == (lib, file, d.field))
                })
        }) else {
            continue;
        };
        if !d.cascade {
            return Err(refused(format!(
                "column {} is used by trigger {}",
                d.sql, t.name
            )));
        }
        if t.sql {
            let name = ObjectName {
                schema: Some(view::ident_of(t.library)),
                name: Ident {
                    value: t.name.clone(),
                    delimited: true,
                },
            };
            super::super::trigger::drop(txn, ctx, &name)?;
        } else {
            db::trg::ops::remove(
                txn,
                id,
                &db::trg::ops::Pick::Named(t.name.clone(), Some(t.library)),
                ctx.clock(),
            )?;
        }
    }
    Ok(())
}

fn is_logical(txn: &mut Txn<'_>, id: ObjectId) -> bool {
    db::file::describe(txn, id).is_ok_and(|d| d.attr.kind == db::file::FileKind::Logical)
}

/// Whether a view's query names the column, or reads every column
/// (`*`, `T.*`): by its tokens, so a column of the same name in another
/// table of the query counts too.
fn reads(query: &str, d: &Dropped) -> bool {
    let Ok(toks) = tokenize(query) else {
        return true;
    };
    let sys = d.field.to_string();
    let mut prev: Option<&Tok> = None;
    for t in &toks {
        let hit = match &t.tok {
            Tok::Word(w) => *w == sys || w.eq_ignore_ascii_case(&d.sql),
            Tok::Delimited(x) => *x == d.sql || *x == sys,
            Tok::Sym("*") => {
                matches!(prev, Some(Tok::Sym("," | ".")))
                    || matches!(prev, Some(Tok::Word(w)) if w == "SELECT" || w == "DISTINCT" || w == "ALL")
            }
            _ => false,
        };
        if hit {
            return true;
        }
        prev = Some(&t.tok);
    }
    false
}

/// The views that run their queries over the table, directly or through
/// other views, take their columns' new types.
pub fn refresh(txn: &mut Txn<'_>, ctx: &mut SqlContext, id: ObjectId) -> Result<()> {
    let mut todo = vec![id];
    let mut seen: Vec<ObjectId> = Vec::new();
    while let Some(f) = todo.pop() {
        for v in view::dependents(txn, ctx, f)? {
            if seen.contains(&v) {
                continue;
            }
            seen.push(v);
            if !is_logical(txn, v) {
                view::refresh(txn, ctx, v)?;
            }
            todo.push(v);
        }
    }
    Ok(())
}
