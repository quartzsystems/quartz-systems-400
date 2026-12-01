// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `CREATE TABLE`, `CREATE INDEX` and `DROP`: the statement becomes DDS,
//! the DDS compiler checks it, the database creates the file.

use db::file::{self, CreateFileOpts, FileKind, MemberOpt};
use db::util::Hold;
use dds::{CompileOpts, MapRefs, NoRefs, Source, compile_lf, compile_pf};
use qsname::Name;
use store::obj::LockState;
use store::txn::Txn;

use super::{SqlContext, TableInfo};
use crate::ast::{
    ColumnDef, ColumnDefault, CreateIndex, CreateTable, DataType, Expr, Ident, Literal,
};
use crate::error::{Result, SqlError};

/// One DDS line: positional columns 6, 17, 19, 30-34, 35, 36-37 and 45.
pub(crate) fn dds(name_type: &str, name: &str, len: &str, ty: &str, dec: &str, kw: &str) -> String {
    let mut s = vec![' '; 80];
    let put = |s: &mut Vec<char>, col: usize, text: &str| {
        for (i, ch) in text.chars().enumerate() {
            if col - 1 + i < s.len() {
                s[col - 1 + i] = ch;
            }
        }
    };
    put(&mut s, 6, "A");
    put(&mut s, 17, name_type);
    put(&mut s, 19, name);
    put(&mut s, 35 - len.len(), len);
    put(&mut s, 35, ty);
    put(&mut s, 38 - dec.len(), dec);
    put(&mut s, 45, kw);
    s.into_iter().collect::<String>().trim_end().to_string()
}

/// A keyword line alone.
pub(crate) fn kw(k: &str) -> String {
    dds("", "", "", "", "", k)
}

/// The system name of an identifier: `FOR ... NAME` or the name itself.
fn sys_name(ident: &crate::ast::Ident, system: Option<&crate::ast::Ident>) -> Result<Name> {
    match system {
        Some(s) => SqlContext::sys_name(s),
        None => SqlContext::sys_name(ident),
    }
}

/// A DDS literal for `DFT`.
fn dds_literal(e: &Expr) -> Result<String> {
    Ok(match e {
        Expr::Literal(Literal::Str(s)) => format!("'{}'", s.replace('\'', "''")),
        Expr::Literal(Literal::Num(n)) => n.clone(),
        Expr::Literal(Literal::Null) => "*NULL".into(),
        Expr::Literal(Literal::Date(s) | Literal::Time(s) | Literal::Timestamp(s)) => {
            format!("'{s}'")
        }
        Expr::Literal(Literal::Bool(b)) => format!("'{}'", if *b { "TRUE" } else { "FALSE" }),
        Expr::Literal(Literal::Bin(b) | Literal::Hex(b)) => format!("X'{}'", crate::value::hex(b)),
        Expr::Neg(inner) => format!("-{}", dds_literal(inner)?),
        Expr::Register(_) => {
            return Err(SqlError::Unsupported {
                what: "a special register where DDS wants a literal".into(),
            });
        }
        _ => {
            return Err(SqlError::Unsupported {
                what: "an expression as a column default".into(),
            });
        }
    })
}

/// The `DFT` of `WITH DEFAULT`: the type's own default.
pub(super) fn system_default(t: &DataType) -> &'static str {
    match t {
        DataType::Decimal(..)
        | DataType::Numeric(..)
        | DataType::SmallInt
        | DataType::Integer
        | DataType::BigInt
        | DataType::Real
        | DataType::Double
        | DataType::DecFloat(_) => "0",
        DataType::Date => "'0001-01-01'",
        DataType::Time => "'00.00.00'",
        DataType::Timestamp(_) => "'0001-01-01-00.00.00.000000'",
        DataType::Boolean => "'FALSE'",
        DataType::Binary(_)
        | DataType::Varbinary(_)
        | DataType::Blob(_)
        | DataType::Clob(_)
        | DataType::Dbclob(_) => "''",
        _ => "' '",
    }
}

/// The text an expression default is kept as: a special register.
pub(super) fn register_text(r: crate::ast::Register) -> Result<String> {
    use crate::ast::Register;
    Ok(match r {
        Register::Date => "CURRENT DATE",
        Register::Time => "CURRENT TIME",
        Register::Timestamp(6) => "CURRENT TIMESTAMP",
        Register::Timestamp(p) => return Ok(format!("CURRENT TIMESTAMP({p})")),
        Register::User => "USER",
        Register::Server => "CURRENT SERVER",
        Register::Schema => "CURRENT SCHEMA",
        _ => {
            return Err(SqlError::Unsupported {
                what: "this special register as a column default".into(),
            });
        }
    }
    .into())
}

/// A floating-point constant (`1.5E3`, `-2E-1`) as written.
fn float_constant(e: &Expr) -> Option<String> {
    match e {
        Expr::Literal(Literal::Num(n)) if n.contains(['E', 'e']) => Some(n.clone()),
        Expr::Neg(inner) => float_constant(inner).map(|n| format!("-{n}")),
        _ => None,
    }
}

/// The heading IBM gives a column SQL makes: its name, quoted when it
/// must be, in lines of twenty characters.
pub(crate) fn default_heading(name: &str) -> Vec<String> {
    let plain = name.starts_with(|ch: char| ch.is_ascii_uppercase() || "$#@".contains(ch))
        && name
            .chars()
            .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || "$#@_".contains(ch));
    let head = if plain {
        name.to_string()
    } else {
        format!("\"{}\"", name.replace('"', "\"\""))
    };
    let chars: Vec<char> = head.chars().take(60).collect();
    chars
        .chunks(20)
        .map(|ch| ch.iter().collect::<String>().trim_end().to_string())
        .collect()
}

/// What DDS cannot say about a column, set on the compiled field: the
/// identity definition and an expression default.
pub(super) fn finish_field(f: &mut dds::FieldDef, c: &ColumnDef) -> Result<()> {
    // The SQL name when it is not the system name, up to 128 characters
    // (`column_lines` refused a longer one).
    if c.name.value != f.name.to_string() {
        f.alias = Some(c.name.value.clone());
    }
    if f.colhdg.is_empty() {
        f.colhdg = default_heading(&c.name.value);
    }
    if let Some(id) = &c.identity {
        // The full attributes are the table's `COLUMN` entry (`column`);
        // the field keeps what four bytes hold.
        let range = super::column::type_range(&c.type_spec.data_type).ok_or_else(|| {
            SqlError::Integrity {
                sqlcode: -846,
                sqlstate: "42815",
                what: format!(
                    "identity column {} must be an integer or DECIMAL(n, 0)",
                    c.name.value
                ),
            }
        })?;
        let a = super::column::attrs(id, range, &format!("identity column {}", c.name.value))?;
        f.identity = Some(dds::IdentityDef {
            always: id.always,
            start: i64::try_from(a.start).unwrap_or(i64::MAX),
            increment: i64::try_from(a.increment).unwrap_or(1),
            cycle: a.cycle,
        });
    }
    match &c.default {
        Some(ColumnDefault::Value(Expr::Register(r))) => {
            f.default = Some(dds::DefaultValue::Expr(register_text(*r)?));
        }
        Some(ColumnDefault::Value(e)) if float_constant(e).is_some() => {
            f.default = float_constant(e).map(dds::DefaultValue::Number);
        }
        Some(ColumnDefault::System) => {
            if let Some(r) = super::defaults::current_register(&c.type_spec.data_type) {
                f.default = Some(dds::DefaultValue::Expr(register_text(r)?));
            }
        }
        _ => {}
    }
    // SQL's integers hold their bytes' whole range.
    f.int_range = matches!(
        c.type_spec.data_type,
        DataType::SmallInt | DataType::Integer | DataType::BigInt
    );
    if let DataType::Timestamp(p) = c.type_spec.data_type {
        f.length = dds::DataType::timestamp_length(p);
        f.byte_len = f.length;
    }
    if let Some(t) = sql_only_type(&c.type_spec.data_type) {
        f.data_type = t;
        f.length = match c.type_spec.data_type {
            DataType::DecFloat(n) => u32::from(n),
            DataType::Binary(n)
            | DataType::Varbinary(n)
            | DataType::Blob(n)
            | DataType::Clob(n)
            | DataType::Dbclob(n) => n,
            _ => 1,
        };
        f.ccsid = match t {
            dds::DataType::Bytes | dds::DataType::Blob => Some(65535),
            dds::DataType::Dbclob => Some(1200),
            _ => c.type_spec.ccsid,
        };
        if let Some(d) = c
            .default
            .as_ref()
            .filter(|d| !matches!(d, ColumnDefault::Value(Expr::Register(_))))
        {
            f.default = match d {
                ColumnDefault::Value(Expr::Literal(Literal::Bin(b) | Literal::Hex(b))) => {
                    Some(dds::DefaultValue::Hex(b.clone()))
                }
                d => default_def(d, &c.type_spec.data_type)?,
            };
        }
    }
    Ok(())
}

/// A LOB cannot be a key.
fn no_lob_keys(rf: &dds::RecordFormat, keys: impl Iterator<Item = usize>) -> Result<()> {
    for k in keys {
        if let Some(f) = rf.fields.get(k).filter(|f| f.data_type.is_lob()) {
            // IBM: SQL0350, a LOB cannot be a key.
            return Err(SqlError::Coded {
                code: -350,
                state: "42962",
                what: format!("the LOB column {} cannot be a key", f.name),
            });
        }
    }
    Ok(())
}

/// The field type of an SQL type DDS has no letter for.
fn sql_only_type(t: &DataType) -> Option<dds::DataType> {
    Some(match t {
        DataType::DecFloat(_) => dds::DataType::DecFloat,
        DataType::Binary(_) | DataType::Varbinary(_) => dds::DataType::Bytes,
        DataType::Boolean => dds::DataType::Boolean,
        DataType::Blob(_) => dds::DataType::Blob,
        DataType::Clob(_) => dds::DataType::Clob,
        DataType::Dbclob(_) => dds::DataType::Dbclob,
        _ => return None,
    })
}

/// The bytes the stand-in character field has, and whether it is `VARLEN`.
fn sql_only_shape(t: &DataType) -> (u32, bool) {
    match t {
        DataType::DecFloat(16) => (8, false),
        DataType::DecFloat(_) => (16, false),
        DataType::Binary(n) => (*n, false),
        DataType::Varbinary(n) => (*n, true),
        DataType::Blob(_) | DataType::Clob(_) | DataType::Dbclob(_) => (dds::LOB_REF_LEN, false),
        _ => (1, false),
    }
}

/// The DDS field line(s) of a column.
fn column_lines(c: &ColumnDef) -> Result<Vec<String>> {
    column_lines_as(c, sys_name(&c.name, c.system_name.as_ref())?)
}

/// The DDS field line(s) of a column whose system name is `name`.
pub(crate) fn column_lines_as(c: &ColumnDef, name: Name) -> Result<Vec<String>> {
    crate::exec::cast::check_column(&c.type_spec)?;
    super::defaults::check(c)?;
    if c.name.value.chars().count() > db::format::sections::ALIAS_MAX {
        return Err(SqlError::NameTooLong {
            name: c.name.value.clone(),
            max: db::format::sections::ALIAS_MAX,
        });
    }
    let (len, ty, dec, mut kws): (String, &str, String, Vec<String>) = match &c.type_spec.data_type
    {
        DataType::Char(n) => (n.to_string(), "A", String::new(), vec![]),
        DataType::Varchar(n) => (n.to_string(), "A", String::new(), vec!["VARLEN".into()]),
        DataType::Graphic(n) => (n.to_string(), "G", String::new(), vec![]),
        DataType::Vargraphic(n) => (n.to_string(), "G", String::new(), vec!["VARLEN".into()]),
        DataType::Decimal(p, s) => (p.to_string(), "P", s.to_string(), vec![]),
        DataType::Numeric(p, s) => (p.to_string(), "S", s.to_string(), vec![]),
        DataType::SmallInt => ("4".into(), "B", "0".into(), vec![]),
        DataType::Integer => ("9".into(), "B", "0".into(), vec![]),
        DataType::BigInt => ("18".into(), "B", "0".into(), vec![]),
        DataType::Real => ("9".into(), "F", "0".into(), vec!["FLTPCN(*SINGLE)".into()]),
        DataType::Double => ("17".into(), "F", "0".into(), vec!["FLTPCN(*DOUBLE)".into()]),
        DataType::Date => (
            String::new(),
            "L",
            String::new(),
            vec!["DATFMT(*ISO)".into()],
        ),
        DataType::Time => (
            String::new(),
            "T",
            String::new(),
            vec!["TIMFMT(*ISO)".into()],
        ),
        DataType::Timestamp(_) => (String::new(), "Z", String::new(), vec![]),
        // DDS has no word for these: a character field of the bytes
        // stands in, and `finish_field` gives it its type.
        t => {
            let (n, varlen) = sql_only_shape(t);
            (
                n.to_string(),
                "A",
                String::new(),
                if varlen {
                    vec!["VARLEN".into()]
                } else {
                    vec![]
                },
            )
        }
    };
    let sql_only = sql_only_type(&c.type_spec.data_type).is_some();
    // FOR BIT DATA is CCSID 65535.
    let ccsid = c.type_spec.ccsid.or(c.type_spec.bit_data.then_some(65535));
    if let Some(ccsid) = ccsid.filter(|_| !sql_only) {
        kws.push(format!("CCSID({ccsid})"));
    }
    // An identity column and a row change timestamp are NOT NULL as IBM makes them.
    let generated_not_null = c.identity.is_some()
        || matches!(
            c.generated,
            Some(crate::ast::Generated::RowChangeTimestamp { .. })
        );
    if !c.not_null && !generated_not_null {
        kws.push("ALWNULL".into());
    }
    match &c.default {
        // A register is evaluated at insert; the field carries it apart,
        // as it does the default of a type DDS does not have.
        Some(ColumnDefault::Value(Expr::Register(_))) | None => {}
        Some(_) if sql_only => {}
        // DDS has no floating-point constant: `finish_field` keeps it.
        Some(ColumnDefault::Value(e)) if float_constant(e).is_some() => {}
        Some(ColumnDefault::Value(e)) => kws.push(format!("DFT({})", dds_literal(e)?)),
        // The current date or time is set on the field (`finish_field`).
        Some(ColumnDefault::System)
            if super::defaults::current_register(&c.type_spec.data_type).is_some() => {}
        Some(ColumnDefault::System) => {
            kws.push(format!("DFT({})", system_default(&c.type_spec.data_type)));
        }
    }
    // The SQL name is the field's ALIAS, set by `finish_field`: DDS's
    // keyword has no room for 128 characters.
    let mut lines = Vec::new();
    let first = kws.first().cloned().unwrap_or_default();
    lines.push(dds("", &name.to_string(), &len, ty, &dec, &first));
    for k in kws.iter().skip(1) {
        lines.push(kw(k));
    }
    Ok(lines)
}

/// The fields of `t`'s primary key, when it can be the file's keyed
/// access path. A key the constraint refuses (a second primary key, a
/// missing, repeated, null-capable or LOB column) gives `None`, and
/// `cst::add` reports it as before.
fn primary_path(rf: &dds::RecordFormat, t: &CreateTable) -> Option<Vec<Name>> {
    let mut pks = t
        .columns
        .iter()
        .flat_map(|c| &c.constraints)
        .chain(&t.constraints)
        .filter_map(|c| match c {
            crate::ast::Constraint::PrimaryKey { columns, .. } => Some(columns),
            _ => None,
        });
    let columns = pks.next()?;
    if pks.next().is_some() || columns.is_empty() {
        return None;
    }
    let mut keys: Vec<Name> = Vec::new();
    for c in columns {
        let n = super::cst::field_name(rf, c).ok()?;
        let (_, f) = rf.field(&n)?;
        if keys.contains(&n) || f.allow_null || f.data_type.is_lob() {
            return None;
        }
        keys.push(n);
    }
    Some(keys)
}

/// `CREATE TABLE` of columns: a physical file from the generated DDS,
/// its SQL names kept. `AS`, `LIKE` and `OR REPLACE` are `table`'s.
pub fn create_table_def(
    txn: &mut Txn<'_>,
    ctx: &mut SqlContext,
    t: &CreateTable,
) -> Result<store::obj::ObjectId> {
    let library = ctx.library_to_create(txn, &t.name)?;
    let (name, sql) = super::names::new_object(txn, library, &t.name.name, t.system_name.as_ref())?;
    let col_names = super::table::column_names(&t.columns)?;
    // A distinct type's column is its source type's (`udt::column`).
    let cols = super::udt::column::resolve(&t.columns)?;
    let rcdfmt = match &t.rcdfmt {
        Some(r) => SqlContext::sys_name(r)?,
        // IBM names the format after the table.
        None => super::names::format_name(name),
    };
    // Keys are constraints; the primary key is also the table's own
    // access path, as on the primary (DSPFD: keyed), so a program can
    // read it by key. The path allows duplicates: the constraint checks
    // the key. BLOCKED(rel): DROP PRIMARY KEY leaves the path keyed and
    // ALTER TABLE ADD PRIMARY KEY does not make it so.
    let mut lines = Vec::new();
    lines.push(dds("R", &rcdfmt.to_string(), "", "", "", ""));
    for (c, n) in cols.iter().zip(&col_names) {
        lines.extend(column_lines_as(c, *n)?);
    }
    let finish = |lines: &[String]| -> Result<dds::PfDefinition> {
        let mut def = compile_table(lines)?;
        for (f, c) in def.format.fields.iter_mut().zip(cols.iter()) {
            finish_field(f, c)?;
        }
        def.format.lay_out();
        Ok(def)
    };
    let mut def = finish(&lines)?;
    if let Some(keys) = primary_path(&def.format, t) {
        lines.extend(
            keys.iter()
                .map(|k| dds("K", &k.to_string(), "", "", "", "")),
        );
        def = finish(&lines)?;
    }
    no_lob_keys(&def.format, def.format.keys.iter().map(|k| k.field))?;
    let id = file::create_pf(
        txn,
        library,
        name,
        &def,
        &CreateFileOpts {
            now: ctx.clock(),
            // IBM leaves an SQL table's text blank; its kind is in its
            // `*SQLINF`.
            text: String::new(),
            // An SQL table has no size limit: SIZE(*NOMAX).
            size: file::Size::NOMAX,
            ..CreateFileOpts::default()
        },
    )?;
    finish_table(txn, ctx, library, id, sql.as_deref(), &t.name.name.value)?;
    let typed: Vec<(Name, String)> = cols
        .iter()
        .zip(&col_names)
        .filter_map(|(c, n)| c.type_spec.udt.clone().map(|u| (*n, u)))
        .collect();
    super::udt::column::record(txn, id, &typed, db::sqlinf::Kind::Table, ctx.clock())?;
    super::column::create(txn, ctx, id, t)?;
    // The constraints: the columns' own, then the table's, numbered
    // in that order.
    let rf = file::describe(txn, id)?.formats[0].format.clone();
    for c in t
        .columns
        .iter()
        .flat_map(|c| &c.constraints)
        .chain(&t.constraints)
    {
        super::cst::add(txn, ctx, id, &rf, c)?;
    }
    Ok(id)
}

/// The journal a schema keeps for its tables.
const SCHEMA_JOURNAL: &str = "QSQJRN";
/// Its first receiver.
const SCHEMA_RECEIVER: &str = "QSQJRN0001";

/// `CREATE SCHEMA`: a library with the journal `QSQJRN` and its first
/// receiver, to which tables made in it by SQL are journaled, both
/// images.
pub fn create_schema(txn: &mut Txn<'_>, ctx: &mut SqlContext, name: &Ident) -> Result<()> {
    let lib_name = SqlContext::sys_name(name)?;
    let now = ctx.clock();
    let lib = store::obj::ops::create(
        txn,
        &store::obj::CreateParams {
            library: ctx.qsys,
            name: lib_name,
            type_code: store::obj::types::LIB,
            attribute: String::new(),
            text: String::new(),
            owner: String::new(),
            system: String::new(),
            now,
            by_system: false,
        },
    )?;
    let fixed = |n: &str| Name::parse(n).expect("a valid name");
    let rcv = jrn::rcv::crtjrnrcv(
        txn,
        lib,
        fixed(SCHEMA_RECEIVER),
        &jrn::rcv::CrtJrnRcvOpts {
            now,
            ..jrn::rcv::CrtJrnRcvOpts::default()
        },
    )
    .map_err(db::DbError::from)?;
    jrn::journal::crtjrn(
        txn,
        lib,
        fixed(SCHEMA_JOURNAL),
        rcv,
        &jrn::journal::CrtJrnOpts {
            now,
            ..jrn::journal::CrtJrnOpts::default()
        },
    )
    .map_err(db::DbError::from)?;
    Ok(())
}

/// What every new SQL table gets: its SQL name kept, journaling in a
/// schema, else the `SQL7905` warning (none in QTEMP).
pub(crate) fn finish_table(
    txn: &mut Txn<'_>,
    ctx: &mut SqlContext,
    library: store::obj::ObjectId,
    id: store::obj::ObjectId,
    sql: Option<&str>,
    shown: &str,
) -> Result<()> {
    super::names::record(txn, library, id, db::sqlinf::Kind::Table, sql, ctx.clock())?;
    // `QTEMP` is no schema: its journal is a logged declared table's.
    let lib = store::obj::ops::read_header(txn, library)?
        .1
        .name
        .to_string();
    if lib != "QTEMP" && !journal_in_schema(txn, ctx, library, id)? {
        ctx.warning = Some(crate::sqlca::Warning::not_journaled(shown, &lib));
    }
    Ok(())
}

/// A table made in a library with `QSQJRN` (a schema) is journaled to it;
/// false when the library has none.
fn journal_in_schema(
    txn: &mut Txn<'_>,
    ctx: &SqlContext,
    library: store::obj::ObjectId,
    file: store::obj::ObjectId,
) -> Result<bool> {
    let lib = store::obj::library::Library::load(txn, library)?;
    let Some(journal) = lib.lookup(txn, jrn::JRN, Name::parse(SCHEMA_JOURNAL).expect("valid"))?
    else {
        return Ok(false);
    };
    db::journal::strjrnpf(txn, ctx.job, file, journal, true, false, ctx.clock())?;
    Ok(true)
}

/// The physical file definition the DDS lines make.
pub(super) fn compile_table(lines: &[String]) -> Result<dds::PfDefinition> {
    let (source, _) = Source::from_text(&lines.join("\n"));
    let comp = compile_pf(&source, &NoRefs, &CompileOpts::default());
    comp.definition.ok_or_else(|| SqlError::Database {
        what: format!("the table definition does not compile:\n{}", comp.listing),
        msgid: None,
    })
}

/// A column's field, compiled on its own.
pub(super) fn field_of(c: &ColumnDef) -> Result<dds::FieldDef> {
    if c.type_spec.udt.is_some() {
        // BLOCKED(rel): ALTER TABLE keeps no COLTYPE entries yet.
        return Err(SqlError::Unsupported {
            what: "ALTER TABLE with a column of a distinct type".into(),
        });
    }
    let mut lines = vec![dds("R", "ALTERED", "", "", "", "")];
    lines.extend(column_lines(c)?);
    let def = compile_table(&lines)?;
    let mut f = def
        .format
        .fields
        .into_iter()
        .next()
        .ok_or_else(|| SqlError::Database {
            what: "the column compiled to no field".into(),
            msgid: None,
        })?;
    finish_field(&mut f, c)?;
    Ok(f)
}

/// A column default as DDS keeps it.
pub(super) fn default_def(d: &ColumnDefault, t: &DataType) -> Result<Option<dds::DefaultValue>> {
    use dds::DefaultValue as D;
    Ok(Some(match d {
        // A date, time or timestamp's is the current one, as IBM's.
        ColumnDefault::System if super::defaults::current_register(t).is_some() => D::Expr(
            register_text(super::defaults::current_register(t).expect("a register"))?,
        ),
        ColumnDefault::System => {
            let text = system_default(t);
            match text.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
                Some(inner) => D::Quoted(inner.to_string()),
                None => D::Number(text.to_string()),
            }
        }
        ColumnDefault::Value(Expr::Register(r)) => D::Expr(register_text(*r)?),
        ColumnDefault::Value(Expr::Literal(Literal::Null)) => D::Null,
        ColumnDefault::Value(e) => {
            let text = dds_literal(e)?;
            match text.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
                Some(inner) => D::Quoted(inner.replace("''", "'")),
                None => D::Number(text),
            }
        }
    }))
}

/// `CREATE INDEX`: a keyed logical file over the table.
pub fn create_index(txn: &mut Txn<'_>, ctx: &mut SqlContext, i: &CreateIndex) -> Result<()> {
    let text = format!(
        "SQL index {}",
        i.name.name.value.chars().take(40).collect::<String>()
    );
    create_index_with_text(txn, ctx, i, &text)
}

/// `CREATE INDEX` with the file's text given.
fn create_index_with_text(
    txn: &mut Txn<'_>,
    ctx: &mut SqlContext,
    i: &CreateIndex,
    text: &str,
) -> Result<()> {
    let table = ctx.resolve_table(txn, &i.table)?;
    if table.desc.attr.kind == FileKind::Logical {
        return Err(SqlError::Unsupported {
            what: "an index over a view or another index".into(),
        });
    }
    let name = SqlContext::sys_name(&i.name.name)?;
    let library = ctx.library_to_create(txn, &i.name)?;
    let rcdfmt = match &i.rcdfmt {
        Some(r) => SqlContext::sys_name(r)?,
        None => table.format.format.name,
    };
    let lib_name = table.desc.library_name;
    let file_name = table.desc.name();
    let mut lines = Vec::new();
    if i.unique {
        lines.push(kw(if i.where_not_null {
            "UNIQUE(*EXCNULL)"
        } else {
            "UNIQUE"
        }));
    }
    lines.push(dds(
        "R",
        &rcdfmt.to_string(),
        "",
        "",
        "",
        &format!("PFILE({lib_name}/{file_name})"),
    ));
    if rcdfmt != table.format.format.name {
        lines.push(kw(&format!("FORMAT({lib_name}/{file_name})")));
    }
    for (c, desc) in &i.columns {
        let col = SqlContext::sys_name(c)?;
        if let Some((_, f)) = table
            .format
            .format
            .field(&col)
            .filter(|(_, f)| f.data_type.is_lob())
        {
            return Err(SqlError::Coded {
                code: -350,
                state: "42962",
                what: format!("the LOB column {} cannot be a key", f.name),
            });
        }
        if table.format.format.field(&col).is_none() {
            return Err(SqlError::ColumnNotFound {
                name: c.value.clone(),
            });
        }
        lines.push(dds(
            "K",
            &col.to_string(),
            "",
            "",
            "",
            if *desc { "DESCEND" } else { "" },
        ));
    }
    let mut refs = MapRefs::default();
    refs.insert(
        lib_name,
        file_name,
        table
            .desc
            .formats
            .iter()
            .map(|f| f.format.clone())
            .collect(),
    );
    let (source, _) = Source::from_text(&lines.join("\n"));
    let comp = compile_lf(&source, &refs, &CompileOpts::default());
    let Some(def) = comp.definition else {
        return Err(SqlError::Database {
            what: format!("the index definition does not compile:\n{}", comp.listing),
            msgid: None,
        });
    };
    build_index(txn, ctx, &table, library, name, &def, text).map(|_| ())
}

/// The index file over `table`, its path built taking turns: the table
/// held `*SHRNUP` throughout (read, never changed, by others), the new
/// file `*EXCL` from its creation, and the file gone again when the
/// build fails or is ended.
pub(crate) fn build_index(
    txn: &mut Txn<'_>,
    ctx: &mut SqlContext,
    table: &TableInfo,
    library: store::obj::ObjectId,
    name: Name,
    def: &dds::LfDefinition,
    text: &str,
) -> Result<store::obj::ObjectId> {
    let base = table.id;
    let job = ctx.job;
    let now = ctx.clock();
    let text: String = text.chars().take(50).collect();
    let what = table.desc.name().to_string();
    let base_hold = Hold::take(
        txn,
        job,
        &[
            (base, LockState::SharedNoUpdate),
            (table.member.object, LockState::SharedNoUpdate),
        ],
        &what,
    )?;
    let opts = CreateFileOpts {
        now,
        text: text.clone(),
        member: MemberOpt::None,
        ..CreateFileOpts::default()
    };
    let lf = match file::create_lf(txn, library, name, def, &mut |_| Ok(base), &opts) {
        Ok(id) => id,
        Err(e) => {
            base_hold.release(txn);
            return Err(e.into());
        }
    };
    let built =
        Hold::take(txn, job, &[(lf, LockState::Exclusive)], &name.to_string()).and_then(|hold| {
            let r =
                file::add_lf_member_paused(txn, lf, name, &text, None, now, &mut |t| ctx.pause(t));
            hold.release(txn);
            r
        });
    if built.is_err() {
        // Nothing of it stays, the parts it committed included.
        let _ = file::delete_file(txn, job, lf);
    }
    base_hold.release(txn);
    built?;
    Ok(lf)
}

/// A DDS literal for `COMP`, `RANGE` and `VALUES`.
fn selomit_literal(e: &Expr) -> Result<String> {
    match e {
        Expr::Literal(Literal::Str(s)) => Ok(format!("'{}'", s.replace('\'', "''"))),
        Expr::Literal(Literal::Num(n)) => Ok(n.clone()),
        Expr::Neg(inner) => Ok(format!("-{}", selomit_literal(inner)?)),
        _ => Err(SqlError::Unsupported {
            what: "a view condition that is not column against literal".into(),
        }),
    }
}

/// The `S` lines of a view's `WHERE`: `AND`ed comparisons of a column
/// with a literal, `BETWEEN` and `IN` lists.
pub(crate) fn select_lines(
    e: &Expr,
    out: &mut Vec<String>,
    renames: &std::collections::HashMap<Name, Name>,
) -> Result<()> {
    use crate::ast::CmpOp;
    match e {
        Expr::And(a, b) => {
            select_lines(a, out, renames)?;
            select_lines(b, out, renames)
        }
        Expr::Compare(a, op, b, None) => {
            let Expr::Column(c) = &**a else {
                return Err(SqlError::Unsupported {
                    what: "a view condition with an expression on the left".into(),
                });
            };
            let name = SqlContext::sys_name(&c.column)?;
            let name = renames.get(&name).copied().unwrap_or(name);
            let word = match op {
                CmpOp::Eq => "EQ",
                CmpOp::Ne => "NE",
                CmpOp::Lt => "LT",
                CmpOp::Le => "LE",
                CmpOp::Gt => "GT",
                CmpOp::Ge => "GE",
            };
            out.push(dds(
                "S",
                &name.to_string(),
                "",
                "",
                "",
                &format!("COMP({word} {})", selomit_literal(b)?),
            ));
            Ok(())
        }
        Expr::Between(a, lo, hi, false) => {
            let Expr::Column(c) = &**a else {
                return Err(SqlError::Unsupported {
                    what: "a view condition with an expression on the left".into(),
                });
            };
            let name = SqlContext::sys_name(&c.column)?;
            let name = renames.get(&name).copied().unwrap_or(name);
            out.push(dds(
                "S",
                &name.to_string(),
                "",
                "",
                "",
                &format!("RANGE({} {})", selomit_literal(lo)?, selomit_literal(hi)?),
            ));
            Ok(())
        }
        Expr::InList(a, list, false) => {
            let Expr::Column(c) = &**a else {
                return Err(SqlError::Unsupported {
                    what: "a view condition with an expression on the left".into(),
                });
            };
            let name = SqlContext::sys_name(&c.column)?;
            let name = renames.get(&name).copied().unwrap_or(name);
            let vals = list
                .iter()
                .map(selomit_literal)
                .collect::<Result<Vec<_>>>()?;
            out.push(dds(
                "S",
                &name.to_string(),
                "",
                "",
                "",
                &format!("VALUES({})", vals.join(" ")),
            ));
            Ok(())
        }
        _ => Err(SqlError::Unsupported {
            what: "a view condition DDS select/omit cannot express".into(),
        }),
    }
}

/// `CREATE VIEW`: a logical file when the query is a projection, with
/// renames and a simple `WHERE`, over one table.
#[allow(clippy::too_many_lines)]
pub fn create_view(
    txn: &mut Txn<'_>,
    ctx: &mut SqlContext,
    v: &crate::ast::CreateView,
    library: store::obj::ObjectId,
    name: Name,
) -> Result<store::obj::ObjectId> {
    use crate::ast::{QueryBody, SelectItem, TableRef};
    let QueryBody::Select(sel) = &v.query.body else {
        return Err(SqlError::Unsupported {
            what: "a view over VALUES or UNION".into(),
        });
    };
    if sel.from.len() != 1
        || !sel.group_by.is_empty()
        || sel.distinct
        || sel.having.is_some()
        || !v.query.order_by.is_empty()
    {
        return Err(SqlError::Unsupported {
            what: "a view that is not a plain selection from one table".into(),
        });
    }
    let TableRef::Table { name: tname, .. } = &sel.from[0] else {
        return Err(SqlError::Unsupported {
            what: "a view over a join or a derived table".into(),
        });
    };
    let table = ctx.resolve_table(txn, tname)?;
    let lib_name = table.desc.library_name;
    let file_name = table.desc.name();
    let mut lines = vec![dds(
        "R",
        &table.format.format.name.to_string(),
        "",
        "",
        "",
        &format!("PFILE({lib_name}/{file_name})"),
    )];
    let mut n = 0;
    let mut renames: std::collections::HashMap<Name, Name> = std::collections::HashMap::new();
    for item in &sel.items {
        match item {
            SelectItem::Star | SelectItem::TableStar(_) => {}
            SelectItem::Expr(Expr::Column(c), alias) => {
                // A name DDS cannot write (long or delimited): the view runs
                // its query instead.
                let not_dds = || SqlError::Unsupported {
                    what: "a view column DDS cannot name".into(),
                };
                let base = SqlContext::sys_name(&c.column).map_err(|_| not_dds())?;
                if table.format.format.field(&base).is_none() {
                    return Err(not_dds());
                }
                let out_name = match (v.columns.get(n), alias) {
                    (Some(col), _) => SqlContext::sys_name(col).map_err(|_| not_dds())?,
                    (None, Some(a)) => SqlContext::sys_name(a).map_err(|_| not_dds())?,
                    (None, None) => base,
                };
                if out_name == base {
                    lines.push(dds("", &base.to_string(), "", "", "", ""));
                } else {
                    renames.insert(base, out_name);
                    lines.push(dds(
                        "",
                        &out_name.to_string(),
                        "",
                        "",
                        "",
                        &format!("RENAME({base})"),
                    ));
                }
                n += 1;
            }
            SelectItem::Expr(..) => {
                return Err(SqlError::Unsupported {
                    what: "a view column that is an expression".into(),
                });
            }
        }
    }
    if let Some(w) = &sel.where_clause {
        // DDS tests a select/omit field only when the format holds it.
        let projected: Vec<String> = sel
            .items
            .iter()
            .filter_map(|i| match i {
                SelectItem::Expr(Expr::Column(c), _) => Some(c.column.value.clone()),
                _ => None,
            })
            .collect();
        let all = sel
            .items
            .iter()
            .any(|i| matches!(i, SelectItem::Star | SelectItem::TableStar(_)));
        if !all
            && let Some(c) = crate::ast::columns_of(w)
                .iter()
                .find(|c| !projected.contains(&c.column.value))
        {
            return Err(SqlError::Unsupported {
                what: format!(
                    "a view condition on {}, a column the view does not select",
                    c.column.value
                ),
            });
        }
        select_lines(w, &mut lines, &renames)?;
    }
    let mut refs = MapRefs::default();
    refs.insert(
        lib_name,
        file_name,
        table
            .desc
            .formats
            .iter()
            .map(|f| f.format.clone())
            .collect(),
    );
    let (source, _) = Source::from_text(&lines.join("\n"));
    let comp = compile_lf(&source, &refs, &CompileOpts::default());
    let Some(def) = comp.definition else {
        return Err(SqlError::Database {
            what: format!("the view definition does not compile:\n{}", comp.listing),
            msgid: None,
        });
    };
    let base_id = table.id;
    Ok(file::create_lf(
        txn,
        library,
        name,
        &def,
        &mut |_| Ok(base_id),
        // IBM leaves an SQL view's text blank; its kind is in its
        // `*SQLINF`.
        &CreateFileOpts {
            now: ctx.clock(),
            text: String::new(),
            ..CreateFileOpts::default()
        },
    )?)
}
