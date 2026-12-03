// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A program's options for the run of one of its statements: the
//! default schema (`DFTRDBCOL`, and for dynamic statements under
//! `DYNDFTCOL(*YES)`), the path (`SQLPATH`) and the `DECFLOAT` rounding
//! mode (`DECFLTRND`) of static statements, the extended indicators.
//! What the statement itself sets (`SET SCHEMA`, `SET PATH`, `SET
//! CURRENT DECFLOAT ROUNDING MODE`) stays; the rest goes back after.

use qsname::Name;

use super::{Desc, Op};
use crate::exec::SqlContext;
use crate::options::Settings;

/// What a statement's options replaced: the value before, and the one
/// put in force (to tell whether the statement changed it).
pub(super) struct Saved {
    schema: Option<(Option<Name>, Option<Name>)>,
    path: Option<(Option<String>, Option<String>)>,
    rounding: Option<(qdecimal::DfRounding, qdecimal::DfRounding)>,
}

/// Whether a statement is dynamic: its text comes at run time.
#[must_use]
pub fn is_dynamic(d: &Desc) -> bool {
    match d.op {
        Op::Prepare | Op::ExecImm | Op::Execute | Op::Describe => true,
        Op::Open => !d.stmt.is_empty(),
        _ => false,
    }
}

/// The extended indicator marks a descriptor carries (`D0,U3`).
fn marks(text: &str) -> Vec<(usize, bool)> {
    text.split(',')
        .filter_map(|m| {
            let (unassigned, n) = match m.split_at_checked(1)? {
                ("D", n) => (false, n),
                ("U", n) => (true, n),
                _ => return None,
            };
            Some((n.parse().ok()?, unassigned))
        })
        .collect()
}

/// Put `d`'s options in force on `ctx`.
pub(super) fn enter(ctx: &mut SqlContext, d: &Desc) -> Saved {
    let o = &d.opts;
    ctx.ext_ind = if o.extind {
        marks(&o.marks)
    } else {
        Vec::new()
    };
    let mut saved = Saved {
        schema: None,
        path: None,
        rounding: None,
    };
    if o.is_default() {
        return saved;
    }
    let dynamic = is_dynamic(d);
    if let Some(s) = &o.dftrdbcol
        && (!dynamic || o.dyndftcol)
        && let Ok(n) = Name::parse(s)
    {
        saved.schema = Some((ctx.current_schema.replace(n), Some(n)));
    }
    if !dynamic {
        if let Some(p) = &o.path {
            let p = p.clone();
            saved.path = Some((ctx.registers.path.replace(p.clone()), Some(p)));
        }
        if let Some(r) = o.decfltrnd {
            saved.rounding = Some((std::mem::replace(&mut ctx.decfloat_rounding, r), r));
        }
    }
    saved
}

/// Put back what [`enter`] replaced, unless the statement set it.
pub(super) fn leave(ctx: &mut SqlContext, saved: Saved) {
    ctx.ext_ind.clear();
    if let Some((before, put)) = saved.schema
        && ctx.current_schema == put
    {
        ctx.current_schema = before;
    }
    if let Some((before, put)) = saved.path
        && ctx.registers.path == put
    {
        ctx.registers.path = before;
    }
    if let Some((before, put)) = saved.rounding
        && ctx.decfloat_rounding == put
    {
        ctx.decfloat_rounding = before;
    }
}

/// Dates and times bound for character host variables (the outputs
/// `opts.chars` names) as text in the formats in force.
///
/// # Errors
/// A date a two-digit year cannot hold (before 1940, after 2039):
/// `SQL0181`, as IBM's.
pub(super) fn char_outputs(
    rows: &mut [Vec<crate::value::Value>],
    opts: &Settings,
) -> Result<(), Box<crate::Sqlca>> {
    use crate::value::Value;
    use dds::DateFmt;
    if opts.chars.is_empty() {
        return Ok(());
    }
    let short = matches!(
        crate::options::current().date,
        Some((DateFmt::Mdy | DateFmt::Dmy | DateFmt::Ymd | DateFmt::Jul, _))
    );
    let at: Vec<usize> = opts
        .chars
        .split(',')
        .filter_map(|n| n.parse().ok())
        .collect();
    for row in rows.iter_mut() {
        for k in &at {
            let Some(v) = row.get_mut(*k) else { continue };
            let text = match v {
                Value::Date(d) if short && !(1940..=2039).contains(&d.year) => {
                    return Err(Box::new(crate::Sqlca {
                        sqlcode: -181,
                        sqlstate: "22007".into(),
                        ..crate::Sqlca::default()
                    }));
                }
                Value::Date(d) => crate::exec::cast::text::date_text(*d),
                Value::Time(t) => crate::exec::cast::text::time_text(*t),
                _ => continue,
            };
            *v = Value::Str(text);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_read() {
        assert_eq!(marks("D0,U3"), vec![(0, false), (3, true)]);
        assert!(marks("").is_empty());
    }
}
