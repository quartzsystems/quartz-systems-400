// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `QSYS2.SYSPERIODS` and `SYSHISTORYTABLES` (system-period temporal
//! tables), `SYSCONTROLS` and `SYSCONTROLSDEP` (row permissions and
//! column masks). Columns, types and order are pub400's (V7R5M0,
//! `tools/conformance/sql/oracle/probes/temporal/`; the primary has
//! none of them). `RULETEXT` is a `VARGRAPHIC(2000)` here.
//!
//! BLOCKED(rel): computed views have no LOB columns.

use db::file::FileDesc;
use dds::DataType;
use qsname::Name;
use store::txn::Txn;

use super::super::SqlContext;
use super::super::eval::{ColInfo, Row, Schema};
use super::Table;
use super::sys::{col, files, n, nv, s, stamp, vc};
use crate::ast::ObjectName;
use crate::error::Result;
use crate::value::Value;

const VIEWS: &[&str] = &[
    "SYSPERIODS",
    "SYSHISTORYTABLES",
    "SYSCONTROLS",
    "SYSCONTROLSDEP",
];

/// Whether `name` is one of these views.
pub fn has(name: &ObjectName) -> bool {
    name.schema.as_ref().is_none_or(|s| s.value == "QSYS2")
        && VIEWS.contains(&name.name.value.as_str())
}

fn c10(alias: &str, name: &str, nullable: bool) -> ColInfo {
    col(alias, name, DataType::Char, 10, 0, nullable)
}

fn c1(alias: &str, name: &str, nullable: bool) -> ColInfo {
    col(alias, name, DataType::Char, 1, 0, nullable)
}

fn ten(w: impl std::fmt::Display) -> Value {
    s(format!("{w:<10}"))
}

/// A field's SQL name.
fn sql_col(d: &FileDesc, f: Name) -> String {
    d.formats
        .first()
        .and_then(|fmt| fmt.format.field(&f))
        .and_then(|(_, x)| x.alias.clone())
        .unwrap_or_else(|| f.to_string())
}

/// The view's columns and rows.
pub fn virtual_table(
    txn: &mut Txn<'_>,
    ctx: &SqlContext,
    name: &ObjectName,
    alias: &str,
) -> Result<Option<Table>> {
    if !has(name) {
        return Ok(None);
    }
    let a = alias;
    let (cols, rows) = match name.name.value.as_str() {
        "SYSPERIODS" => (
            vec![
                vc(a, "PERIOD_NAME", 128, false),
                vc(a, "TABLE_SCHEMA", 128, false),
                vc(a, "TABLE_NAME", 128, false),
                vc(a, "BEGIN_COLUMN_NAME", 128, false),
                vc(a, "END_COLUMN_NAME", 128, false),
                c1(a, "PERIOD_TYPE", false),
                vc(a, "HISTORY_TABLE_SCHEMA", 128, true),
                vc(a, "HISTORY_TABLE_NAME", 128, true),
                vc(a, "ON_DELETE_ADD_EXTRA_ROW", 3, true),
                c1(a, "VERSIONING_STATUS", true),
                c10(a, "SYSTEM_TABLE_SCHEMA", false),
                c10(a, "SYSTEM_TABLE_NAME", false),
                c10(a, "SYSTEM_HISTORY_TABLE_SCHEMA", true),
                c10(a, "SYSTEM_HISTORY_TABLE_NAME", true),
                c10(a, "SYSTEM_BEGIN_COLUMN_NAME", false),
                c10(a, "SYSTEM_END_COLUMN_NAME", false),
            ],
            periods(txn, ctx, false)?,
        ),
        "SYSHISTORYTABLES" => (
            vec![
                vc(a, "HISTORY_TABLE_SCHEMA", 128, false),
                vc(a, "HISTORY_TABLE_NAME", 128, false),
                c1(a, "VERSIONING_STATUS", false),
                vc(a, "PERIOD_NAME", 128, false),
                vc(a, "TABLE_SCHEMA", 128, true),
                vc(a, "TABLE_NAME", 128, true),
                c10(a, "SYSTEM_HISTORY_SCHEMA", false),
                c10(a, "SYSTEM_HISTORY_TABLE_NAME", false),
                c10(a, "SYSTEM_TABLE_SCHEMA", true),
                c10(a, "SYSTEM_TABLE_NAME", true),
            ],
            periods(txn, ctx, true)?,
        ),
        "SYSCONTROLS" => (
            vec![
                vc(a, "RCAC_SCHEMA", 128, false),
                vc(a, "RCAC_NAME", 128, false),
                vc(a, "RCAC_OWNER", 128, false),
                vc(a, "TABLE_SCHEMA", 128, false),
                vc(a, "TABLE_NAME", 128, false),
                vc(a, "TBCORRELATION", 128, false),
                vc(a, "COLUMN_NAME", 128, false),
                c10(a, "SYSTEM_COLUMN_NAME", false),
                c10(a, "SYSTEM_TABLE_NAME", false),
                c10(a, "SYSTEM_TABLE_SCHEMA", false),
                c1(a, "CONTROL_TYPE", false),
                c1(a, "ENFORCED", false),
                c1(a, "IMPLICIT", false),
                c1(a, "ENABLE", false),
                col(a, "CREATE_TIME", DataType::Timestamp, 26, 0, false),
                col(a, "LAST_ALTERED", DataType::Timestamp, 26, 0, true),
                col(a, "IASP_NUMBER", DataType::Binary, 4, 0, false),
                nv(a, "LABEL", 50, true),
                nv(a, "LONG_COMMENT", 2000, true),
                nv(a, "RULETEXT", 2000, false),
            ],
            controls(txn, ctx, false)?,
        ),
        _ => (
            vec![
                vc(a, "RCAC_SCHEMA", 128, false),
                vc(a, "RCAC_NAME", 128, false),
                c1(a, "CONTROL_TYPE", false),
                vc(a, "OBJECT_SCHEMA", 128, false),
                vc(a, "OBJECT_NAME", 128, false),
                vc(a, "OBJECT_TYPE", 24, false),
                vc(a, "COLUMN_NAME", 128, false),
                c10(a, "SYSTEM_TABLE_NAME", false),
            ],
            controls(txn, ctx, true)?,
        ),
    };
    Ok(Some((Schema { cols }, rows)))
}

/// `SYSPERIODS` (`history` false: a row per period) or
/// `SYSHISTORYTABLES` (a row per versioned table).
fn periods(txn: &mut Txn<'_>, ctx: &SqlContext, history: bool) -> Result<Vec<Row>> {
    let mut rows = Vec::new();
    for (lib, d) in files(txn, ctx)? {
        if d.header.sql.is_none() {
            continue;
        }
        let Ok(Some(t)) = crate::exec::temporal::def_of(txn, d.id) else {
            continue;
        };
        let schema = crate::exec::names::schema_name(txn, d.header.library);
        let name = crate::exec::names::sql_name(txn, d.id);
        let hist = t.history.map(|(hl, hf)| {
            // A history table is in its table's library.
            let hs = schema.clone();
            let hn = db::temporal::sibling(txn, &d, hf)
                .ok()
                .flatten()
                .map_or_else(
                    || hf.to_string(),
                    |id| crate::exec::names::sql_name(txn, id),
                );
            (hl, hf, hs, hn)
        });
        if history {
            let Some((hl, hf, hs, hn)) = hist else {
                continue;
            };
            rows.push(vec![
                s(hs),
                s(hn),
                s("E"),
                s("SYSTEM_TIME"),
                s(schema),
                s(name),
                ten(hl),
                ten(hf),
                ten(lib),
                ten(d.name()),
            ]);
            continue;
        }
        let (Some(b), Some(e)) = (t.row_begin.filter(|_| t.period), t.row_end) else {
            continue;
        };
        let opt = |v: Option<String>| v.map_or(Value::Null, s);
        rows.push(vec![
            s("SYSTEM_TIME"),
            s(schema),
            s(name),
            s(sql_col(&d, b)),
            s(sql_col(&d, e)),
            s("S"),
            opt(hist.as_ref().map(|h| h.2.clone())),
            opt(hist.as_ref().map(|h| h.3.clone())),
            opt(hist
                .as_ref()
                .map(|_| if t.extra_row { "YES" } else { "NO" }.to_string())),
            opt(hist.as_ref().map(|_| "E".to_string())),
            ten(lib),
            ten(d.name()),
            hist.as_ref().map_or(Value::Null, |h| ten(h.0)),
            hist.as_ref().map_or(Value::Null, |h| ten(h.1)),
            ten(b),
            ten(e),
        ]);
    }
    Ok(rows)
}

/// `SYSCONTROLS` (`deps` false) or `SYSCONTROLSDEP`: a row per column of
/// the table a rule names.
fn controls(txn: &mut Txn<'_>, ctx: &SqlContext, deps: bool) -> Result<Vec<Row>> {
    let mut rows = Vec::new();
    for (lib, id, c) in crate::exec::rcac::catalog(txn, ctx)? {
        let Ok(d) = db::file::describe(txn, id) else {
            continue;
        };
        // A permission or mask is in its table's library.
        let tschema = crate::exec::names::schema_name(txn, lib);
        let rschema = tschema.clone();
        let tname = crate::exec::names::sql_name(txn, id);
        let kind = match c.kind {
            db::sqlinf::control::ControlKind::Permission => "R",
            db::sqlinf::control::ControlKind::Mask => "M",
        };
        if deps {
            let words: Vec<String> = c
                .rule
                .split(|ch: char| !(ch.is_ascii_alphanumeric() || "_#@$".contains(ch)))
                .map(str::to_ascii_uppercase)
                .collect();
            for f in d
                .formats
                .first()
                .map(|f| f.format.fields.clone())
                .unwrap_or_default()
            {
                let sql = f.alias.clone().unwrap_or_else(|| f.name.to_string());
                if words.contains(&sql) {
                    rows.push(vec![
                        s(rschema.clone()),
                        s(c.name.clone()),
                        s(kind),
                        s(tschema.clone()),
                        s(tname.clone()),
                        s("TABLE"),
                        s(sql),
                        ten(d.name()),
                    ]);
                }
            }
            continue;
        }
        let yn = |b: bool| s(if b { "Y" } else { "N" });
        rows.push(vec![
            s(rschema),
            s(c.name.clone()),
            s(c.owner.to_string()),
            s(tschema),
            s(tname),
            s(c.correlation.clone()),
            s(c.column.map(|f| sql_col(&d, f)).unwrap_or_default()),
            ten(c.column.map(|f| f.to_string()).unwrap_or_default()),
            ten(d.name()),
            ten(lib_name(txn, lib)),
            s(kind),
            s("A"),
            yn(c.implicit),
            yn(c.enabled),
            stamp(c.created),
            if c.altered == 0 {
                Value::Null
            } else {
                stamp(c.altered)
            },
            n(0),
            Value::Null,
            Value::Null,
            s(c.rule.clone()),
        ]);
    }
    Ok(rows)
}

fn lib_name(txn: &mut Txn<'_>, lib: store::obj::ObjectId) -> String {
    store::obj::ops::read_header(txn, lib)
        .map_or_else(|_| String::new(), |(_, h)| h.name.to_string())
}
