// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SQL on the console: a line mode standing in for STRSQL, and the
//! statement-file runner.

use std::cell::{RefCell, RefMut};
use std::fmt::Write as _;

use qsname::Name;
use sql::ast::Naming;
use sql::{CommitOpt, Outcome, Prepared, RunOpts, SqlContext, parse_all, runsqlstm};
use store::Store;
use store::txn::Txn;

use super::{Mode, Params, db};
use crate::ipl::system::System;

/// `sql` enters SQL mode; `sql STATEMENT;` runs it at once.
pub fn sql(system: &mut System, line: &str) -> String {
    let text = line.trim_start().strip_prefix("sql").unwrap_or("").trim();
    if text.is_empty() {
        system.svc.mode = Mode::Sql {
            buffer: String::new(),
        };
        return "SQL mode: end each statement with ';', type quit to leave.\n".to_string();
    }
    if text.ends_with(';') {
        return run_text(system, text);
    }
    system.svc.mode = Mode::Sql {
        buffer: format!("{text}\n"),
    };
    String::new()
}

/// Run every statement of `text`, each in its own transaction, and
/// show rows, counts and the SQLCA of anything that is not plain success.
pub fn run_text(system: &mut System, text: &str) -> String {
    let (store, ctx) = match db(system) {
        Ok(x) => x,
        Err(e) => return format!("{e}\n"),
    };
    let cell = RefCell::new(store);
    let get = || RefMut::map(cell.borrow_mut(), |s| &mut **s);
    run_text_on(&get, ctx, text)
}

/// [`run_text`] over the store `get` borrows (the system's own, or the
/// lent one for a statement taking turns).
pub fn run_text_on<'a>(
    get: &'a dyn Fn() -> RefMut<'a, Store>,
    ctx: &mut SqlContext,
    text: &str,
) -> String {
    let naming = ctx.naming;
    let statements = match parse_all(text, naming) {
        Ok(s) => s,
        Err(e) => return format!("{} {e}\n", e.msgid()),
    };
    let mut out = String::new();
    for st in statements {
        let p = Prepared {
            statement: st,
            naming,
        };
        let mut txn = match Txn::lent(Box::new(get)) {
            Ok(t) => t,
            Err(e) => return format!("{e}\n"),
        };
        let (ca, outcome) = p.run(&mut txn, ctx, &[]);
        if ca.is_error() {
            txn.abort();
            let _ = writeln!(out, "{}", ca.line());
            continue;
        }
        if let Err(e) = txn.commit() {
            let _ = writeln!(out, "commit failed: {e}");
            continue;
        }
        match outcome {
            Some(Outcome::Rows(rs)) => {
                out.push_str(&rs.render());
                let _ = writeln!(out, "{} row(s)", rs.rows.len());
            }
            Some(Outcome::Count(n)) => {
                let _ = writeln!(out, "{n} row(s) affected");
            }
            Some(Outcome::Done) | None => {
                out.push_str("OK\n");
            }
        }
    }
    out
}

/// The statements a console line completes, as [`super::intercept`] or
/// [`sql`] would run them: `sql STATEMENT;`, or in SQL mode the buffer
/// with a line ending in `;`. `None` for any other line.
pub fn completes(state: &super::State, line: &str) -> Option<String> {
    match &state.mode {
        Mode::Normal => {
            if line.split_whitespace().next()? != "sql" {
                return None;
            }
            let text = line.trim_start().strip_prefix("sql")?.trim();
            text.ends_with(';').then(|| text.to_string())
        }
        Mode::Sql { buffer } => {
            let word = line.trim().to_ascii_lowercase();
            if word == "quit" || word == "exit" {
                return None;
            }
            let all = format!("{buffer}{line}\n");
            all.trim_end().ends_with(';').then_some(all)
        }
        _ => None,
    }
}

/// `opnqryf FILE(LIB/F) [QRYSLT('...') KEYFLD((F1) (F2 *DESCEND)) OPTION(*INP|*OUT|*UPD|*ALL)]`.
pub fn opnqryf(system: &mut System, p: &Params) -> Result<String, String> {
    use sql::exec::opnqryf::{OpnQryF, keyfld, opnqryf as open};
    let file = p.pos_or(0, "FILE")?.to_ascii_uppercase();
    let (lib, name) = file.split_once('/').unwrap_or(("", file.as_str()));
    let usage = match p.upper("OPTION").as_deref() {
        None | Some("*INP") => db::odp::Usage::INPUT,
        Some("*OUT") => db::odp::Usage::OUTPUT,
        Some("*UPD") => db::odp::Usage::UPDATE,
        Some("*ALL") => db::odp::Usage::ALL,
        Some(x) => return Err(format!("CPD0084 OPTION({x}) is not valid")),
    };
    let q = OpnQryF {
        file: sql::ast::ObjectName {
            schema: (!lib.is_empty()).then(|| sql::ast::Ident::new(lib)),
            name: sql::ast::Ident::new(name),
        },
        qryslt: p.text("QRYSLT"),
        keyfld: p.kw("KEYFLD").map(keyfld).unwrap_or_default(),
        usage,
    };
    let (store, ctx) = db(system)?;
    super::with_txn(store, |txn| {
        let n = open(txn, ctx, &q).map_err(|e| e.to_string())?;
        Ok(format!("File {file} opened with {n} record(s) selected."))
    })
}

/// `clof FILE(F)`.
pub fn clof(system: &mut System, p: &Params) -> Result<String, String> {
    let file = p.pos_or(0, "FILE")?.to_ascii_uppercase();
    let name = file.rsplit('/').next().unwrap_or(&file);
    let obj = sql::ast::ObjectName {
        schema: None,
        name: sql::ast::Ident::new(name),
    };
    let (store, ctx) = db(system)?;
    super::with_txn(store, |txn| {
        let n = sql::exec::opnqryf::clof(txn, ctx, &obj).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err(format!("CPF4520 file {file} is not open"));
        }
        Ok(format!("File {file} closed."))
    })
}

/// `sqlrun NAME|PATH [COMMIT(*CHG|*CS|*ALL) ERRLVL(n) NAMING(*SQL) DFTRDBCOL(LIB)]`.
pub fn sqlrun(system: &mut System, p: &Params) -> Result<String, String> {
    let name = p.pos_or(0, "SRCSTMF")?;
    // A path is a stream file in the IFS; a bare name an xfer buffer.
    let text = if name.contains('/') {
        crate::cpp::stmf::read_as_job(system, &name)?
    } else {
        system.svc.xfer.get(&name).cloned().ok_or_else(|| {
            format!("{name}: no such buffer or stream file; xfer put it or give a path")
        })?
    };
    let opts = RunOpts {
        commit: match p.upper("COMMIT").as_deref() {
            None | Some("*NONE") => CommitOpt::None,
            Some("*CHG") => CommitOpt::Chg,
            Some("*CS") => CommitOpt::Cs,
            Some("*ALL") => CommitOpt::All,
            Some(x) => return Err(format!("COMMIT({x}) is not *NONE, *CHG, *CS or *ALL")),
        },
        naming: match p.upper("NAMING").as_deref() {
            None => super::naming(system),
            Some("*SYS") => Naming::Sys,
            Some("*SQL") => Naming::Sql,
            Some(x) => return Err(format!("NAMING({x}) is not *SYS or *SQL")),
        },
        errlvl: p.num("ERRLVL")?.unwrap_or(10),
        dftrdbcol: p.kw("DFTRDBCOL").map(str::to_string),
        show_rows: 20,
        command: false,
        settings: sql::options::Settings::default(),
    };
    let (store, ctx) = db(system)?;
    let report = runsqlstm(store, ctx, &text, &opts).map_err(|e| e.to_string())?;
    Ok(format!(
        "{}{} statement(s), {} error(s), severity {}",
        report.listing, report.statements, report.errors, report.severity
    ))
}

/// `naming *SYS|*SQL`.
pub fn naming(system: &mut System, args: &[&str]) -> Result<String, String> {
    let (_, ctx) = db(system)?;
    match args {
        [] => Ok(format!("Naming is {:?}", ctx.naming).to_ascii_uppercase()),
        [m] if m.eq_ignore_ascii_case("*SYS") => {
            ctx.naming = Naming::Sys;
            Ok("Naming *SYS: LIB/FILE, the library list.".into())
        }
        [m] if m.eq_ignore_ascii_case("*SQL") => {
            ctx.naming = Naming::Sql;
            Ok("Naming *SQL: SCHEMA.TABLE, the current schema.".into())
        }
        _ => Err("Usage: naming *SYS|*SQL".into()),
    }
}

/// `curlib LIB`: the current library, also the default schema (as `SET SCHEMA`).
pub fn curlib(system: &mut System, args: &[&str]) -> Result<String, String> {
    let [lib] = args else {
        return Err("Usage: curlib LIB".into());
    };
    let name = Name::parse(lib).map_err(|e| format!("{lib}: {e}"))?;
    let (store, ctx) = db(system)?;
    let mut txn = store.begin().map_err(|e| e.to_string())?;
    let found = store::obj::ops::find_library(&mut txn, ctx.qsys, name).map_err(|e| e.to_string());
    txn.abort();
    found?;
    ctx.current_schema = Some(name);
    // The job's current library: CHGCURLIB.
    super::super::work::set_curlib(system, Some(name.to_string()))?;
    Ok(format!(
        "Current library {name}; it heads the user part of the library list."
    ))
}
