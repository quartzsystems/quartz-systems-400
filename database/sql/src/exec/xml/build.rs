// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The publishing functions over their operands, as pub400 writes them
//! (`tools/conformance/sql/oracle/probes/query/xml1.out`): an SQL value
//! becomes text (numbers as `CHAR` gives them, except that a decimal
//! named as an attribute or forest item drops a leading zero; doubles
//! `2E10`; dates, times and timestamps in XML's forms; binary as base64
//! or hexadecimal), escaped; an XML value is kept as it is. The parser
//! (`parse/xml.rs`) writes each call's operands in threes.

use std::fmt::Write as _;

use store::txn::Txn;

use crate::ast::{DataType, Expr, Function, Literal, TypeSpec};
use crate::error::{Result, SqlError};
use crate::exec::eval::{Env, Evaluator};
use crate::exec::restype::SqlType;
use crate::value::Value;
use crate::words::Opts;

/// The scalar publishing functions.
pub const SCALARS: &[&str] = &[
    "XMLELEMENT",
    "XMLFOREST",
    "XMLCONCAT",
    "XMLTEXT",
    "XMLCOMMENT",
    "XMLPI",
    "XMLDOCUMENT",
    "XMLROW",
];

/// The aggregates.
pub const AGGREGATES: &[&str] = &["XMLAGG", "XMLGROUP"];

/// One operand: its tag (`E`, `N`, `A-`, `CX`, ...) and name.
#[derive(Clone, Debug)]
pub(crate) struct Item {
    pub tag: String,
    pub name: Option<String>,
}

impl Item {
    /// The value's form (`X`, `H`, `-`).
    pub fn form(&self) -> char {
        self.tag.chars().nth(1).unwrap_or('-')
    }

    /// The kind (`E`, `N`, `A`, `C`, `F`, `R`, `T`).
    pub fn kind(&self) -> char {
        self.tag.chars().next().unwrap_or('?')
    }
}

/// The operands a call's arguments describe, from the third on, in
/// threes; the rest (an aggregate's sort keys) are not items.
pub(crate) fn items(args: &[Expr]) -> Vec<Item> {
    let mut out = Vec::new();
    let mut at = 2;
    while let Some(Expr::Literal(Literal::Str(tag))) = args.get(at) {
        let name = match args.get(at + 1) {
            Some(Expr::Literal(Literal::Str(n))) => Some(n.clone()),
            _ => None,
        };
        out.push(Item {
            tag: tag.clone(),
            name,
        });
        at += 3;
    }
    out
}

/// The clauses of a call.
pub(crate) fn opts(args: &[Expr]) -> Opts {
    match args.first() {
        Some(Expr::Literal(Literal::Str(s))) => Opts::parse(s),
        _ => Opts::default(),
    }
}

/// Text escaped for content.
pub(crate) fn escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
}

/// Text escaped for an attribute's value.
pub(crate) fn escape_attr(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

/// A value's piece: XML as it is, or text to escape.
pub(crate) enum Piece {
    Xml(String),
    Text(String),
}

impl Piece {
    /// As content.
    pub fn content(&self) -> String {
        match self {
            Self::Xml(x) => x.clone(),
            Self::Text(t) => {
                let mut s = String::new();
                escape(t, &mut s);
                s
            }
        }
    }

    /// As an attribute's value.
    pub fn attr(&self) -> String {
        let mut s = String::new();
        match self {
            Self::Xml(t) | Self::Text(t) => escape_attr(t, &mut s),
        }
        s
    }
}

/// `SQL0171` for a value XML cannot take.
fn not_mappable(v: &Value) -> SqlError {
    SqlError::Coded {
        code: -171,
        state: "42815",
        what: format!("a {} value cannot be written as XML", v.type_name()),
    }
}

/// A value as a piece; `None` for null. `named`: an attribute's or a
/// forest item's (a decimal drops its leading zero). `hex`: binary as
/// hexadecimal (`XMLBINARY USING HEX`).
pub(crate) fn piece(v: &Value, form: char, named: bool, hex: bool) -> Result<Option<Piece>> {
    let text = match v {
        Value::Null => return Ok(None),
        Value::Str(s) if form == 'X' => return Ok(Some(Piece::Xml(s.clone()))),
        Value::Str(s) => s.clone(),
        Value::Bin(b) if form == 'H' => ccsid::from_ebcdic(b),
        Value::Bin(b) if hex => {
            let mut s = String::new();
            for x in b {
                let _ = write!(s, "{x:02X}");
            }
            s
        }
        Value::Bin(b) => crate::exec::func::services::base64_encode(b),
        Value::Num(d) => {
            let s = d.to_string();
            if named {
                if let Some(r) = s.strip_prefix("0.") {
                    format!(".{r}")
                } else if let Some(r) = s.strip_prefix("-0.") {
                    format!("-.{r}")
                } else {
                    s
                }
            } else {
                s
            }
        }
        Value::Double(x) => crate::exec::cast::float_char(*x),
        Value::Real(x) => crate::exec::cast::float_char(f64::from(*x)),
        Value::DecFloat(d) => d.to_sci_string(),
        Value::Bool(b) => if *b { "true" } else { "false" }.into(),
        Value::Date(_) => v.to_string(),
        Value::Time(_) => v.to_string().replace('.', ":"),
        Value::Timestamp(t) => iso_timestamp(&t.render_field()),
        Value::Array(_) => return Err(not_mappable(v)),
    };
    Ok(Some(Piece::Text(text)))
}

/// `yyyy-mm-dd-hh.mm.ss.f` as `yyyy-mm-ddThh:mm:ss.f`.
fn iso_timestamp(field: &str) -> String {
    field
        .char_indices()
        .map(|(i, c)| match (i, c) {
            (10, '-') => 'T',
            (13 | 16, '.') => ':',
            (_, c) => c,
        })
        .collect()
}

/// The namespace declarations of a call, as attributes.
fn declarations(items: &[Item], values: &[Value]) -> String {
    let mut s = String::new();
    for (it, v) in items.iter().zip(values) {
        if it.kind() != 'N' {
            continue;
        }
        let uri = v.as_text();
        match it.name.as_deref() {
            Some("") | None => s.push_str(" xmlns=\""),
            Some(p) => {
                let _ = write!(s, " xmlns:{p}=\"");
            }
        }
        escape_attr(&uri, &mut s);
        s.push('"');
    }
    s
}

fn name_of<'a>(items: &'a [Item], kind: char, default: &'a str) -> &'a str {
    items
        .iter()
        .find(|i| i.kind() == kind)
        .and_then(|i| i.name.as_deref())
        .unwrap_or(default)
}

/// `XMLELEMENT`.
fn element(items: &[Item], values: &[Value], o: &Opts) -> Result<Value> {
    let hex = o.get("bin") == Some("hex");
    let name = name_of(items, 'E', "");
    let mut open = format!("<{name}{}", declarations(items, values));
    let mut attrs = false;
    let mut contents = 0;
    let mut body = String::new();
    let mut any = false;
    for (it, v) in items.iter().zip(values) {
        match it.kind() {
            'A' => {
                attrs = true;
                if let Some(p) = piece(v, it.form(), true, hex)? {
                    let _ = write!(
                        open,
                        " {}=\"{}\"",
                        it.name.as_deref().unwrap_or(""),
                        p.attr()
                    );
                }
            }
            'C' => {
                contents += 1;
                if let Some(p) = piece(v, it.form(), false, hex)? {
                    any = true;
                    body.push_str(&p.content());
                }
            }
            _ => {}
        }
    }
    if !any && contents > 0 && o.get("null") == Some("null") {
        return Ok(Value::Null);
    }
    // No content, or only nulls without attributes: an empty element.
    if !any && (contents == 0 || !attrs) {
        return Ok(Value::Str(format!("{open}/>")));
    }
    Ok(Value::Str(format!("{open}>{body}</{name}>")))
}

/// One named item as an element (`None` when it is left out).
fn named(
    name: &str,
    decl: &str,
    v: &Value,
    form: char,
    empty_on_null: bool,
    hex: bool,
) -> Result<Option<String>> {
    Ok(match piece(v, form, true, hex)? {
        Some(p) => Some(format!("<{name}{decl}>{}</{name}>", p.content())),
        None if empty_on_null => Some(format!("<{name}{decl}/>")),
        None => None,
    })
}

/// `XMLFOREST`: null for every item null and left out.
fn forest(items: &[Item], values: &[Value], o: &Opts) -> Result<Value> {
    let hex = o.get("bin") == Some("hex");
    let empty = o.get("null") == Some("empty");
    let decl = declarations(items, values);
    let mut out = String::new();
    let mut any = false;
    for (it, v) in items.iter().zip(values) {
        if it.kind() != 'F' {
            continue;
        }
        let n = it.name.as_deref().unwrap_or("");
        if let Some(e) = named(n, &decl, v, it.form(), empty, hex)? {
            any = true;
            out.push_str(&e);
        }
    }
    Ok(if any { Value::Str(out) } else { Value::Null })
}

/// One row of `XMLROW` or `XMLGROUP`: `<row>` and an element (or an
/// attribute) a value, nulls left out.
pub(crate) fn row(items: &[Item], values: &[Value], o: &Opts) -> Result<String> {
    let hex = o.get("bin") == Some("hex");
    let rname = name_of(items, 'R', "row");
    let attrs = o.get("attr") == Some("1");
    let mut open = format!("<{rname}");
    let mut body = String::new();
    for (it, v) in items.iter().zip(values) {
        if it.kind() != 'F' {
            continue;
        }
        let n = it.name.as_deref().unwrap_or("");
        let Some(p) = piece(v, it.form(), true, hex)? else {
            continue;
        };
        if attrs {
            let _ = write!(open, " {n}=\"{}\"", p.attr());
        } else {
            let _ = write!(body, "<{n}>{}</{n}>", p.content());
        }
    }
    Ok(if body.is_empty() {
        format!("{open}/>")
    } else {
        format!("{open}>{body}</{rname}>")
    })
}

/// The root element's name of `XMLGROUP`.
pub(crate) fn root(items: &[Item]) -> &str {
    name_of(items, 'T', "rowset")
}

/// A scalar call over its evaluated operands (one a item).
pub(crate) fn scalar(name: &str, items: &[Item], values: &[Value], o: &Opts) -> Result<Value> {
    let first = || values.first().cloned().unwrap_or(Value::Null);
    match name {
        "XMLELEMENT" => element(items, values, o),
        "XMLFOREST" => forest(items, values, o),
        // Every value null: null, as pub400.
        "XMLROW" if values.iter().all(Value::is_null) => Ok(Value::Null),
        "XMLROW" => row(items, values, o).map(Value::Str),
        "XMLCONCAT" => {
            let parts: Vec<String> = values
                .iter()
                .filter(|v| !v.is_null())
                .map(Value::as_text)
                .collect();
            Ok(if parts.is_empty() {
                Value::Null
            } else {
                Value::Str(parts.concat())
            })
        }
        "XMLDOCUMENT" => Ok(first()),
        "XMLTEXT" => Ok(match piece(&first(), '-', false, false)? {
            Some(p) => Value::Str(p.content()),
            None => Value::Null,
        }),
        "XMLCOMMENT" => {
            let v = first();
            if v.is_null() {
                return Ok(Value::Null);
            }
            let t = v.as_text();
            if t.contains("--") || t.ends_with('-') {
                return Err(SqlError::Coded {
                    code: -20331,
                    state: "2200S",
                    what: "an XML comment cannot hold -- or end with -".into(),
                });
            }
            Ok(Value::Str(format!("<!--{t}-->")))
        }
        "XMLPI" => {
            let n = name_of(items, 'E', "");
            let v = values.get(1).cloned();
            match v {
                Some(Value::Null) => Ok(Value::Null),
                // The data after one blank, as written (`<?p ?>` for none).
                Some(v) => {
                    let t = v.as_text();
                    if t.contains("?>") {
                        return Err(SqlError::Coded {
                            code: -20332,
                            state: "2200T",
                            what: "an XML processing instruction cannot hold ?>".into(),
                        });
                    }
                    Ok(Value::Str(format!("<?{n} {t}?>")))
                }
                None => Ok(Value::Str(format!("<?{n} ?>"))),
            }
        }
        _ => Err(SqlError::Unsupported {
            what: format!("the {name} function"),
        }),
    }
}

/// Evaluate `f` when it is a publishing call the parser wrote.
pub fn call(
    ev: &mut Evaluator<'_>,
    txn: &mut Txn<'_>,
    f: &Function,
    env: &Env,
) -> Option<Result<Value>> {
    if !SCALARS.contains(&f.name.as_str())
        || !matches!(f.args.first(), Some(Expr::Literal(Literal::Str(_))))
    {
        return None;
    }
    let items = items(&f.args);
    let mut values = Vec::with_capacity(items.len());
    for i in 0..items.len() {
        match ev.eval(txn, &f.args[2 + 3 * i + 2], env) {
            Ok(v) => values.push(v),
            Err(e) => return Some(Err(e)),
        }
    }
    Some(scalar(&f.name, &items, &values, &opts(&f.args)))
}

/// An XML value's description: its text, as `XMLPARSE`'s.
pub(crate) fn xml_type(nullable: bool) -> SqlType {
    SqlType {
        spec: TypeSpec {
            data_type: DataType::Clob(2_147_483_646),
            ccsid: None,
            bit_data: false,
            udt: None,
        },
        nullable,
    }
}

/// The result types of the publishing functions: null when an operand
/// can be (pub400 describes them so), always for the aggregates.
#[must_use]
pub fn types(name: &str, args: &[Option<SqlType>], exprs: &[Expr]) -> Option<SqlType> {
    if !matches!(exprs.first(), Some(Expr::Literal(Literal::Str(_)))) {
        return None;
    }
    if AGGREGATES.contains(&name) {
        return Some(xml_type(true));
    }
    if !SCALARS.contains(&name) {
        return None;
    }
    let nullable = items(exprs).iter().enumerate().any(|(i, it)| {
        matches!(it.kind(), 'A' | 'C' | 'F')
            && args
                .get(2 + 3 * i + 2)
                .and_then(Option::as_ref)
                .is_none_or(|t| t.nullable)
    });
    Some(xml_type(nullable))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_as_pub400_writes_them() {
        let t = |v: Value, named: bool| match piece(&v, '-', named, false).unwrap() {
            Some(p) => p.content(),
            None => "NULL".into(),
        };
        assert_eq!(t(Value::Num("0.00".parse().unwrap()), false), "0.00");
        assert_eq!(t(Value::Num("0.00".parse().unwrap()), true), ".00");
        assert_eq!(t(Value::Num("-3.00".parse().unwrap()), true), "-3.00");
        assert_eq!(t(Value::Double(2.0e10), false), "2E10");
        assert_eq!(t(Value::Double(-0.25), false), "-2.5E-1");
        assert_eq!(t(Value::Bool(true), false), "true");
        assert_eq!(t(Value::Str("a<b&c".into()), false), "a&lt;b&amp;c");
        assert_eq!(t(Value::Bin(vec![0xC1, 0xC2]), false), "wcI=");
        assert_eq!(t(Value::Null, false), "NULL");
        assert_eq!(
            iso_timestamp("2026-01-02-03.04.05.123456"),
            "2026-01-02T03:04:05.123456"
        );
    }
}
