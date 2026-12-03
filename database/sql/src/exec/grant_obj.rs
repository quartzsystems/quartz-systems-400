// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `GRANT` and `REVOKE` on objects other than tables, as object
//! authorities on the object behind each, the way the primary maps them
//! (`tools/conformance/sql/cases/objects2/GRANTUDT`, `ddl/GRANTRTN`):
//!
//! - a type's `USAGE` is `*OBJOPR *EXECUTE`;
//! - a variable's `READ` is `*OBJOPR *READ *EXECUTE`, `WRITE` `*OBJOPR
//!   *UPD *EXECUTE`;
//! - a routine's (its `*PGM` or `*SRVPGM`) and a package's `EXECUTE` is
//!   `*OBJOPR *EXECUTE`;
//! - a sequence's (its `*DTAARA`) `USAGE` is `*CHANGE`;
//! - a schema's (its library) `USAGE` is `*OBJOPR *READ *EXECUTE`,
//!   `CREATEIN` that and `*ADD` (IBM's table; V7R1M0 has no schema
//!   privileges);
//! - `ALTER` is `*OBJALTER`; `ALL` is every one of the kind's;
//!   `WITH GRANT OPTION` adds `*OBJMGT`.
//!
//! `REVOKE` takes a privilege's own authorities and keeps those the
//! privileges left still need.

use sec::auth::bits::Auth;
use sec::auth::grant;
use store::obj::header::Authority as A;
use store::obj::{ObjectId, guard};
use store::txn::Txn;

use super::SqlContext;
use super::grant::{grant_one, sec_err};
use crate::ast::{DropRoutine, Grant, Grantee, ObjectName, RoutineKind, TypeSpec};
use crate::error::{Result, SqlError};
use crate::sqlca::Warning;

/// One privilege of a kind: its name, what it grants, and the
/// authorities that say it is held (and that `REVOKE` takes).
struct Priv {
    name: &'static str,
    grants: u32,
    held: u32,
}

const fn p(name: &'static str, grants: u32, held: u32) -> Priv {
    Priv { name, grants, held }
}

const ALTER: Priv = p("ALTER", A::OBJALTER, A::OBJALTER);
const EXEC: Priv = p("EXECUTE", A::OBJOPR | A::EXECUTE, A::EXECUTE);
const CHANGE: u32 = A::READ | A::ADD | A::UPD | A::DLT | A::EXECUTE;

/// The privileges of a kind.
fn privileges(kind: &str) -> &'static [Priv] {
    const TYPE: &[Priv] = &[p("USAGE", A::OBJOPR | A::EXECUTE, A::EXECUTE), ALTER];
    const VARIABLE: &[Priv] = &[
        p("READ", A::OBJOPR | A::READ | A::EXECUTE, A::READ),
        p("WRITE", A::OBJOPR | A::UPD | A::EXECUTE, A::UPD),
        ALTER,
    ];
    const ROUTINE: &[Priv] = &[EXEC, ALTER];
    const SEQUENCE: &[Priv] = &[p("USAGE", A::OBJOPR | CHANGE, CHANGE), ALTER];
    const SCHEMA: &[Priv] = &[
        p(
            "USAGE",
            A::OBJOPR | A::READ | A::EXECUTE,
            A::READ | A::EXECUTE,
        ),
        p(
            "CREATEIN",
            A::OBJOPR | A::READ | A::EXECUTE | A::ADD,
            A::ADD,
        ),
    ];
    match kind {
        "TYPE" => TYPE,
        "VARIABLE" => VARIABLE,
        "SEQUENCE" => SEQUENCE,
        "SCHEMA" => SCHEMA,
        _ => ROUTINE,
    }
}

/// Whether the kind is one this module grants on.
#[must_use]
pub fn handles(kind: &str) -> bool {
    matches!(
        kind,
        "TYPE"
            | "VARIABLE"
            | "PROCEDURE"
            | "FUNCTION"
            | "SPECIFIC PROCEDURE"
            | "SPECIFIC FUNCTION"
            | "SEQUENCE"
            | "PACKAGE"
            | "SCHEMA"
    )
}

fn find<'a>(kind: &str, name: &str) -> Option<&'a Priv> {
    privileges(kind).iter().find(|p| p.name == name)
}

/// The object a name of a kind means: `SQL0204` when there is none (a
/// routine name meaning more than one is not found either, as on the
/// primary).
fn object(
    txn: &mut Txn<'_>,
    ctx: &mut SqlContext,
    kind: &str,
    name: &ObjectName,
    signature: Option<&Vec<TypeSpec>>,
) -> Result<ObjectId> {
    let not_found = |what: &'static str| SqlError::ObjectNotFound {
        name: name.to_string(),
        kind: what,
    };
    match kind {
        "TYPE" => super::udt::find(txn, ctx, name)?
            .map(|(id, _)| id)
            .ok_or_else(|| not_found("type")),
        "VARIABLE" => super::var::find(txn, ctx, name)?
            .map(|f| f.id)
            .ok_or_else(|| not_found("variable")),
        "SEQUENCE" => super::seq::resolve(txn, ctx, name).map(|(id, _)| id),
        "SCHEMA" => super::names::schema(txn, ctx.qsys, &name.name)?.ok_or_else(|| {
            SqlError::ObjectNotFound {
                name: name.name.value.clone(),
                kind: "schema",
            }
        }),
        "PACKAGE" => {
            let lib = ctx
                .library_for(txn, name)
                .map_err(|_| not_found("package"))?;
            let sys = SqlContext::sys_name(&name.name).map_err(|_| not_found("package"))?;
            let l = store::obj::library::Library::load(txn, lib)?;
            l.lookup(txn, db::sqlpkg::SQLPKG, sys)?
                .ok_or_else(|| not_found("package"))
        }
        _ => {
            let d = DropRoutine {
                kind: if kind.ends_with("PROCEDURE") {
                    RoutineKind::Procedure
                } else {
                    RoutineKind::Function
                },
                specific: kind.starts_with("SPECIFIC"),
                name: name.clone(),
                signature: signature.cloned(),
            };
            match super::routine::create::the_one(txn, ctx, &d) {
                Ok(f) => Ok(f.owner),
                Err(SqlError::Coded { code: -476, .. }) => {
                    Err(not_found(if d.kind == RoutineKind::Procedure {
                        "procedure"
                    } else {
                        "function"
                    }))
                }
                Err(e) => Err(e),
            }
        }
    }
}

/// `GRANT` (`revoke` false) or `REVOKE` on objects of a kind.
pub fn run(
    txn: &mut Txn<'_>,
    ctx: &mut SqlContext,
    g: &Grant,
    kind: &str,
    names: &[ObjectName],
    signatures: &[Option<Vec<TypeSpec>>],
    revoke: bool,
) -> Result<()> {
    // A privilege the kind has not is a syntax error on the primary.
    if let Some(p) = g
        .privileges
        .iter()
        .find(|p| !p.columns.is_empty() || find(kind, &p.name).is_none())
    {
        return Err(SqlError::Syntax {
            line: 1,
            col: 1,
            found: p.name.clone(),
            expected: format!("a {} privilege", kind.to_lowercase()),
        });
    }
    let privs: Vec<&Priv> = if g.all {
        privileges(kind).iter().collect()
    } else {
        g.privileges
            .iter()
            .filter_map(|p| find(kind, &p.name))
            .collect()
    };
    for (i, name) in names.iter().enumerate() {
        let id = object(
            txn,
            ctx,
            kind,
            name,
            signatures.get(i).and_then(Option::as_ref),
        )?;
        let h = grant::header(txn, id).map_err(sec_err)?;
        guard::check(txn, "obj.grant", &h)?;
        for who in &g.grantees {
            if revoke {
                revoke_one(txn, ctx, (kind, id), who, &privs, g.all, &name.name.value)?;
            } else {
                let mut bits = privs.iter().fold(0, |a, p| a | p.grants);
                if g.grant_option {
                    bits |= A::OBJMGT;
                }
                grant_one(txn, ctx, id, who, bits)?;
            }
        }
    }
    Ok(())
}

/// What is left of `have` once `gone` are revoked: the privileges still
/// held keep what they grant.
fn after_revoke(kind: &str, have: u32, gone: &[&str]) -> u32 {
    let all = privileges(kind);
    let mine = all.iter().fold(0, |a, p| a | p.grants);
    let mut left = have & !mine;
    for p in all {
        if have & p.held == p.held && !gone.contains(&p.name) {
            left |= p.grants;
        }
    }
    if left & !A::OBJMGT == 0 { 0 } else { left }
}

fn revoke_one(
    txn: &mut Txn<'_>,
    ctx: &mut SqlContext,
    (kind, id): (&str, ObjectId),
    who: &Grantee,
    privs: &[&Priv],
    all: bool,
    shown: &str,
) -> Result<()> {
    let h = grant::header(txn, id).map_err(sec_err)?;
    let cur = match who {
        Grantee::Public => Some(Auth::of(h.public_authority)),
        Grantee::User(u) => grant::private(txn, &h, &u.value.to_uppercase()).map_err(sec_err)?,
    };
    let have = cur.unwrap_or(Auth::EXCLUDE).0;
    let (left, missing) = if all {
        (0, false)
    } else {
        let gone: Vec<&str> = privs.iter().map(|p| p.name).collect();
        let missing = privs.iter().any(|p| have & p.held != p.held);
        (after_revoke(kind, have, &gone), missing)
    };
    if missing || cur.is_none() && !all {
        ctx.warning = Some(Warning::not_all_revoked(shown));
    }
    match who {
        Grantee::Public => grant::set_public(txn, id, Some(Auth(left))).map_err(sec_err),
        Grantee::User(u) if cur.is_some() => {
            let keep = (left != 0).then_some(Auth(left));
            grant::set_private(txn, ctx.qsys, id, &u.value.to_uppercase(), keep).map_err(sec_err)
        }
        Grantee::User(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revoke_keeps_what_the_others_need() {
        let all = A::OBJOPR | A::READ | A::EXECUTE | A::ADD;
        assert_eq!(
            after_revoke("SCHEMA", all, &["USAGE"]),
            A::OBJOPR | A::READ | A::EXECUTE | A::ADD
        );
        assert_eq!(
            after_revoke("SCHEMA", all, &["CREATEIN"]),
            A::OBJOPR | A::READ | A::EXECUTE
        );
        let seq = A::OBJOPR | CHANGE | A::OBJALTER;
        assert_eq!(after_revoke("SEQUENCE", seq, &["USAGE"]), A::OBJALTER);
        assert_eq!(
            after_revoke(
                "PROCEDURE",
                A::OBJOPR | A::EXECUTE | A::OBJMGT,
                &["EXECUTE"]
            ),
            0
        );
        assert_eq!(
            after_revoke(
                "VARIABLE",
                A::OBJOPR | A::READ | A::UPD | A::EXECUTE,
                &["READ"]
            ),
            A::OBJOPR | A::UPD | A::EXECUTE
        );
    }
}
