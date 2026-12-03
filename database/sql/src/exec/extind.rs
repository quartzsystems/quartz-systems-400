// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Extended indicators (`EXTIND(*YES)`): a parameter marker whose
//! indicator is -5 stands for `DEFAULT`, one whose indicator is -7 for a
//! value not assigned: in an `INSERT` row the column's default, in an
//! `UPDATE` assignment the column left as it is. Anywhere else, or as
//! part of an expression, either is `SQL0365`.

use crate::ast::{Assignment, Expr, InsertSource, Statement, Where, visit};
use crate::error::{Result, SqlError};

fn refused() -> SqlError {
    SqlError::Coded {
        code: -365,
        state: "22539",
        what: "an extended indicator value is used where it is not allowed".into(),
    }
}

/// Whether `e` uses a marked parameter anywhere.
fn uses(e: &Expr, marks: &[(usize, bool)]) -> bool {
    if let Expr::Param(k) = e {
        return marks.iter().any(|(m, _)| m == k);
    }
    visit::children(e).into_iter().any(|c| uses(c, marks))
}

/// The mark of a bare parameter marker.
fn mark(e: &Expr, marks: &[(usize, bool)]) -> Option<bool> {
    match e {
        Expr::Param(k) => marks.iter().find(|(m, _)| m == k).map(|(_, u)| *u),
        _ => None,
    }
}

/// One `SET` assignment: marked values become `DEFAULT`, columns not
/// assigned go; `None` when none is left.
fn assignment(a: &Assignment, marks: &[(usize, bool)]) -> Result<Option<Assignment>> {
    // A row-valued expression: its items, one per column.
    let values: Vec<Expr> = match a.values.as_slice() {
        [Expr::Row(items)] if a.columns.len() > 1 => items.clone(),
        v => v.to_vec(),
    };
    let mut out = Assignment {
        columns: Vec::new(),
        values: Vec::new(),
    };
    for (i, v) in values.iter().enumerate() {
        match mark(v, marks) {
            Some(true) => continue,
            Some(false) => out.values.push(Expr::Default),
            None if uses(v, marks) => return Err(refused()),
            None => out.values.push(v.clone()),
        }
        if let Some(c) = a.columns.get(i) {
            out.columns.push(c.clone());
        }
    }
    if out.columns.is_empty() {
        return Ok(None);
    }
    if a.columns.len() == 1 {
        return Ok(Some(out));
    }
    // A row assignment keeps its form.
    let items = std::mem::take(&mut out.values);
    out.values = vec![Expr::Row(items)];
    Ok(Some(out))
}

/// `st` with its marked parameters taken as `DEFAULT` or not assigned.
///
/// # Errors
/// `SQL0365` for a marked parameter anywhere else; `SQL0365` too for an
/// `UPDATE` left with nothing to assign.
pub fn apply(st: &mut Statement, marks: &[(usize, bool)]) -> Result<()> {
    if marks.is_empty() {
        return Ok(());
    }
    match st {
        Statement::Insert(i) => match &mut i.source {
            InsertSource::Values(rows) => {
                for row in rows.iter_mut() {
                    let items: &mut Vec<Expr> = match row.as_mut_slice() {
                        [Expr::Row(items)] => items,
                        _ => row,
                    };
                    for v in items.iter_mut() {
                        if mark(v, marks).is_some() {
                            *v = Expr::Default;
                        } else if uses(v, marks) {
                            return Err(refused());
                        }
                    }
                }
                Ok(())
            }
            _ => Err(refused()),
        },
        Statement::Update(u) => {
            if let Where::Cond(c) = &u.where_clause
                && uses(c, marks)
            {
                return Err(refused());
            }
            let mut set = Vec::new();
            for a in &u.set {
                if let Some(a) = assignment(a, marks)? {
                    set.push(a);
                }
            }
            if set.is_empty() {
                return Err(refused());
            }
            u.set = set;
            Ok(())
        }
        _ => Err(refused()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::Naming;

    fn parse(t: &str) -> Statement {
        crate::parse::parse(t, Naming::Sys).unwrap()
    }

    #[test]
    fn insert_takes_default() {
        let mut st = parse("INSERT INTO T (A, B) VALUES(?, ?)");
        apply(&mut st, &[(1, true)]).unwrap();
        let Statement::Insert(i) = st else { panic!() };
        let InsertSource::Values(rows) = i.source else {
            panic!()
        };
        assert_eq!(rows[0][1], Expr::Default);
    }

    #[test]
    fn update_leaves_unassigned() {
        let mut st = parse("UPDATE T SET A = ?, B = ? WHERE C = ?");
        apply(&mut st, &[(0, true), (1, false)]).unwrap();
        let Statement::Update(u) = st else { panic!() };
        assert_eq!(u.set.len(), 1);
        assert_eq!(u.set[0].values, vec![Expr::Default]);
        let mut st = parse("UPDATE T SET A = ? WHERE C = ?");
        assert!(apply(&mut st, &[(1, false)]).is_err());
        let mut st = parse("UPDATE T SET A = ? + 1");
        assert!(apply(&mut st, &[(0, false)]).is_err());
    }
}
