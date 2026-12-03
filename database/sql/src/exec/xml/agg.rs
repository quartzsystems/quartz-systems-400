// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `XMLAGG(x [ORDER BY ...])` and `XMLGROUP(e [AS n], ... [ORDER BY
//! ...] [OPTION ...])`: a family of `exec::agg`. `XMLAGG` joins its
//! values, nulls left out, null over no values; `XMLGROUP` makes a row
//! element of each row (left out when every value is null) under a root
//! element, null over no rows.

use std::cmp::Ordering;

use super::build::{AGGREGATES, items, opts, root, row};
use crate::error::{Result, SqlError};
use crate::exec::agg::{Call, Input};
use crate::value::Value;

/// Whether `name` is one of the XML aggregates.
pub(crate) fn is(name: &str, _args: usize) -> bool {
    AGGREGATES.contains(&name)
}

/// The aggregate over the rows.
pub(crate) fn fold(call: &Call<'_>, rows: &[Input], _nulls: &mut bool) -> Option<Result<Value>> {
    if !is(call.name, 0) {
        return None;
    }
    Some(over(call, rows))
}

fn over(call: &Call<'_>, rows: &[Input]) -> Result<Value> {
    let o = opts(call.exprs);
    let its = items(call.exprs);
    let width = 2 + 3 * its.len();
    let desc: Vec<bool> = o.or("ord", "").bytes().map(|b| b == b'D').collect();
    let mut rows: Vec<&Input> = rows.iter().collect();
    let mut err: Option<SqlError> = None;
    rows.sort_by(|a, b| {
        let ka = a.args.get(width..).unwrap_or(&[]);
        let kb = b.args.get(width..).unwrap_or(&[]);
        for (i, (x, y)) in ka.iter().zip(kb).enumerate() {
            // Nulls sort high.
            let c = match (x.is_null(), y.is_null()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                _ => x
                    .compare(y)
                    .unwrap_or_else(|e| {
                        err.get_or_insert(e);
                        None
                    })
                    .unwrap_or(Ordering::Equal),
            };
            let c = if desc.get(i).copied().unwrap_or(false) {
                c.reverse()
            } else {
                c
            };
            if c != Ordering::Equal {
                return c;
            }
        }
        Ordering::Equal
    });
    if let Some(e) = err {
        return Err(e);
    }
    let values = |r: &Input| -> Vec<Value> {
        (0..its.len())
            .map(|i| r.args.get(2 + 3 * i + 2).cloned().unwrap_or(Value::Null))
            .collect()
    };
    let mut out = String::new();
    let mut any = false;
    for r in rows {
        let v = values(r);
        if call.name == "XMLAGG" {
            if let Some(x) = v.first().filter(|x| !x.is_null()) {
                any = true;
                out.push_str(&x.as_text());
            }
            continue;
        }
        let named = its
            .iter()
            .zip(&v)
            .any(|(it, x)| it.kind() == 'F' && !x.is_null());
        any = true;
        if named {
            out.push_str(&row(&its, &v, &o)?);
        }
    }
    if !any {
        return Ok(Value::Null);
    }
    if call.name == "XMLGROUP" {
        let r = root(&its);
        out = format!("<{r}>{out}</{r}>");
    }
    Ok(Value::Str(out))
}
