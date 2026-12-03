// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Row and column access control (Db2 for i 7.2): row permissions and
//! column masks, kept as the table's `CONTROL` entries
//! (`db::sqlinf::control`), and `ALTER TABLE ... ACTIVATE | DEACTIVATE
//! ROW | COLUMN ACCESS CONTROL` (the `TABLE` entry's bits).
//!
//! IBM gives these to holders of the `QIBM_DB_SECADM` function usage;
//! QS/400's function registry is V7R1M0's, without it, so `*SECADM`
//! special authority stands for it, as for `SECURED` triggers.
//!
//! While row access control is active a query, `UPDATE` or `DELETE` of
//! the table sees only the rows an enabled permission's condition is true
//! for (none without one: the default permission is `1 = 0`); an
//! `INSERT` or `UPDATE` must leave a row one of them is true for
//! (`SQ20471`). While column access control is active the value of a
//! column with an enabled mask is the mask's `CASE` expression over the
//! row, in the rows a query reads.

use db::sqlinf::body::TableDef;
use db::sqlinf::control::{self, Control, ControlKind};
use db::sqlinf::{self, SqlInfo, tag};
use store::obj::ObjectId;
use store::txn::Txn;

use super::SqlContext;
use crate::ast::{ControlStmt, CreateControl, ObjectName};
use crate::error::{Result, SqlError};

mod apply;

pub use apply::{Active, Unmasked, active, check_row, mask_rows, permit_rows, unmasked};

/// The statement's name, for the SQLCA.
#[must_use]
pub fn statement_type(c: &ControlStmt) -> &'static str {
    match c {
        ControlStmt::Create(c) if c.column.is_some() => "CREATE MASK",
        ControlStmt::Create(_) => "CREATE PERMISSION",
        ControlStmt::Alter { mask: true, .. } => "ALTER MASK",
        ControlStmt::Alter { .. } => "ALTER PERMISSION",
        ControlStmt::Drop { mask: true, .. } => "DROP MASK",
        ControlStmt::Drop { .. } => "DROP PERMISSION",
    }
}

/// The security administrator's statements: `*SECADM` (`SQL0552`). A
/// store without profiles (tools, tests) passes.
pub fn check_secadm(txn: &mut Txn<'_>, ctx: &SqlContext, what: &str) -> Result<()> {
    let user = ctx.user.to_ascii_uppercase();
    let Ok(p) = sec::auth::principal::Principal::load(txn, ctx.qsys, &user, 0) else {
        return Ok(());
    };
    if p.has(sec::profile::spcaut::SpecialAuth::SECADM) {
        return Ok(());
    }
    Err(SqlError::Coded {
        code: -552,
        state: "42502",
        what: format!("{user} is not authorized to {what}"),
    })
}

/// A rule calls built-in functions only: whether a user function is
/// `SECURED` is not kept, so one in a rule is refused (`SQL0084`).
fn no_user_functions(txn: &mut Txn<'_>, ctx: &SqlContext, rule: &str) -> Result<()> {
    use crate::lex::Tok;
    let toks: Vec<Tok> = crate::lex::tokenize(rule)?
        .into_iter()
        .map(|t| t.tok)
        .collect();
    let ident = |t: &Tok| match t {
        Tok::Word(w) | Tok::Delimited(w) => Some(w.clone()),
        _ => None,
    };
    for (i, t) in toks.iter().enumerate() {
        let Some(name) = ident(t) else { continue };
        if toks.get(i + 1) != Some(&Tok::Sym("(")) {
            continue;
        }
        let qualified = i >= 2 && matches!(toks[i - 1], Tok::Sym("." | "/"));
        let n = match qualified.then(|| ident(&toks[i - 2])).flatten() {
            Some(schema) => ObjectName::qualified(&schema, &name),
            None => ObjectName::new(&name),
        };
        if !super::routine::find::named(txn, ctx, &n, 2)?.is_empty() {
            return Err(SqlError::Unsupported {
                what: format!(
                    "user function {name} in a permission or mask; BLOCKED(rel): routines keep no SECURED attribute"
                ),
            });
        }
    }
    Ok(())
}

/// `CONTROL` of `SYSTABLES`: `R`, `C`, `B` or blank.
#[must_use]
pub fn control_letter(info: Option<&SqlInfo>) -> &'static str {
    let d = table_def(info);
    match (d.row_access, d.column_access) {
        (true, true) => "B",
        (true, false) => "R",
        (false, true) => "C",
        (false, false) => " ",
    }
}

fn table_def(info: Option<&SqlInfo>) -> TableDef {
    info.and_then(|i| i.first(tag::TABLE))
        .and_then(|b| TableDef::decode(b).ok())
        .unwrap_or_default()
}

/// Run a permission or mask statement.
pub fn run(txn: &mut Txn<'_>, ctx: &mut SqlContext, c: &ControlStmt) -> Result<()> {
    check_secadm(txn, ctx, statement_type(c))?;
    match c {
        ControlStmt::Create(c) => create(txn, ctx, c),
        ControlStmt::Alter { mask, name, enable } => {
            let (table, mut all, at) = find(txn, ctx, name, *mask)?;
            if let Some(on) = enable {
                all[at].enabled = *on;
            } else {
                // REGENERATE: the rule is checked again over the table now.
                let t = super::table::table_info(txn, table)?;
                apply::check_rule(&t, &all[at], ctx.naming)?;
                no_user_functions(txn, ctx, &all[at].rule)?;
            }
            all[at].altered = ctx.clock();
            save(txn, ctx, table, &all)
        }
        ControlStmt::Drop { mask, name } => {
            let (table, mut all, at) = find(txn, ctx, name, *mask)?;
            all.remove(at);
            save(txn, ctx, table, &all)
        }
    }
}

fn load(txn: &mut Txn<'_>, id: ObjectId) -> Result<Vec<Control>> {
    match sqlinf::load(txn, id)? {
        Some(info) => Ok(control::all(&info)?),
        None => Ok(Vec::new()),
    }
}

fn save(txn: &mut Txn<'_>, ctx: &SqlContext, id: ObjectId, all: &[Control]) -> Result<()> {
    super::temporal::update_info(txn, ctx, id, |info| control::set_all(info, all))
}

/// The library a permission or mask named `name` is in, and its SQL name.
fn place(txn: &mut Txn<'_>, ctx: &SqlContext, name: &ObjectName) -> Result<(ObjectId, String)> {
    let lib = ctx.library_to_create(txn, name)?;
    Ok((lib, name.name.value.clone()))
}

/// Every table of `lib` with permissions or masks: its object and them.
fn in_library(txn: &mut Txn<'_>, lib: ObjectId) -> Result<Vec<(ObjectId, Vec<Control>)>> {
    let mut out = Vec::new();
    for (_, id) in store::obj::ops::list(txn, lib, Some(store::obj::types::FILE))? {
        let all = load(txn, id).unwrap_or_default();
        if !all.is_empty() {
            out.push((id, all));
        }
    }
    Ok(out)
}

/// A permission (`mask` false) or mask by name: its table, the table's
/// controls and its place among them (`SQL0204` when there is none).
fn find(
    txn: &mut Txn<'_>,
    ctx: &SqlContext,
    name: &ObjectName,
    mask: bool,
) -> Result<(ObjectId, Vec<Control>, usize)> {
    let (lib, sql) = place(txn, ctx, name)?;
    let kind = if mask {
        ControlKind::Mask
    } else {
        ControlKind::Permission
    };
    for (id, all) in in_library(txn, lib)? {
        if let Some(at) = all
            .iter()
            .position(|c| c.name == sql && c.kind == kind && !c.implicit)
        {
            return Ok((id, all, at));
        }
    }
    Err(SqlError::ObjectNotFound {
        name: name.to_string(),
        kind: if mask { "mask" } else { "permission" },
    })
}

/// `CREATE [OR REPLACE] PERMISSION | MASK`.
fn create(txn: &mut Txn<'_>, ctx: &mut SqlContext, c: &CreateControl) -> Result<()> {
    let t = ctx.resolve_table(txn, &c.table)?;
    if t.desc.attr.kind != db::file::FileKind::Physical || t.desc.header.sql.is_none() {
        return Err(SqlError::Coded {
            code: -156,
            state: "42809",
            what: format!("{} is not an SQL table", c.table),
        });
    }
    let (lib, sql) = place(txn, ctx, &c.name)?;
    if lib != t.desc.header.library {
        return Err(SqlError::Unsupported {
            what: "a permission or mask in another schema than its table's; BLOCKED(rel): kept with the table".into(),
        });
    }
    super::names::check_length(&c.name.name)?;
    let kind = if c.column.is_some() {
        ControlKind::Mask
    } else {
        ControlKind::Permission
    };
    let column = match &c.column {
        Some(col) => {
            Some(
                t.field(&col.value)
                    .map(|(_, f)| f.name)
                    .ok_or_else(|| SqlError::Coded {
                        code: -205,
                        state: "42703",
                        what: format!("column {} is not in table {}", col.value, c.table),
                    })?,
            )
        }
        None => None,
    };
    let mut entry = Control {
        kind,
        enabled: c.enable,
        implicit: false,
        column,
        schema: store::obj::ops::read_header(txn, lib)?.1.name,
        name: sql.clone(),
        correlation: c
            .correlation
            .as_ref()
            .map(|i| i.value.clone())
            .unwrap_or_default(),
        rule: c.rule_text.trim().to_string(),
        owner: qsname::Name::parse(&ctx.user.to_ascii_uppercase())
            .unwrap_or_else(|_| qsname::Name::parse("QSECOFR").expect("valid")),
        created: ctx.clock(),
        altered: 0,
    };
    apply::check_rule(&t, &entry, ctx.naming)?;
    no_user_functions(txn, ctx, &entry.rule)?;
    // The name is the schema's: another table's control of it is a
    // duplicate too.
    let mut replaced = None;
    for (id, all) in in_library(txn, lib)? {
        if let Some(at) = all.iter().position(|x| x.name == sql && !x.implicit) {
            if !c.replace || all[at].kind != kind || id != t.id {
                return Err(SqlError::Exists {
                    name: c.name.to_string(),
                    kind: if all[at].kind == ControlKind::Mask {
                        "mask"
                    } else {
                        "permission"
                    },
                });
            }
            replaced = Some(at);
        }
    }
    let mut all = load(txn, t.id)?;
    if kind == ControlKind::Mask
        && all
            .iter()
            .enumerate()
            .any(|(i, x)| x.kind == ControlKind::Mask && x.column == column && Some(i) != replaced)
    {
        return Err(SqlError::Exists {
            name: format!("a mask of column {}", column.expect("mask")),
            kind: "mask",
        });
    }
    match replaced {
        Some(at) => {
            entry.created = all[at].created;
            entry.altered = ctx.clock();
            all[at] = entry;
        }
        None => all.push(entry),
    }
    save(txn, ctx, t.id, &all)
}

/// The default permission's name: `QIBM_DEFAULT_table_schema`.
fn default_name(table: &str, schema: &str) -> String {
    format!("QIBM_DEFAULT_{table}_{schema}")
}

/// `ALTER TABLE ... ACTIVATE | DEACTIVATE ROW | COLUMN ACCESS CONTROL`:
/// activating row access control makes the default permission (no
/// rows), deactivating it drops it.
pub fn activate(
    txn: &mut Txn<'_>,
    ctx: &SqlContext,
    t: &super::TableInfo,
    row: bool,
    on: bool,
) -> Result<()> {
    let mut info = sqlinf::load(txn, t.id)?.unwrap_or_else(|| SqlInfo::new(sqlinf::Kind::Table));
    let mut d = table_def(Some(&info));
    let mut all = control::all(&info)?;
    if row {
        all.retain(|c| !c.implicit);
        if on {
            let schema = t.desc.library_name;
            all.push(Control {
                kind: ControlKind::Permission,
                enabled: true,
                implicit: true,
                column: None,
                schema,
                name: default_name(
                    &super::names::sql_name(txn, t.id),
                    &super::names::schema_name(txn, t.desc.header.library),
                ),
                correlation: String::new(),
                rule: "1 = 0".into(),
                owner: schema_owner(t),
                created: ctx.clock(),
                altered: 0,
            });
        }
        d.row_access = on;
    } else {
        d.column_access = on;
    }
    control::set_all(&mut info, &all);
    if d == TableDef::default() {
        info.remove(tag::TABLE);
    } else {
        info.set(tag::TABLE, d.encode());
    }
    sqlinf::save(txn, t.id, &info, ctx.clock())?;
    Ok(())
}

fn schema_owner(t: &super::TableInfo) -> qsname::Name {
    qsname::Name::parse(&ccsid::decode_trimmed(&t.desc.header.owner))
        .unwrap_or_else(|_| qsname::Name::parse("QSYS").expect("valid"))
}

/// Every permission and mask of the tables of the libraries `ctx` lists
/// in the catalog: (table library, table, control).
pub fn catalog(txn: &mut Txn<'_>, ctx: &SqlContext) -> Result<Vec<(ObjectId, ObjectId, Control)>> {
    let mut out = Vec::new();
    let mut libs: Vec<ObjectId> =
        store::obj::ops::list(txn, ctx.qsys, Some(store::obj::types::LIB))?
            .into_iter()
            .map(|(_, id)| id)
            .collect();
    libs.insert(0, ctx.qsys);
    for lib in libs {
        for (id, all) in in_library(txn, lib).unwrap_or_default() {
            out.extend(all.into_iter().map(|c| (lib, id, c)));
        }
    }
    Ok(out)
}

/// `VERIFY_GROUP_FOR_USER(user, group, ...)`: 1 when `user` is one of
/// the names or a member of one (its group profile or a supplemental
/// group), else 0; null for a null user. A store without profiles knows
/// a user's own name only.
pub fn verify_group(
    txn: &mut Txn<'_>,
    ctx: &SqlContext,
    args: &[crate::value::Value],
) -> Result<crate::value::Value> {
    use crate::value::Value;
    if args.len() < 2 {
        return Err(SqlError::Coded {
            code: -170,
            state: "42605",
            what: "VERIFY_GROUP_FOR_USER takes a user and at least one group".into(),
        });
    }
    if args[0].is_null() {
        return Ok(Value::Null);
    }
    let user = args[0].as_text().trim().to_ascii_uppercase();
    let mut names = vec![user.clone()];
    if let Ok(p) = sec::auth::principal::Principal::load(txn, ctx.qsys, &user, 0) {
        names.extend(p.groups.iter().map(|g| g.to_ascii_uppercase()));
    }
    let hit = args[1..]
        .iter()
        .filter(|g| !g.is_null())
        .any(|g| names.contains(&g.as_text().trim().to_ascii_uppercase()));
    Ok(Value::int(i64::from(hit)))
}
