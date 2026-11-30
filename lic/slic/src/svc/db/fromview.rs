// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A from-file that may be a catalog view the SQL engine computes
//! (`QSYS2/SYSTABLES`): its rows, read as the job's user, are put in a
//! scratch file in the job's `QTEMP` for the command to read, then the
//! scratch file is deleted in the same transaction.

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

    /// Delete the scratch file, if any.
    pub fn done(self, txn: &mut Txn<'_>, ctx: &SqlContext) -> Result<(), String> {
        if self.scratch {
            ::db::file::delete_file(txn, ctx.job, self.id).map_err(|e| super::db_err(&e))?;
        }
        Ok(())
    }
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
    // A view is named with its library: no library list holds QSYS2.
    let Some((lib, name)) = qual.split_once('/') else {
        return Err(missing);
    };
    let (lib, name) = (lib.to_ascii_uppercase(), name.to_ascii_uppercase());
    let view = ObjectName::qualified(&lib, &name);
    if !sql::exec::catalog::is_view(&view) {
        return Err(missing);
    }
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
