// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `QSYS2.SYSROUTINES`, `SYSPROCS`, `SYSFUNCS`, `SYSPARMS` and
//! `SYSROUTINEDEP`: the routines of every library, from the `ROUTINE`,
//! `PARM` and `DEPENDENCY` entries of their programs' `*SQLINF`, and the
//! routines the engine runs itself (`services`) from their shapes. The
//! columns are the primary's (V7R1M0). IBM's internal `PARSE_TREE` and
//! `PARM_ARRAY` are empty here.

use std::collections::HashMap;
use std::sync::OnceLock;

use db::sqlinf::routine::flag;
use dds::{DataType, FieldDef};
use qsname::Name;
use store::obj::{ObjectId, ops, types};
use store::txn::Txn;

use super::super::SqlContext;
use super::super::eval::{ColInfo, Row, Schema};
use super::super::routine::find::{self, Found};
use super::super::routine::model;
use super::Table;
use super::services::shape::{Col, Shape};
use crate::ast::{DataType as Ty, ObjectName};
use crate::error::Result;
use crate::value::{Timestamp, Value};

const VIEWS: &[&str] = &[
    "SYSROUTINES",
    "SYSPROCS",
    "SYSFUNCS",
    "SYSPARMS",
    "SYSROUTINEDEP",
];

/// Whether `name` is one of these views.
pub fn has(name: &ObjectName) -> bool {
    name.schema.as_ref().is_none_or(|s| s.value == "QSYS2")
        && VIEWS.contains(&name.name.value.as_str())
}

/// The types the columns have.
#[derive(Clone, Copy)]
enum T {
    Varchar(u32),
    Char(u32),
    Small,
    Int,
    Big,
    Stamp,
    Bits,
    /// `DBCLOB(n)` in a CCSID.
    Dbclob(u32, u16),
}

fn col(alias: &str, name: &str, t: T, nullable: bool) -> ColInfo {
    let (ty, len) = match t {
        T::Varchar(n) | T::Char(n) => (DataType::Char, n),
        T::Small => (DataType::Binary, 4),
        T::Int => (DataType::Binary, 9),
        T::Big => (DataType::Binary, 18),
        T::Stamp => (DataType::Timestamp, 26),
        T::Bits => (DataType::Hex, 32_700),
        T::Dbclob(n, _) => (DataType::Dbclob, n),
    };
    let fname = Name::parse(&name[..name.len().min(10)])
        .unwrap_or_else(|_| Name::parse("COL").expect("valid"));
    let mut f = FieldDef::new(fname, ty, len, 0);
    f.int_range = ty == DataType::Binary;
    if matches!(t, T::Varchar(_) | T::Bits) {
        f.varlen = Some(dds::VarLen { allocated: None });
    }
    if let T::Dbclob(_, ccsid) = t {
        f.ccsid = Some(ccsid);
    }
    f.allow_null = nullable;
    if name.len() > 10 {
        f.alias = Some(name.to_string());
    }
    ColInfo {
        name: name.to_string(),
        table: Some(alias.to_string()),
        field: Some(f),
        nullable,
        hidden: false,
    }
}

fn s(v: impl Into<String>) -> Value {
    Value::Str(v.into())
}

fn yes(b: bool) -> Value {
    s(if b { "YES" } else { "NO" })
}

fn stamp(secs: u64) -> Value {
    Value::Timestamp(Timestamp::new(
        db::record::datetime::Date::from_unix(secs),
        db::record::datetime::Time::from_unix(secs),
        0,
    ))
}

/// Every routine of every library.
fn routines(txn: &mut Txn<'_>, ctx: &SqlContext) -> Result<Vec<Found>> {
    let mut libs: Vec<ObjectId> = ops::list(txn, ctx.qsys, Some(types::LIB))?
        .into_iter()
        .map(|(_, id)| id)
        .collect();
    libs.insert(0, ctx.qsys);
    let mut out = Vec::new();
    for lib in libs {
        out.extend(find::in_library(txn, lib)?);
    }
    Ok(out)
}

/// The rows and columns, or `None` when `name` is not one of these.
pub fn virtual_table(
    txn: &mut Txn<'_>,
    ctx: &SqlContext,
    name: &ObjectName,
    alias: &str,
) -> Result<Option<Table>> {
    if !has(name) {
        return Ok(None);
    }
    let builtins = super::services::builtin_routines();
    let mut all = routines(txn, ctx)?;
    // A built-in's specific name is the built-in's: a qualified CALL runs it.
    all.retain(|f| {
        !builtins
            .iter()
            .any(|b| b.schema == f.schema && b.specific == f.routine.def.specific)
    });
    Ok(Some(match name.name.value.as_str() {
        "SYSPARMS" => parms(&all, builtins, alias),
        "SYSROUTINEDEP" => deps(txn, &all, alias)?,
        view => {
            let created = ops::read_header(txn, ctx.qsys).map_or(0, |(_, h)| h.created);
            routine_rows(txn, &all, builtins, created, alias, view)
        }
    }))
}

/// The columns of `SYSROUTINES`, and which of them each other view has.
const ROUTINE_COLS: &[(&str, T, bool, u8)] = &[
    // name, type, nullable, views: 1 SYSROUTINES, 2 SYSPROCS, 4 SYSFUNCS
    ("SPECIFIC_SCHEMA", T::Varchar(128), false, 7),
    ("SPECIFIC_NAME", T::Varchar(128), false, 7),
    ("ROUTINE_SCHEMA", T::Varchar(128), false, 7),
    ("ROUTINE_NAME", T::Varchar(128), false, 7),
    ("ROUTINE_TYPE", T::Varchar(9), false, 1),
    ("ROUTINE_CREATED", T::Stamp, false, 7),
    ("ROUTINE_DEFINER", T::Varchar(128), false, 7),
    ("ROUTINE_BODY", T::Varchar(8), false, 7),
    ("EXTERNAL_NAME", T::Varchar(279), true, 7),
    ("EXTERNAL_LANGUAGE", T::Varchar(8), true, 7),
    ("PARAMETER_STYLE", T::Varchar(7), true, 7),
    ("IS_DETERMINISTIC", T::Varchar(3), false, 7),
    ("SQL_DATA_ACCESS", T::Varchar(8), true, 7),
    ("SQL_PATH", T::Varchar(3483), true, 7),
    ("PARM_SIGNATURE", T::Bits, false, 7),
    ("NUMBER_OF_RESULTS", T::Small, true, 5),
    ("MAX_DYNAMIC_RESULT_SETS", T::Small, false, 1),
    ("RESULT_SETS", T::Small, false, 2),
    ("IN_PARMS", T::Small, false, 7),
    ("OUT_PARMS", T::Small, false, 3),
    ("INOUT_PARMS", T::Small, false, 3),
    ("PARSE_TREE", T::Bits, false, 1),
    ("PARM_ARRAY", T::Bits, false, 1),
    ("LONG_COMMENT", T::Varchar(2000), true, 7),
    ("ROUTINE_DEFINITION", T::Dbclob(2_097_152, 13488), true, 7),
    ("FUNCTION_ORIGIN", T::Char(1), false, 5),
    ("FUNCTION_TYPE", T::Char(1), false, 5),
    ("EXTERNAL_ACTION", T::Char(1), true, 5),
    ("IS_NULL_CALL", T::Varchar(3), true, 5),
    ("SCRATCH_PAD", T::Int, true, 5),
    ("FINAL_CALL", T::Varchar(3), true, 5),
    ("PARALLELIZABLE", T::Varchar(3), true, 5),
    ("DBINFO", T::Varchar(3), true, 7),
    ("SOURCE_SPECIFIC_SCHEMA", T::Varchar(128), true, 5),
    ("SOURCE_SPECIFIC_NAME", T::Varchar(128), true, 5),
    ("IS_USER_DEFINED_CAST", T::Varchar(3), true, 5),
    ("CARDINALITY", T::Big, true, 5),
    ("FENCED", T::Varchar(3), true, 5),
    ("COMMIT_ON_RETURN", T::Varchar(3), true, 3),
    ("IASP_NUMBER", T::Small, false, 7),
    ("NEW_SAVEPOINT_LEVEL", T::Varchar(3), true, 3),
    ("LAST_ALTERED", T::Stamp, true, 1),
    ("DEBUG_MODE", T::Char(1), false, 1),
    ("DEBUG_DATA", T::Varchar(32_740), true, 1),
    ("ROUNDING_MODE", T::Char(1), true, 7),
    ("INLINE", T::Varchar(3), true, 4),
    ("ROUTINE_TEXT", T::Varchar(50), true, 7),
];

/// A routine's parameters (role 0) as stored.
fn parm_types(f: &Found) -> Vec<(u8, crate::ast::TypeSpec)> {
    f.routine
        .parms
        .iter()
        .filter(|p| p.role == 0)
        .filter_map(|p| {
            crate::pl::types::parse_type(&p.ty)
                .ok()
                .map(|t| (p.mode, t))
        })
        .collect()
}

/// One routine's value of a column.
#[allow(clippy::too_many_lines)] // one arm per column
fn value(txn: &mut Txn<'_>, f: &Found, col: &str) -> Value {
    let d = &f.routine.def;
    let sql = d.body == 1;
    let func = d.routine_type == 2;
    let ps = parm_types(f);
    let count = |m: u8| {
        Value::int(i64::try_from(ps.iter().filter(|(pm, _)| *pm == m).count()).unwrap_or(0))
    };
    match col {
        "SPECIFIC_SCHEMA" | "ROUTINE_SCHEMA" => s(f.schema.clone()),
        "SPECIFIC_NAME" => s(d.specific.clone()),
        "ROUTINE_NAME" => s(d.name.clone()),
        "ROUTINE_TYPE" => s(if func { "FUNCTION" } else { "PROCEDURE" }),
        "ROUTINE_CREATED" => stamp(d.created),
        "ROUTINE_DEFINER" => s(ops::read_header(txn, f.owner)
            .map(|(_, h)| store::obj::header::text_of(&h.owner))
            .unwrap_or_default()),
        "ROUTINE_BODY" => s(if sql { "SQL" } else { "EXTERNAL" }),
        "EXTERNAL_NAME" => {
            if d.entry.is_empty() {
                s(format!("{}/{}", d.program_library, d.program))
            } else {
                s(format!("{}/{}({})", d.program_library, d.program, d.entry))
            }
        }
        "EXTERNAL_LANGUAGE" if d.body == 2 => s(model::language_word(d.language)),
        "PARAMETER_STYLE" if d.body == 2 => s(model::style_word(d.style)),
        // A sourced function is as deterministic as its source (the built-ins are).
        "IS_DETERMINISTIC" => yes(d.has(flag::DETERMINISTIC) || d.body == 3),
        "SQL_DATA_ACCESS" => s(model::access_word(d.access)),
        "SQL_PATH" => {
            let mut p: Vec<String> = ["QSYS", "QSYS2", "SYSPROC", "SYSIBMADM"]
                .iter()
                .map(|x| format!("\"{x}\""))
                .collect();
            p.push(format!("\"{}\"", f.schema));
            s(p.join(","))
        }
        "PARM_SIGNATURE" => Value::Bin(
            ps.iter()
                .flat_map(|(_, t)| model::sqltype(&t.data_type).to_be_bytes())
                .collect(),
        ),
        "NUMBER_OF_RESULTS" if d.function_type == 2 => Value::int(
            i64::try_from(f.routine.parms.iter().filter(|p| p.role == 1).count()).unwrap_or(0),
        ),
        "NUMBER_OF_RESULTS" => Value::int(i64::from(func)),
        "MAX_DYNAMIC_RESULT_SETS" | "RESULT_SETS" => Value::int(d.result_sets.into()),
        "IN_PARMS" => count(1),
        "OUT_PARMS" => count(2),
        "INOUT_PARMS" => count(3),
        "PARSE_TREE" | "PARM_ARRAY" => Value::Bin(Vec::new()),
        "ROUTINE_DEFINITION" if sql => s(d.body_text.clone()),
        "FUNCTION_ORIGIN" | "FUNCTION_TYPE" if !func => s(" "),
        // 7.1 shows its SQL functions as external (C service programs).
        "FUNCTION_ORIGIN" => s(if d.body == 3 { "U" } else { "E" }),
        "FUNCTION_TYPE" => s(if d.function_type == 2 { "T" } else { "S" }),
        "EXTERNAL_ACTION" if func => s(if d.has(flag::NO_EXTERNAL_ACTION) {
            "N"
        } else {
            "E"
        }),
        "IS_NULL_CALL" if func => yes(!d.has(flag::NULL_INPUT)),
        "SCRATCH_PAD" if func => Value::int(d.scratchpad.into()),
        "FINAL_CALL" if func => yes(d.has(flag::FINAL_CALL)),
        "PARALLELIZABLE" if func => yes(d.has(flag::PARALLEL)),
        "SOURCE_SPECIFIC_SCHEMA" if d.body == 3 => s(d
            .sourced
            .rsplit_once('.')
            .map_or(String::new(), |(a, _)| a.to_string())),
        "SOURCE_SPECIFIC_NAME" if d.body == 3 => s(d
            .sourced
            .rsplit_once('.')
            .map_or(d.sourced.clone(), |(_, b)| b.to_string())),
        "IS_USER_DEFINED_CAST" if func => s("NO"),
        "FENCED" if func => yes(!d.has(flag::NOT_FENCED)),
        "INLINE" if func => yes(d.body_text.starts_with("RETURN")),
        "DBINFO" => yes(d.has(flag::DBINFO)),
        "COMMIT_ON_RETURN" => yes(d.has(flag::COMMIT_ON_RETURN)),
        "IASP_NUMBER" => Value::int(0),
        "NEW_SAVEPOINT_LEVEL" => yes(d.has(flag::NEW_SAVEPOINT_LEVEL)),
        "DEBUG_MODE" => s("0"),
        "ROUNDING_MODE" => s("E"),
        _ => Value::Null,
    }
}

/// The built-ins' attributes as pub400's `SYSROUTINES` gives them, one
/// routine a line (`SCHEMA`, `SPECIFIC`, then `COLUMN=value` with values
/// as the kit writes them), from the capture
/// tools/conformance/sql/oracle/probes/services/rtn1.out
/// (`tests/routine_attrs.rs` checks it).
const CAPTURED: &str = include_str!("services/routine_attrs.txt");

/// A built-in's captured value of a column, if the capture has it.
fn captured(b: &Shape, col: &str) -> Option<Value> {
    type Attrs = HashMap<(String, String), HashMap<String, String>>;
    static A: OnceLock<Attrs> = OnceLock::new();
    let a = A.get_or_init(|| {
        CAPTURED
            .lines()
            .filter_map(|l| {
                let mut f = l.split('\t');
                let key = (f.next()?.to_string(), f.next()?.to_string());
                let cols = f
                    .filter_map(|kv| kv.split_once('='))
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect();
                Some((key, cols))
            })
            .collect()
    });
    let raw = a.get(&(b.schema.clone(), b.specific.clone()))?.get(col)?;
    Some(if raw == "NULL" {
        Value::Null
    } else if let Some(t) = raw.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')) {
        s(t.replace("''", "'"))
    } else {
        Value::int(raw.parse().ok()?)
    })
}

/// Built-in scalar functions of no state.
fn pure(b: &Shape) -> bool {
    b.schema == "QSYS2"
        && matches!(
            b.name.as_str(),
            "BASE64_ENCODE" | "BASE64_DECODE" | "URL_ENCODE" | "URL_DECODE"
        )
}

/// A shape's type as a data type, and the catalog's word where the
/// engine has no such type.
fn shape_type(c: &Col) -> (Ty, Option<&'static str>) {
    let len = c.len;
    let digits = u8::try_from(len).unwrap_or(63);
    let t = match c.ty.as_str() {
        "CHAR" => Ty::Char(len),
        "VARCHAR" => Ty::Varchar(len),
        "GRAPHIC" => Ty::Graphic(len),
        "VARG" => Ty::Vargraphic(len),
        "CLOB" => Ty::Clob(len),
        "DBCLOB" => Ty::Dbclob(len),
        "BLOB" => Ty::Blob(len),
        "BINARY" => Ty::Binary(len),
        "VARBIN" => Ty::Varbinary(len),
        "SMALLINT" => Ty::SmallInt,
        "INTEGER" => Ty::Integer,
        "BIGINT" => Ty::BigInt,
        "NUMERIC" => Ty::Numeric(digits, c.scale),
        "DATE" => Ty::Date,
        "TIME" => Ty::Time,
        "TIMESTMP" => Ty::Timestamp(digits),
        "DOUBLE" | "FLOAT" => Ty::Double,
        // XML's text, as the engine keeps it.
        "XML" => return (Ty::Clob(2_147_483_647), Some("XML")),
        _ => Ty::Decimal(digits, c.scale),
    };
    (t, None)
}

/// One built-in's value of a column: IBM's attributes as captured; the
/// names, kinds and counts from the shape. No external name (no program
/// holds the routine here), no IBM object version comment, the times
/// QSYS's. A built-in not in the capture shows an external C routine,
/// `PARAMETER STYLE DB2SQL`, defined by `QSYS`.
fn builtin_value(b: &Shape, col: &str, created: u64) -> Value {
    let attr = if col == "RESULT_SETS" {
        "MAX_DYNAMIC_RESULT_SETS"
    } else {
        col
    };
    if let Some(v) = captured(b, attr) {
        return v;
    }
    let proc = b.kind == 'P';
    let count = |m: &str| {
        Value::int(i64::try_from(b.parms.iter().filter(|p| p.mode == m).count()).unwrap_or(0))
    };
    match col {
        "SPECIFIC_SCHEMA" | "ROUTINE_SCHEMA" => s(b.schema.clone()),
        "SPECIFIC_NAME" => s(b.specific.clone()),
        "ROUTINE_NAME" => s(b.name.clone()),
        "ROUTINE_TYPE" => s(if proc { "PROCEDURE" } else { "FUNCTION" }),
        "ROUTINE_CREATED" => stamp(created),
        "ROUTINE_DEFINER" => s("QSYS"),
        "ROUTINE_BODY" => s("EXTERNAL"),
        "EXTERNAL_LANGUAGE" => s("C"),
        "PARAMETER_STYLE" => s("DB2SQL"),
        "IS_DETERMINISTIC" => yes(pure(b)),
        "SQL_DATA_ACCESS" => s(if pure(b) {
            "NONE"
        } else if proc {
            "MODIFIES"
        } else {
            "READS"
        }),
        "PARM_SIGNATURE" => Value::Bin(
            b.parms
                .iter()
                .flat_map(|p| model::sqltype(&shape_type(p).0).to_be_bytes())
                .collect(),
        ),
        "NUMBER_OF_RESULTS" => Value::int(match b.kind {
            'T' => i64::try_from(b.cols.len()).unwrap_or(0),
            'S' => 1,
            _ => 0,
        }),
        "IN_PARMS" => count("IN"),
        "OUT_PARMS" => count("OUT"),
        "INOUT_PARMS" => count("INOUT"),
        "PARSE_TREE" | "PARM_ARRAY" => Value::Bin(Vec::new()),
        "FUNCTION_ORIGIN" | "FUNCTION_TYPE" if proc => s(" "),
        "FUNCTION_ORIGIN" | "ROUNDING_MODE" => s("E"),
        "FUNCTION_TYPE" => s(if b.kind == 'T' { "T" } else { "S" }),
        "EXTERNAL_ACTION" if !proc => s(if pure(b) { "N" } else { "E" }),
        "IS_NULL_CALL" if !proc => yes(b.kind == 'T'),
        "SCRATCH_PAD" if !proc => Value::int(0),
        "FINAL_CALL" | "PARALLELIZABLE" | "IS_USER_DEFINED_CAST" | "INLINE" if !proc => yes(false),
        "FENCED" if !proc => yes(true),
        "DBINFO" | "COMMIT_ON_RETURN" | "NEW_SAVEPOINT_LEVEL" => yes(false),
        "MAX_DYNAMIC_RESULT_SETS" | "RESULT_SETS" | "IASP_NUMBER" => Value::int(0),
        "DEBUG_MODE" => s("0"),
        _ => Value::Null,
    }
}

fn routine_rows(
    txn: &mut Txn<'_>,
    all: &[Found],
    builtins: &[&Shape],
    created: u64,
    alias: &str,
    view: &str,
) -> Table {
    let bit = match view {
        "SYSPROCS" => 2,
        "SYSFUNCS" => 4,
        _ => 1,
    };
    let chosen: Vec<&(&str, T, bool, u8)> =
        ROUTINE_COLS.iter().filter(|c| c.3 & bit != 0).collect();
    let cols = chosen
        .iter()
        .map(|(n, t, null, _)| col(alias, n, *t, *null))
        .collect();
    let mut rows = Vec::new();
    for f in all {
        let func = f.routine.def.routine_type == 2;
        if (bit == 2 && func) || (bit == 4 && !func) {
            continue;
        }
        rows.push(chosen.iter().map(|(n, ..)| value(txn, f, n)).collect());
    }
    for b in builtins {
        if (bit == 2 && b.kind != 'P') || (bit == 4 && b.kind == 'P') {
            continue;
        }
        rows.push(
            chosen
                .iter()
                .map(|(n, ..)| builtin_value(b, n, created))
                .collect(),
        );
    }
    (Schema { cols }, rows)
}

/// One `SYSPARMS` row's own values.
struct Parm<'a> {
    schema: &'a str,
    specific: &'a str,
    ordinal: i64,
    /// `IN`, `OUT`, `INOUT`.
    mode: &'a str,
    name: Option<&'a str>,
    ty: &'a Ty,
    /// The catalog's word where the type is not the engine's.
    word: Option<&'static str>,
    ccsid: Value,
    nullable: bool,
    /// `P` a parameter, `C` a scalar function's result, `R` a table function's column.
    row_type: &'a str,
    default: Option<String>,
}

/// Whether a type is numeric, has characters (not a date or time), and is binary.
fn kinds(t: &Ty) -> (bool, bool, bool) {
    let numeric = crate::pl::types::catalog_type(t).3;
    let char_like = !numeric && !matches!(t, Ty::Date | Ty::Time | Ty::Timestamp(_));
    let binary = matches!(t, Ty::Binary(_) | Ty::Varbinary(_) | Ty::Blob(_));
    (numeric, char_like, binary)
}

fn parms(all: &[Found], builtins: &[&Shape], alias: &str) -> Table {
    let cols = vec![
        col(alias, "SPECIFIC_SCHEMA", T::Varchar(128), false),
        col(alias, "SPECIFIC_NAME", T::Varchar(128), false),
        col(alias, "ORDINAL_POSITION", T::Int, false),
        col(alias, "PARAMETER_MODE", T::Varchar(5), false),
        col(alias, "PARAMETER_NAME", T::Varchar(128), true),
        col(alias, "DATA_TYPE", T::Varchar(128), false),
        col(alias, "NUMERIC_SCALE", T::Int, true),
        col(alias, "NUMERIC_PRECISION", T::Int, true),
        col(alias, "CCSID", T::Int, true),
        col(alias, "CHARACTER_MAXIMUM_LENGTH", T::Int, true),
        col(alias, "CHARACTER_OCTET_LENGTH", T::Int, true),
        col(alias, "NUMERIC_PRECISION_RADIX", T::Int, true),
        col(alias, "DATETIME_PRECISION", T::Int, true),
        col(alias, "IS_NULLABLE", T::Varchar(3), false),
        col(alias, "LONG_COMMENT", T::Varchar(2000), true),
        col(alias, "ROW_TYPE", T::Char(1), true),
        col(alias, "DATA_TYPE_SCHEMA", T::Varchar(128), true),
        col(alias, "DATA_TYPE_NAME", T::Varchar(128), true),
        col(alias, "AS_LOCATOR", T::Varchar(3), false),
        col(alias, "IASP_NUMBER", T::Small, false),
        col(alias, "NORMALIZE_DATA", T::Varchar(3), true),
        // 7.2 and later: a parameter's DEFAULT as written.
        col(alias, "DEFAULT", T::Dbclob(65_536, 1200), true),
    ];
    let mut rows: Vec<Row> = Vec::new();
    for f in all {
        for p in &f.routine.parms {
            let Ok(t) = crate::pl::types::parse_type(&p.ty) else {
                continue;
            };
            let (_, char_like, binary) = kinds(&t.data_type);
            rows.push(parm_row(&Parm {
                schema: &f.schema,
                specific: &f.routine.def.specific,
                ordinal: p.ordinal.into(),
                mode: match (p.role, p.mode) {
                    (0, 2) => "OUT",
                    (0, 3) => "INOUT",
                    (0, _) => "IN",
                    _ => "OUT",
                },
                name: (!p.name.is_empty()).then_some(p.name.as_str()),
                ty: &t.data_type,
                word: None,
                ccsid: if char_like && !binary {
                    Value::int(t.ccsid.map_or(37, i64::from))
                } else {
                    Value::Null
                },
                nullable: true,
                row_type: match p.role {
                    0 => "P",
                    1 => "R",
                    _ => "C",
                },
                default: p.default.clone(),
            }));
        }
    }
    // A built-in's parameters, then its result columns or result, in
    // one numbering (pub400's SYSPARMS); CCSIDs as recorded.
    for b in builtins {
        let parms = b.parms.iter().map(|c| ("P", c.mode.as_str(), c));
        let results = b
            .cols
            .iter()
            .map(|c| ("R", "OUT", c))
            .chain(b.result.iter().map(|c| ("C", "OUT", c)));
        for (n, (row_type, mode, c)) in parms.chain(results).enumerate() {
            let (ty, word) = shape_type(c);
            let numeric = kinds(&ty).0;
            rows.push(parm_row(&Parm {
                schema: &b.schema,
                specific: &b.specific,
                ordinal: i64::try_from(n + 1).unwrap_or(0),
                mode,
                // An unnamed parameter is `#n` in the shape.
                name: (!c.name.is_empty() && !c.name.starts_with('#')).then_some(c.name.as_str()),
                ty: &ty,
                word,
                ccsid: if numeric {
                    Value::Null
                } else {
                    Value::int(c.ccsid.into())
                },
                nullable: c.nullable,
                row_type,
                default: (row_type == "P" && !c.default.is_empty() && c.default != "-")
                    .then(|| c.default.clone()),
            }));
        }
    }
    (Schema { cols }, rows)
}

/// A `SYSPARMS` row.
fn parm_row(p: &Parm<'_>) -> Row {
    let (_, len, scale, numeric) = crate::pl::types::catalog_type(p.ty);
    let char_like = kinds(p.ty).1;
    let int = |v: i64| Value::int(v);
    let octets = match p.ty {
        Ty::Graphic(n) | Ty::Vargraphic(n) | Ty::Dbclob(n) => i64::from(*n) * 2,
        _ => len,
    };
    let datetime = match p.ty {
        Ty::Date | Ty::Time => Some(0),
        Ty::Timestamp(x) => Some(i64::from(*x)),
        _ => None,
    };
    vec![
        s(p.schema),
        s(p.specific),
        int(p.ordinal),
        s(p.mode),
        p.name.map_or(Value::Null, s),
        s(p.word.unwrap_or_else(|| model::parm_type_word(p.ty))),
        scale.map_or(Value::Null, int),
        if numeric { int(len) } else { Value::Null },
        p.ccsid.clone(),
        // A date's and time's maximum length is its characters, as IBM's.
        match p.ty {
            _ if char_like => int(len),
            Ty::Date => int(10),
            Ty::Time => int(8),
            Ty::Timestamp(x) => int(19 + i64::from(*x) + i64::from(*x > 0)),
            _ => Value::Null,
        },
        if char_like { int(octets) } else { Value::Null },
        if numeric {
            int(if matches!(p.ty, Ty::Real | Ty::Double) {
                2
            } else {
                10
            })
        } else {
            Value::Null
        },
        datetime.map_or(Value::Null, int),
        yes(p.nullable),
        Value::Null,
        s(p.row_type),
        Value::Null,
        Value::Null,
        s("NO"),
        int(0),
        s("NO"),
        p.default.clone().map_or(Value::Null, s),
    ]
}

fn deps(txn: &mut Txn<'_>, all: &[Found], alias: &str) -> Result<Table> {
    let cols = vec![
        col(alias, "SPECIFIC_SCHEMA", T::Varchar(128), false),
        col(alias, "SPECIFIC_NAME", T::Varchar(128), false),
        col(alias, "OBJECT_CATALOG", T::Varchar(128), true),
        col(alias, "OBJECT_SCHEMA", T::Varchar(128), false),
        col(alias, "OBJECT_NAME", T::Varchar(128), false),
        col(alias, "OBJECT_TYPE", T::Char(24), false),
        col(alias, "PARM_SIGNATURE", T::Bits, true),
        col(alias, "IASP_NUMBER", T::Small, false),
        col(alias, "NUMBER_OF_PARMS", T::Small, true),
    ];
    let mut rows: Vec<Row> = Vec::new();
    for f in all.iter().filter(|f| f.routine.def.body == 1) {
        let Some(info) = db::sqlinf::load(txn, f.owner)? else {
            continue;
        };
        for b in info.all(db::sqlinf::tag::DEPENDENCY) {
            let Ok(d) = db::sqlinf::body::Dependency::decode(b) else {
                continue;
            };
            rows.push(vec![
                s(f.schema.clone()),
                s(f.routine.def.specific.clone()),
                Value::Null,
                s(crate::exec::names::unquoted(d.library)),
                s(crate::exec::names::unquoted(d.name)),
                s(format!("{:<24}", "TABLE")),
                Value::Null,
                Value::int(0),
                Value::Null,
            ]);
        }
    }
    Ok((Schema { cols }, rows))
}
