// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A dynamic compound statement (`BEGIN ... END` on its own): as IBM i
//! does, its body becomes a temporary program, `QTEMP/QCMPDnnnnn`, that
//! the requester calls as it calls an SQL procedure with no parameters.
//! Its statements run under the caller's commitment control. A program
//! that has returned is deleted when the next compound statement runs.

use qsname::Name;
use store::obj::library::Library;
use store::obj::{JobHandle, ops, types};
use store::txn::Txn;

use super::create::{Cat, make_program};
use super::{CallPlan, CallStyle};
use crate::ast::PlStmt;
use crate::error::{Result, SqlError};
use crate::exec::{Outcome, SqlContext, lock_level};
use crate::pl::{self, Role, Signature};

/// The prefix of a compound statement's program name.
const PREFIX: &str = "QCMPD";

/// Run a dynamic compound statement: compile it, then plan its call.
///
/// # Errors
/// The interface cannot make calls (`SQL0084`), the compiler's errors.
pub fn run(txn: &mut Txn<'_>, ctx: &mut SqlContext, body: &PlStmt) -> Result<Outcome> {
    if !ctx.routine.can_call {
        // BLOCKED(rel): this interface runs statements in the database
        // only; a compound statement runs as a program in the job.
        return Err(SqlError::Unsupported {
            what: "a compound statement from this interface: it cannot run the program".into(),
        });
    }
    let qtemp = ctx.make_qtemp(txn)?;
    let lib = Library::load(txn, qtemp)?;
    for p in ctx.qtemp.take_returned() {
        if let Ok(n) = Name::parse(&p)
            && let Some(id) = lib.lookup(txn, types::PGM, n)?
        {
            ops::delete(txn, JobHandle(0), id)?;
        }
    }
    let lib = Library::load(txn, qtemp)?;
    let name = loop {
        let n = ctx.qtemp.next_compound();
        let name = Name::parse(&format!("{PREFIX}{n:05}")).expect("a system name");
        if lib.lookup(txn, types::PGM, name)?.is_none() {
            break name;
        }
    };
    let commit = if ctx.no_commit || ctx.isolation == Some(crate::ast::Isolation::Nc) {
        None
    } else {
        match ctx.session.commit_def() {
            Some(d) => Some(d.borrow().lcklvl()),
            None => ctx.isolation.and_then(lock_level),
        }
    };
    let sig = Signature {
        program: name.to_string(),
        routine: name.to_string(),
        parms: Vec::new(),
        role: Role::Procedure,
        naming: ctx.naming,
        commit,
        groups: Vec::new(),
    };
    let mut cat = Cat {
        txn: &mut *txn,
        ctx: &mut *ctx,
        deps: Vec::new(),
    };
    let qir = pl::compile(&sig, body, &mut cat)?;
    make_program(txn, ctx, qtemp, name, &qir, "SQL compound statement")?;
    ctx.routine.pending = Some(Box::new(CallPlan {
        program: name.to_string(),
        library: crate::exec::qtemp::QTEMP.into(),
        style: CallStyle::SqlRoutine,
        routine: format!("{}.{name}", crate::exec::qtemp::QTEMP),
        specific: name.to_string(),
        seq: crate::exec::cursor::current_seq(),
        ..CallPlan::default()
    }));
    Ok(Outcome::Done)
}

/// A call returned: when it was a compound statement's program, it is
/// deleted at the next compound statement.
pub fn returned(ctx: &SqlContext, routine: &str) {
    if let Some(p) = routine
        .strip_prefix(crate::exec::qtemp::QTEMP)
        .and_then(|r| r.strip_prefix('.'))
        .filter(|p| p.starts_with(PREFIX))
    {
        ctx.qtemp.compound_returned(p);
    }
}
