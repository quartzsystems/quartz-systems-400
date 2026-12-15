// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Installing the command set into `QSYS`: every definition compiled
//! and created as a `*CMD` with its processing program; a command
//! whose stored source differs from the shipped one is replaced, so an
//! upgraded system takes new definitions at its first IPL.

use cmd::def::Qual;
use cmd::payload::CmdObject;
use cmd::store::{Ctx, crtcmd, crtprxcmd, load};
use qsname::Name;
use store::Txn;
use store::obj::library::Library;
use store::obj::{CreateParams, ObjectId, ops, types};

use crate::inventory;

/// The product libraries commands are shipped in, with their text.
pub const PRODUCT_LIBRARIES: &[(&str, &str)] = &[("QDNS", "Domain Name System tools")];

/// What installing did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Installed {
    /// Commands created.
    pub created: Vec<String>,
    /// Commands replaced with a newer definition.
    pub replaced: Vec<String>,
    /// Definitions that did not compile, with their first diagnostic.
    pub failed: Vec<(String, String)>,
}

/// Compile one shipped definition into its object.
pub fn object(name: &str, now: u64) -> Result<CmdObject, Vec<cmd::Diag>> {
    let source = crate::defs::source(name).ok_or_default()?;
    let mut def = cmd::source::compile(name, source)?;
    let e = inventory::entry(name).expect("every definition is in the inventory");
    def.cpp = Qual::new(&e.cpp, &e.lib);
    def.alwlmtusr = e.alwlmtusr;
    if def.text.is_empty() {
        def.text.clone_from(&def.prompt);
    }
    Ok(CmdObject::new(def, source.to_string(), now))
}

trait OkOrDefault<T> {
    fn ok_or_default(self) -> Result<T, Vec<cmd::Diag>>;
}

impl<T> OkOrDefault<T> for Option<T> {
    fn ok_or_default(self) -> Result<T, Vec<cmd::Diag>> {
        self.ok_or_else(|| vec![cmd::Diag::new("CPD0030")])
    }
}

/// Install every command into `QSYS`, and those of a product library
/// into it with a proxy in `QSYS`.
pub fn install(txn: &mut Txn<'_>, ctx: &Ctx, qsys: ObjectId) -> cmd::Result<Installed> {
    let mut done = Installed::default();
    for (name, source) in crate::defs::DEFS {
        let n = Name::parse(name).map_err(|e| cmd::CmdError::detail("CPD0078", e.to_string()))?;
        let lib_name = inventory::entry(name).map_or("QSYS", |e| e.lib.as_str());
        let home = if lib_name == "QSYS" {
            qsys
        } else {
            product_library(txn, ctx, qsys, lib_name)?
        };
        let lib = Library::load(txn, home)?;
        let existing = lib.lookup(txn, types::CMD, n)?;
        let same = existing.is_some_and(|id| load(txn, id).is_ok_and(|o| o.source == *source));
        if same {
            if let Some(id) = existing {
                public(txn, id, name)?;
            }
        } else {
            let o = match object(name, ctx.now) {
                Ok(o) => o,
                Err(diags) => {
                    let first = diags
                        .first()
                        .map(|d| format!("{} {}", d.msgid, d.detail))
                        .unwrap_or_default();
                    done.failed.push(((*name).to_string(), first));
                    continue;
                }
            };
            crtcmd(txn, ctx, home, n, &o, existing.is_some(), true)?;
            if let Some(id) = lib.lookup(txn, types::CMD, n)? {
                public(txn, id, name)?;
            }
            if existing.is_some() {
                done.replaced.push((*name).to_string());
            } else {
                done.created.push((*name).to_string());
            }
        }
        if home != qsys {
            proxy(txn, ctx, qsys, n, Qual::new(name, lib_name))?;
        }
    }
    Ok(done)
}

/// A product library the commands go in, made when it is missing.
fn product_library(
    txn: &mut Txn<'_>,
    ctx: &Ctx,
    qsys: ObjectId,
    name: &str,
) -> cmd::Result<ObjectId> {
    let n = Name::parse(name).map_err(|e| cmd::CmdError::detail("CPD0078", e.to_string()))?;
    if let Some(id) = Library::load(txn, qsys)?.lookup(txn, types::LIB, n)? {
        return Ok(id);
    }
    let text = PRODUCT_LIBRARIES
        .iter()
        .find(|(l, _)| *l == name)
        .map_or("", |(_, t)| *t);
    Ok(ops::create(
        txn,
        &CreateParams {
            library: qsys,
            name: n,
            type_code: types::LIB,
            attribute: String::new(),
            text: text.into(),
            owner: "QSYS".into(),
            system: ctx.system.clone(),
            now: ctx.now,
            by_system: true,
        },
    )?)
}

/// The proxy in `QSYS` for a command in a product library: made, or
/// put back when something else has the name.
fn proxy(txn: &mut Txn<'_>, ctx: &Ctx, qsys: ObjectId, n: Name, target: Qual) -> cmd::Result<()> {
    let found = Library::load(txn, qsys)?.lookup(txn, types::CMD, n)?;
    if let Some(id) = found
        && load(txn, id).is_ok_and(|o| o.proxy.as_ref() == Some(&target))
    {
        return Ok(());
    }
    let text = object(&target.name, ctx.now).map_or_else(|_| String::new(), |o| o.def.text);
    crtprxcmd(txn, ctx, qsys, n, target, &text, found.is_some())?;
    Ok(())
}

/// `*PUBLIC *EXCLUDE` on the commands the inventory ships that way.
fn public(txn: &mut Txn<'_>, id: ObjectId, name: &str) -> cmd::Result<()> {
    if !inventory::entry(name).is_some_and(|e| e.exclude) {
        return Ok(());
    }
    let (page, mut h) = store::obj::ops::read_header(txn, id)?;
    if h.public_authority != store::obj::Authority::EXCLUDE {
        h.public_authority = store::obj::Authority::EXCLUDE;
        store::obj::ops::write_header(txn, page, &h)?;
    }
    Ok(())
}
