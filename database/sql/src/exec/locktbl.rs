// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `LOCK TABLE`: the job's lock on the table's file, as `ALCOBJ` takes
//! it (`IN SHARE MODE` `*SHRNUP`, `IN EXCLUSIVE MODE ALLOW READ`
//! `*EXCLRD`, `IN EXCLUSIVE MODE` `*EXCL`), held until the unit of work
//! ends with `COMMIT` or `ROLLBACK` without `HOLD`, or the job does. A
//! view, an index or a catalog view is `SQL0156`, as on the primary
//! (`tools/conformance/sql/cases/integrity/LOCKTBL`).

use db::file::FileKind;
use store::obj::lock::LockState;
use store::txn::Txn;

use super::{SqlContext, alias, catalog, view};
use crate::ast::{LockMode, ObjectName};
use crate::error::{Result, SqlError};

fn not_table(name: &ObjectName) -> SqlError {
    SqlError::Coded {
        code: -156,
        state: "42809",
        what: format!("{name} is not a table"),
    }
}

/// `LOCK TABLE name IN mode MODE`.
pub fn lock(
    txn: &mut Txn<'_>,
    ctx: &mut SqlContext,
    name: &ObjectName,
    mode: LockMode,
) -> Result<()> {
    if catalog::is_view(name) {
        return Err(not_table(name));
    }
    let mut id = ctx.resolve_file(txn, name)?;
    // An alias locks the table it names.
    if let Some(def) = db::file::alias_of(txn, id)? {
        id = ctx.resolve_file(txn, &alias::target(&def))?;
    }
    let desc = db::file::describe(txn, id)?;
    if desc.attr.kind == FileKind::Logical || view::is_view(txn, id) {
        return Err(not_table(name));
    }
    db::auth::check(txn, "file.lock", id)?;
    let state = match mode {
        LockMode::Share => LockState::SharedNoUpdate,
        LockMode::ExclusiveAllowRead => LockState::ExclusiveRead,
        LockMode::Exclusive => LockState::Exclusive,
    };
    db::odp::allocate(txn, ctx.job, id, state, &desc.name().to_string())?;
    ctx.table_locks.push((id, state));
    Ok(())
}

impl SqlContext {
    /// The unit of work ended: the `LOCK TABLE` locks go.
    pub(crate) fn release_table_locks(&mut self, txn: &mut Txn<'_>) {
        for (id, state) in self.table_locks.drain(..) {
            txn.store().locks_mut().unlock(self.job, id, state);
        }
    }
}
