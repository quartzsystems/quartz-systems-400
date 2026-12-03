// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The SQL precompiler behind `CRTSQLRPGI`. Each `EXEC SQL` statement
//! of a member is read for its kind, its host variables and the text
//! the SQL engine runs (input host variables as `?`, `INTO` lists
//! taken out), checked (syntax, host variables, tables) and handed to
//! the RPG compiler as a [`Stmt`]: the compiler resolves the host
//! variables against its symbols and calls the runtime with the
//! statement's [`sql::embed::Desc`]. `SET OPTION`, `WHENEVER`,
//! `DECLARE CURSOR` and `INCLUDE` act at compile time.
//!
//! The precompiler runs inside the compiler rather than writing a
//! second source member: the compiler already knows every host
//! variable's type, the source keeps its own line numbers, and the
//! listing numbers the lines IBM's generated source would add
//! ([`lines`]) so diagnostics land where the oracle puts them.

#![deny(missing_docs)]
#![allow(
    clippy::too_many_lines,
    clippy::struct_excessive_bools,
    clippy::many_single_char_names
)]

pub mod lines;
pub mod listing;
pub mod msgs;
pub mod scan;
pub mod setopt;
mod stmt;

use std::collections::HashMap;

pub use sql::embed::{Desc, Op};

/// One `EXEC SQL` statement of the source.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source {
    /// The line it starts on.
    pub line: u32,
    /// The text after `EXEC SQL`, one `\n` per line break.
    pub text: String,
    /// The scope: 0 for the main source, a procedure's otherwise.
    pub scope: usize,
}

/// What the compiler knows of a host variable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostInfo {
    /// Subfields, for a structure; 0 for a scalar.
    pub fields: u32,
    /// Elements, for an array; 0 otherwise.
    pub dim: u32,
    /// An `SQLTYPE` host variable: 1 a LOB, 2 a locator, 3 a file
    /// reference, the kind of data above (`rpgc::sql::sqltype_kind`); 0
    /// for any other.
    pub sqltype: i64,
}

/// The compiler's side of a precompile.
pub trait Env {
    /// A host variable (`NAME` or `DS.SUB`) in a scope.
    fn host(&self, scope: usize, name: &str) -> Option<HostInfo>;
    /// Whether a table can be found (`schema` none: the library list).
    fn table(&mut self, schema: Option<&str>, name: &str) -> bool;
}

/// The command's SQL options and those `SET OPTION` gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// `COMMIT`.
    pub commit: String,
    /// `NAMING`: `*SYS` or `*SQL`.
    pub naming: String,
    /// `DATFMT`.
    pub datfmt: String,
    /// `DATSEP`.
    pub datsep: String,
    /// `TIMFMT`.
    pub timfmt: String,
    /// `TIMSEP`.
    pub timsep: String,
    /// `CLOSQLCSR`.
    pub closqlcsr: String,
    /// `GENLVL`.
    pub genlvl: u8,
    /// `DECMPT`: `*PERIOD`, `*COMMA`, `*SYSVAL`, `*JOB`.
    pub decmpt: String,
    /// What `*SYSVAL` and `*JOB` of `DECMPT` mean at this precompile:
    /// the system's and the job's decimal format take a comma.
    pub comma_sysval: bool,
    /// The job's, for `DECMPT(*JOB)`.
    pub comma_job: bool,
    /// `USRPRF`: `*NAMING`, `*OWNER`, `*USER`.
    pub usrprf: String,
    /// `DYNUSRPRF`: `*USER`, `*OWNER`.
    pub dynusrprf: String,
    /// `DFTRDBCOL`: `*NONE` or a schema.
    pub dftrdbcol: String,
    /// `DYNDFTCOL`: `*NO`, `*YES`.
    pub dyndftcol: String,
    /// `SQLPATH`: `*NAMING`, `*LIBL` or schema names.
    pub sqlpath: String,
    /// `DECRESULT` as written.
    pub decresult: String,
    /// `DECFLTRND`.
    pub decfltrnd: String,
    /// `EXTIND`: `*NO`, `*YES`.
    pub extind: String,
    /// Other options, as given.
    pub other: Vec<(String, String)>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            commit: "*CHG".into(),
            naming: "*SYS".into(),
            datfmt: "*JOB".into(),
            datsep: "*JOB".into(),
            timfmt: "*HMS".into(),
            timsep: "*JOB".into(),
            closqlcsr: "*ENDACTGRP".into(),
            genlvl: 10,
            decmpt: "*JOB".into(),
            comma_sysval: false,
            comma_job: false,
            usrprf: "*NAMING".into(),
            dynusrprf: "*USER".into(),
            dftrdbcol: "*NONE".into(),
            dyndftcol: "*NO".into(),
            sqlpath: "*NAMING".into(),
            decresult: "(31 31 0)".into(),
            decfltrnd: "*HALFEVEN".into(),
            extind: "*NO".into(),
            other: Vec::new(),
        }
    }
}

impl Options {
    /// `*SQL` naming.
    #[must_use]
    pub fn sql_naming(&self) -> bool {
        self.naming == "*SQL"
    }

    /// Whether the program adopts its owner (`USRPRF(*OWNER)`, or
    /// `*NAMING` under `*SQL` naming).
    #[must_use]
    pub fn owner(&self) -> bool {
        match self.usrprf.as_str() {
            "*OWNER" => true,
            "*NAMING" => self.sql_naming(),
            _ => false,
        }
    }

    /// Whether numbers in the statements take a decimal comma.
    #[must_use]
    pub fn comma(&self) -> bool {
        match self.decmpt.as_str() {
            "*COMMA" => true,
            "*SYSVAL" => self.comma_sysval,
            "*JOB" => self.comma_job,
            _ => false,
        }
    }

    /// The options each statement carries into the run.
    #[must_use]
    pub fn settings(&self) -> sql::options::Settings {
        // A separator as written: `'/'`, `/`, a blank.
        let unquote = |s: &str| {
            let t = s.trim_matches('\'');
            if !t.is_empty() && t.trim().is_empty() {
                " ".to_string()
            } else {
                t.trim().to_string()
            }
        };
        let path = match self
            .sqlpath
            .trim()
            .trim_matches('\'')
            .to_ascii_uppercase()
            .as_str()
        {
            // *NAMING: the library list, or the system path and the
            // user under *SQL naming: the engine's own default.
            "*NAMING" | "" => None,
            "*LIBL" => Some("*LIBL".to_string()),
            p => Some(
                p.trim_matches(|c| c == '(' || c == ')')
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter(|n| !n.is_empty())
                    .map(|n| match n.to_ascii_uppercase().as_str() {
                        "*LIBL" => "*LIBL".to_string(),
                        u => format!("\"{}\"", u.trim_matches('"')),
                    })
                    .collect::<Vec<_>>()
                    .join(","),
            ),
        };
        sql::options::Settings {
            datfmt: self.datfmt.to_ascii_uppercase(),
            datsep: unquote(&self.datsep),
            timfmt: self.timfmt.to_ascii_uppercase(),
            timsep: unquote(&self.timsep),
            comma: self.comma(),
            dftrdbcol: Some(self.dftrdbcol.to_ascii_uppercase())
                .filter(|c| c != "*NONE" && !c.is_empty()),
            dyndftcol: self.dyndftcol.eq_ignore_ascii_case("*YES"),
            dynusrprf_owner: self.owner() && self.dynusrprf.eq_ignore_ascii_case("*OWNER"),
            path,
            decresult: sql::options::decresult(&self.decresult)
                .filter(|d| *d != sql::options::DecResult::default()),
            decfltrnd: sql::options::rounding(&self.decfltrnd),
            extind: self.extind.eq_ignore_ascii_case("*YES"),
            systime_no: self
                .other
                .iter()
                .any(|(k, v)| k == "SYSTIME" && v.eq_ignore_ascii_case("*NO")),
            ..sql::options::Settings::default()
        }
    }
}

/// A host variable a statement uses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostRef {
    /// The variable, upper case (`NAME`, `DS.SUB`).
    pub name: String,
    /// Its indicator variable.
    pub ind: Option<String>,
    /// The line it is on.
    pub line: u32,
}

/// `FOR n ROWS`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rows {
    /// A number.
    Lit(i64),
    /// A host variable.
    Host(HostRef),
}

/// The `WHENEVER` actions in effect at a statement: the label to go
/// to, none for `CONTINUE`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Whenever {
    /// `SQLERROR`.
    pub error: Option<String>,
    /// `SQLWARNING`.
    pub warning: Option<String>,
    /// `NOT FOUND`.
    pub not_found: Option<String>,
}

/// A statement, precompiled.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stmt {
    /// Its first line.
    pub line: u32,
    /// Its last line.
    pub last_line: u32,
    /// The scope it is in.
    pub scope: usize,
    /// The statement's verb as the listing shows it (`SELECT`, `FETCH`).
    pub verb: String,
    /// What the runtime runs.
    pub desc: Desc,
    /// Input host variables, in order.
    pub inputs: Vec<HostRef>,
    /// Output host variables, in order.
    pub outputs: Vec<HostRef>,
    /// `FOR n ROWS`.
    pub rows: Option<Rows>,
    /// The SQLDA of `DESCRIBE`, `PREPARE ... INTO` and `USING
    /// DESCRIPTOR`.
    pub da: Option<HostRef>,
    /// `WHENEVER` in effect after it runs.
    pub whenever: Whenever,
    /// IBM's generated source declares a structure for it.
    pub ds: bool,
    /// Input host variables and indicators, structures counted by
    /// their subfields.
    pub n_in: u32,
    /// Output host variables and indicators, counted the same way.
    pub n_out: u32,
}

/// A precompile diagnostic.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Diag {
    /// The source line (record).
    pub line: u32,
    /// `SQLnnnn`.
    pub msgid: &'static str,
    /// Severity.
    pub sev: u8,
    /// The message values.
    pub args: Vec<String>,
}

/// What a precompile produced.
#[derive(Clone, Debug, Default)]
pub struct Precompiled {
    /// Every statement, in source order.
    pub stmts: Vec<Stmt>,
    /// The diagnostics, by line.
    pub diags: Vec<Diag>,
    /// The options in force.
    pub options: Options,
    /// The highest severity.
    pub max_severity: u8,
    /// Whether the compile goes on.
    pub ok: bool,
    /// Every statement as written, with its line, for `PRTSQLINF`.
    pub texts: Vec<(u32, String)>,
}

/// A declared cursor.
#[derive(Clone, Debug, Default)]
pub(crate) struct Cursor {
    pub text: String,
    pub inputs: Vec<HostRef>,
    pub hold: bool,
    pub scroll: bool,
    pub sensitive: bool,
    pub stmt: String,
    /// `WITH RETURN [TO CALLER|TO CLIENT]`: a procedure's result set.
    pub returns: Option<sql::ast::ReturnTo>,
}

/// Precompile a member's statements.
pub fn precompile(srcs: &[Source], env: &mut dyn Env, opts: &Options) -> Precompiled {
    let mut st = stmt::State {
        env,
        opts: opts.clone(),
        cursors: HashMap::new(),
        whenever: Whenever::default(),
        diags: Vec::new(),
        first: true,
    };
    let mut stmts = Vec::new();
    for s in srcs {
        if let Some(mut x) = st.statement(s) {
            // DECMPT(*COMMA): the engine reads numbers with a point.
            if x.desc.opts.comma
                && let Ok(t) = sql::lex::decimal_comma(&x.desc.text)
            {
                x.desc.text = t;
            }
            x.n_in = count(st.env, x.scope, &x.inputs);
            x.n_out = count(st.env, x.scope, &x.outputs);
            x.desc.locs = locators(st.env, &x);
            stmts.push(x);
        }
        // SET OPTION statements may follow one another at the start.
        let words: Vec<String> = s
            .text
            .split_whitespace()
            .take(2)
            .map(str::to_ascii_uppercase)
            .collect();
        if words != ["SET", "OPTION"] {
            st.first = false;
        }
    }
    let mut diags = std::mem::take(&mut st.diags);
    // SET OPTION's messages come in IBM's order of the options.
    diags.sort_by(|a, b| {
        let rank = |d: &Diag| {
            if d.msgid == "SQL5066" {
                d.args.first().map_or(0, |n| setopt::rank(n))
            } else {
                0
            }
        };
        (a.line, a.msgid, a.sev, rank(a), &a.args).cmp(&(b.line, b.msgid, b.sev, rank(b), &b.args))
    });
    diags.dedup();
    let max_severity = diags.iter().map(|d| d.sev).max().unwrap_or(0);
    Precompiled {
        stmts,
        texts: srcs.iter().map(|s| (s.line, s.text.clone())).collect(),
        diags,
        ok: max_severity <= st.opts.genlvl,
        options: st.opts,
        max_severity,
    }
}

/// Host variables as IBM's generated structure holds them: one field
/// per scalar, per subfield of a structure, per indicator.
fn count(env: &dyn Env, scope: usize, hosts: &[HostRef]) -> u32 {
    hosts
        .iter()
        .map(|h| {
            let v = env.host(scope, &h.name).map_or(1, |i| i.fields.max(1));
            let i = h
                .ind
                .as_ref()
                .map_or(0, |n| env.host(scope, n).map_or(1, |i| i.dim.max(1)));
            v + i
        })
        .sum()
}

/// The inputs and outputs of a statement that are LOB locators, by
/// their position among the values (a structure's subfields one each).
fn locators(env: &dyn Env, s: &Stmt) -> String {
    // FREE and HOLD LOCATOR take the handles themselves.
    if s.desc.op == Op::Exec && matches!(s.verb.as_str(), "FREE" | "HOLD") {
        return String::new();
    }
    let mut out = Vec::new();
    for (kind, hosts) in [('I', &s.inputs), ('O', &s.outputs)] {
        let mut at = 0;
        for h in hosts {
            let info = env.host(s.scope, &h.name).unwrap_or_default();
            if info.sqltype & 0xF == 2 {
                out.push(format!("{kind}{at}"));
            }
            at += info.fields.max(1) as usize;
        }
    }
    out.join(",")
}
