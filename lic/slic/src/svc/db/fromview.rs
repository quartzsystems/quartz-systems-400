// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A from-file that may be a catalog view the SQL engine computes
//! (`QSYS2/SYSTABLES`): its rows, read as the job's user, are put in a
//! scratch file in the job's `QTEMP` for the command to read, then the
//! scratch file is deleted in the same transaction. The displays name
//! the view, never the scratch file, and describe it as IBM i does an
//! SQL view: a logical file, read only.

use ::db::dsp::{DbRelations, FieldDescription, FileDescription};
use ::db::file::FileKind;
use qsname::Name;
use sql::SqlContext;
use sql::ast::ObjectName;
use store::obj::ObjectId;
use store::obj::library::Library;
use store::obj::types;
use store::txn::Txn;

use super::file_id;

/// The file a command reads.
pub struct FromFile {
    /// The file.
    pub id: ObjectId,
    /// `LIB/NAME` as the command named it, for headings.
    pub title: Option<String>,
    /// Whether it is a scratch file to delete.
    scratch: bool,
}

impl FromFile {
    /// Whether it holds a view's rows: read without pauses, so that no
    /// part of the scratch file is ever committed.
    #[must_use]
    pub fn is_view(&self) -> bool {
        self.scratch
    }

    /// The view's library and name, when it holds a view's rows.
    #[must_use]
    pub fn view(&self) -> Option<(&str, &str)> {
        self.title.as_deref().and_then(|t| t.split_once('/'))
    }

    /// Delete the scratch file, if any.
    pub fn done(self, txn: &mut Txn<'_>, ctx: &SqlContext) -> Result<(), String> {
        if self.scratch {
            ::db::file::delete_file(txn, ctx.job, self.id).map_err(|e| super::db_err(&e))?;
        }
        Ok(())
    }
}

/// The catalog view `qual` names, by library and name; `None` for a
/// name without a library or of no view.
fn view_of(qual: &str) -> Option<(String, String)> {
    // A view is named with its library: no library list holds QSYS2.
    let (lib, name) = qual.split_once('/')?;
    let (lib, name) = (lib.to_ascii_uppercase(), name.to_ascii_uppercase());
    sql::exec::catalog::is_view(&ObjectName::qualified(&lib, &name)).then_some((lib, name))
}

/// Whether `qual` names a catalog view and no file.
pub fn is_catalog_view(txn: &mut Txn<'_>, ctx: &SqlContext, qual: &str) -> bool {
    view_of(qual).is_some() && file_id(txn, ctx, qual).is_err()
}

/// The file `qual` (`LIB/NAME` or `NAME`), or the catalog view
/// `LIB/NAME` as a scratch file; a name that is neither keeps the
/// error of the file not found.
pub fn from_file(txn: &mut Txn<'_>, ctx: &SqlContext, qual: &str) -> Result<FromFile, String> {
    let missing = match file_id(txn, ctx, qual) {
        Ok(id) => {
            return Ok(FromFile {
                id,
                title: None,
                scratch: false,
            });
        }
        // Not found, the command's escape: CPF9812 as the primary.
        Err(e) if crate::cpp::leading_msgid(&e).is_none() => format!("CPF9812 {e}"),
        Err(e) => e,
    };
    let Some((lib, name)) = view_of(qual) else {
        return Err(missing);
    };
    let view = ObjectName::qualified(&lib, &name);
    let member = Name::parse(&name).map_err(|e| format!("{name}: {e}"))?;
    let qtemp = ctx.make_qtemp(txn).map_err(|e| e.to_string())?;
    let file = scratch_name(txn, qtemp, member)?;
    let id = sql::exec::catalog::asfile::materialize(txn, ctx, &view, (qtemp, file, member))
        .map_err(|e| e.to_string())?
        .ok_or(missing)?;
    Ok(FromFile {
        id,
        title: Some(format!("{lib}/{name}")),
        scratch: true,
    })
}

/// `CPF8056` for a catalog view where a command takes only a physical
/// file (`DSPPFM`), as the primary answers for `QSYS2/SYSTABLES`.
pub fn not_physical(txn: &mut Txn<'_>, ctx: &SqlContext, qual: &str) -> Result<(), String> {
    match view_of(qual) {
        Some((lib, name)) if file_id(txn, ctx, qual).is_err() => Err(format!(
            "CPF8056 File {name} in {lib} is not a physical file."
        )),
        _ => Ok(()),
    }
}

/// The name parsed, for a description's heading.
fn name(n: &str) -> Name {
    Name::parse(n).unwrap_or_else(|_| Name::parse("QSQVIEW").expect("valid"))
}

/// `DSPFD` of a view's copy as of the view: its name, an SQL view (a
/// logical file to IBM i, `QSYS2/SYSTABLES` on the primary), owned by
/// the system, neither updated nor deleted through.
pub fn as_view_fd(d: &mut FileDescription, (lib, view): (&str, &str)) {
    d.name = name(view);
    d.library = lib.to_string();
    d.kind = FileKind::Logical;
    d.owner = "QSYS".into();
    d.attr.alwupd = false;
    d.attr.alwdlt = false;
    d.based_on.clear();
    d.sql = Some(::db::dsp::fd::SqlAttrs {
        file_type: "VIEW",
        view_text: None,
        check: Some("NONE"),
        query_view: true,
    });
}

/// `DSPFFD` of a view's copy as of the view.
pub fn as_view_ffd(d: &mut FieldDescription, (lib, view): (&str, &str)) {
    d.file = name(view);
    d.library = lib.to_string();
}

/// `DSPDBR` of a view's copy as of the view: a logical file the system
/// keeps no relations of.
pub fn as_view_dbr(d: &mut DbRelations, (lib, view): (&str, &str)) {
    d.file = name(view);
    d.library = lib.to_string();
    d.kind = FileKind::Logical;
    d.based_on.clear();
    d.dependents.clear();
}

/// The view's own name in `QTEMP` when free, else `QCPYFVnnnn`.
fn scratch_name(txn: &mut Txn<'_>, qtemp: ObjectId, view: Name) -> Result<Name, String> {
    let lib = Library::load(txn, qtemp).map_err(|e| e.to_string())?;
    let candidates = std::iter::once(view)
        .chain((1..=9999).filter_map(|n| Name::parse(&format!("QCPYFV{n:04}")).ok()));
    for n in candidates {
        if lib
            .lookup(txn, types::FILE, n)
            .map_err(|e| e.to_string())?
            .is_none()
        {
            return Ok(n);
        }
    }
    Err(format!(
        "CPF9898 QTEMP has no free name for a copy of {view}."
    ))
}

#[cfg(test)]
mod tests {
    use crate::ipl::system::System;
    use crate::svc::db::cpyfprt::tests::{qtemp_files, system};
    use crate::svc::db::{Params, files};

    /// A display command's text; no scratch file is left behind.
    fn shown(
        system: &mut System,
        f: fn(&mut System, &Params) -> Result<String, String>,
        line: &str,
    ) -> String {
        let out = f(system, &Params::parse(line)).unwrap();
        assert_eq!(qtemp_files(system), Vec::<String>::new());
        assert!(!out.contains("QTEMP") && !out.contains("QCPYFV"), "{out}");
        out
    }

    /// A line `label . . : value`'s value.
    fn value<'a>(out: &'a str, label: &str) -> &'a str {
        out.lines()
            .find(|l| l.trim_start().starts_with(label) && l.contains(": "))
            .and_then(|l| l.rsplit_once(": "))
            .map_or("", |(_, v)| v.trim())
    }

    #[test]
    fn dspfd_describes_a_catalog_view_as_an_sql_view() {
        let mut system = system();
        let out = shown(&mut system, files::dspfd, "dspfd QSYS2/SYSTABLES");
        assert_eq!(value(&out, "File"), "SYSTABLES", "{out}");
        assert_eq!(value(&out, "Library"), "QSYS2", "{out}");
        assert_eq!(value(&out, "Type of file"), "LF", "{out}");
        assert_eq!(value(&out, "Members"), "1", "{out}");
        assert!(out.contains("VIEW"), "{out}");
        assert!(
            out.lines()
                .any(|l| l.contains("ALWUPD") && l.trim_end().ends_with("*NO")),
            "{out}"
        );
        assert!(out.contains("Format SYSTABLES"), "{out}");
    }

    #[test]
    fn dspffd_names_the_view_and_its_format() {
        let mut system = system();
        let out = shown(&mut system, files::dspffd, "dspffd QSYS2/SYSTABLES");
        assert_eq!(value(&out, "File"), "SYSTABLES", "{out}");
        assert_eq!(value(&out, "Library"), "QSYS2", "{out}");
        assert_eq!(value(&out, "Record format"), "SYSTABLES", "{out}");
    }

    #[test]
    fn dspdbr_shows_the_view_without_relations() {
        let mut system = system();
        let out = shown(&mut system, files::dspdbr, "dspdbr QSYS2/SYSTABLES");
        assert_eq!(value(&out, "File"), "SYSTABLES", "{out}");
        assert_eq!(value(&out, "Library"), "QSYS2", "{out}");
        assert_eq!(value(&out, "Based-on files"), "0", "{out}");
    }

    #[test]
    fn dsppfm_of_a_catalog_view_is_cpf8056() {
        let mut system = system();
        let e = files::dsppfm(&mut system, &Params::parse("dsppfm QSYS2/SYSTABLES")).unwrap_err();
        assert!(e.starts_with("CPF8056 "), "{e}");
        assert!(e.contains("SYSTABLES") && e.contains("QSYS2"), "{e}");
        // A file is still read.
        let out = files::dsppfm(&mut system, &Params::parse("dsppfm QGPL/T")).unwrap();
        assert!(out.contains("ABC"), "{out}");
    }
}
