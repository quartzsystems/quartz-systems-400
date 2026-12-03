// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `XMLTABLE`: a row for each item of the row path over the values
//! passed, a column for each `COLUMNS` entry (`FOR ORDINALITY`, a value
//! by its path cast to the column's type, or the XML it finds). The
//! parser (`parse/xml.rs`) writes its parts as arguments in fives; it is
//! a table function of `exec::catalog`, evaluated after the tables it
//! names (`LATERAL`).

use std::collections::HashMap;

use store::txn::Txn;

use super::path::{self, Env, Focus, Item};
use super::tree::Forest;
use crate::ast::{Expr, ObjectName, TypeSpec};
use crate::error::Result;
use crate::exec::SqlContext;
use crate::exec::catalog::Table;
use crate::exec::eval::{ColInfo, Schema};
use crate::exec::restype::SqlType;
use crate::value::Value;

/// Whether `name` is `XMLTABLE`.
pub(crate) fn has(name: &ObjectName) -> bool {
    name.schema.is_none() && name.name.value == "XMLTABLE"
}

enum Col {
    Ord,
    Value {
        path: path::Ex,
        spec: TypeSpec,
        default: Value,
    },
    Xml {
        path: path::Ex,
        default: Value,
    },
}

/// A value passed in: an XML value read into the forest, or an atomic
/// one.
fn passed(forest: &mut Forest, v: &Value, form: &str) -> Result<Vec<Item>> {
    Ok(match v {
        Value::Null => Vec::new(),
        Value::Str(s) if form == "X" => vec![Item::Node(forest.read(s)?)],
        Value::Num(d) => vec![Item::Num(d.to_string().parse().unwrap_or(f64::NAN))],
        Value::Double(x) => vec![Item::Num(*x)],
        Value::Bool(b) => vec![Item::Bool(*b)],
        v => vec![Item::Str(v.as_text())],
    })
}

/// A string from the path as the column's type: `SQ16061` when it does
/// not convert. An XML timestamp's `T` and colons are taken.
fn convert(text: &str, spec: &TypeSpec, ctx: &SqlContext) -> Result<Value> {
    use crate::ast::DataType as D;
    let t = match spec.data_type {
        D::Char(_)
        | D::Varchar(_)
        | D::Clob(_)
        | D::Graphic(_)
        | D::Vargraphic(_)
        | D::Dbclob(_) => text.to_string(),
        D::Timestamp(_) | D::Time => {
            let t = text.trim().replacen('T', "-", 1);
            t.replace(':', ".")
        }
        _ => text.trim().to_string(),
    };
    let from = Value::Str(t);
    let r = crate::exec::cast::cast(&from, spec, ctx.decfloat_rounding)
        .map_err(|_| path::cast_failed(&format!("'{text}'")))?;
    if crate::exec::eval::cuts_text(&from, &r) {
        crate::exec::warn::note(crate::exec::warn::CUT_TO_COLUMN);
    }
    Ok(r)
}

/// The columns and rows of an `XMLTABLE` the parser wrote.
#[allow(clippy::too_many_lines)]
pub(crate) fn call(
    _txn: &mut Txn<'_>,
    ctx: &SqlContext,
    name: &ObjectName,
    args: &[Value],
    exprs: &[Expr],
    alias: &str,
) -> Result<Option<Table>> {
    if !has(name) {
        return Ok(None);
    }
    let mut forest = Forest::default();
    let mut ns: Vec<(String, String)> = Vec::new();
    let mut vars: HashMap<String, Vec<Item>> = HashMap::new();
    let mut context: Option<Item> = None;
    let mut first: Option<Item> = None;
    let mut row_path = None;
    let mut cols = Vec::new();
    let mut info = Vec::new();
    for (i, five) in args.chunks(5).enumerate() {
        let [kind, cname, value, _, extra] = five else {
            return Ok(None);
        };
        let cname = if cname.is_null() {
            None
        } else {
            Some(cname.as_text())
        };
        match kind.as_text().as_str() {
            "ns" => ns.push((extra.as_text(), value.as_text())),
            "row" => row_path = Some(path::parse(&value.as_text())?),
            "pass" => {
                let items = passed(&mut forest, value, &extra.as_text())?;
                if first.is_none() {
                    first = items.first().cloned();
                }
                match cname {
                    Some(n) => {
                        vars.insert(n, items);
                    }
                    None => context = items.into_iter().next(),
                }
            }
            k @ ("ord" | "col" | "xml") => {
                let cname = cname.unwrap_or_default();
                let (col, t) = match k {
                    "ord" => (Col::Ord, SqlType::bigint(true)),
                    "xml" => (
                        Col::Xml {
                            path: path::parse(&value.as_text())?,
                            default: extra.clone(),
                        },
                        super::build::xml_type(true),
                    ),
                    _ => {
                        let Some(Expr::Cast(_, spec)) = exprs.get(5 * i + 3) else {
                            return Ok(None);
                        };
                        (
                            Col::Value {
                                path: path::parse(&value.as_text())?,
                                spec: spec.clone(),
                                default: extra.clone(),
                            },
                            SqlType {
                                spec: spec.clone(),
                                nullable: true,
                            },
                        )
                    }
                };
                cols.push(col);
                info.push(ColInfo {
                    name: cname,
                    table: Some(alias.into()),
                    nullable: true,
                    field: Some(t.to_field()),
                    hidden: false,
                });
            }
            _ => return Ok(None),
        }
    }
    let Some(row_path) = row_path else {
        return Ok(None);
    };
    // A null passed is no rows.
    if args
        .chunks(5)
        .any(|f| f[0].as_text() == "pass" && f[2].is_null())
    {
        return Ok(Some((Schema { cols: info }, Vec::new())));
    }
    let env = Env {
        forest: &forest,
        vars: &vars,
        ns: &ns,
    };
    let focus = Focus {
        item: context.or(first),
        pos: 1,
        size: 1,
    };
    let items = env.eval(&row_path, &focus)?;
    let size = items.len();
    let mut rows = Vec::with_capacity(size);
    for (n, it) in items.into_iter().enumerate() {
        let f = Focus {
            item: Some(it),
            pos: n + 1,
            size,
        };
        let mut row = Vec::with_capacity(cols.len());
        for c in &cols {
            row.push(match c {
                Col::Ord => Value::int(i64::try_from(n + 1).unwrap_or(i64::MAX)),
                Col::Value {
                    path,
                    spec,
                    default,
                } => {
                    let found = env.eval(path, &f)?;
                    match found.as_slice() {
                        [] => default.clone(),
                        [one] => convert(&env.string(one), spec, ctx)?,
                        _ => return Err(path::many()),
                    }
                }
                Col::Xml { path, default } => {
                    let found = env.eval(path, &f)?;
                    if found.is_empty() {
                        default.clone()
                    } else {
                        let mut out = String::new();
                        for i in &found {
                            match i {
                                Item::Node(x) => forest.write(*x, &mut out),
                                other => super::build::escape(&env.string(other), &mut out),
                            }
                        }
                        Value::Str(out)
                    }
                }
            });
        }
        rows.push(row);
    }
    Ok(Some((Schema { cols: info }, rows)))
}
