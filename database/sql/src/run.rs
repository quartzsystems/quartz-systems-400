// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `RUNSQLSTM`: a statement file run statement by statement, each in
//! its own store transaction, with the listing `OUTPUT(*PRINT)` prints.

use std::fmt::Write as _;

use std::cell::{RefCell, RefMut};

use db::cmt::LckLvl;
use store::Store;
use store::txn::Txn;

use crate::ast::Naming;
use crate::embed::StoreLend;
use crate::error::{Result, SqlError};
use crate::exec::{Outcome, Prepared, SqlContext};
use crate::parse::parse_all;
use crate::sqlca::Sqlca;

/// `COMMIT`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CommitOpt {
    /// `*NONE`.
    #[default]
    None,
    /// `*CHG`.
    Chg,
    /// `*CS`.
    Cs,
    /// `*ALL`.
    All,
}

/// The parameters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunOpts {
    /// `COMMIT`.
    pub commit: CommitOpt,
    /// `NAMING`.
    pub naming: Naming,
    /// `ERRLVL`: the severity a failing statement may have without
    /// stopping the run (0, 10, 20, 30, 40).
    pub errlvl: u8,
    /// `DFTRDBCOL`: the default schema.
    pub dftrdbcol: Option<String>,
    /// Row limit for result sets shown in the listing.
    pub show_rows: usize,
    /// The run is the `RUNSQLSTM` or `RUNSQL` command's: a query is
    /// refused SQL0084 (severity 30), as IBM i refuses it there.
    pub command: bool,
    /// The date, time and decimal options (`DATFMT`, `DATSEP`,
    /// `TIMFMT`, `TIMSEP`, `DECMPT`, `DECRESULT`).
    pub settings: crate::options::Settings,
}

/// What a run did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunReport {
    /// The listing.
    pub listing: String,
    /// Statements run.
    pub statements: u32,
    /// Statements that failed.
    pub errors: u32,
    /// The highest severity seen: 0, 30 for an error, 40 for a stop.
    pub severity: u8,
    /// Each statement's outcome, for the printed listing.
    pub entries: Vec<RunEntry>,
}

/// One statement's outcome.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunEntry {
    /// The statement's place in the script, from 0.
    pub index: usize,
    /// Its name (`INSERT`, `DROP TABLE`, ...).
    pub name: String,
    /// `SQLCODE`.
    pub sqlcode: i32,
    /// The message identifier of a failure.
    pub msgid: String,
    /// The failure's text.
    pub text: String,
    /// The failure message's values, `&1` first, as its description
    /// declares them (SQL0204: the object, then its schema).
    pub values: Vec<String>,
    /// Rows changed.
    pub count: u64,
    /// The object a change or a `DROP` names, as written: schema (when
    /// given) and name.
    pub target: Option<(Option<String>, String)>,
}

/// A query's first `n` rows into the listing.
fn show_rows(listing: &mut String, outcome: Option<&Outcome>, n: usize) {
    if let Some(Outcome::Rows(rs)) = outcome
        && !rs.rows.is_empty()
        && n > 0
    {
        let shown = crate::exec::ResultSet {
            columns: rs.columns.clone(),
            rows: rs.rows.iter().take(n).cloned().collect(),
        };
        listing.push_str(&shown.render());
    }
}

/// A statement's entry.
fn entry(
    index: usize,
    name: &str,
    (ca, err): (&Sqlca, Option<&SqlError>),
    outcome: Option<&Outcome>,
    target: Option<(Option<String>, String)>,
) -> RunEntry {
    let failed = ca.is_error();
    RunEntry {
        index,
        name: name.to_string(),
        sqlcode: ca.sqlcode,
        msgid: if failed { ca.msgid() } else { String::new() },
        text: if failed {
            ca.sqlerrmc.clone()
        } else {
            String::new()
        },
        values: if failed {
            err.map(values).unwrap_or_default()
        } else {
            Vec::new()
        },
        count: match outcome {
            Some(Outcome::Count(c)) => *c,
            _ => 0,
        },
        target,
    }
}

/// A failure's message values, `&1` first, in the order and meaning
/// its description in `QSQLMSG` declares; none where the message has
/// none or the error does not hold them.
#[must_use]
pub fn values(e: &SqlError) -> Vec<String> {
    use SqlError as E;
    match e {
        E::Syntax {
            line, col, found, ..
        } => vec![line.to_string(), col.to_string(), found.clone()],
        E::NameTooLong { name, max } => vec![name.clone(), max.to_string()],
        E::ObjectNotFound {
            name,
            kind: "schema",
        } => vec![name.clone(), "*N".into()],
        // A `CREATE` in a schema that does not exist.
        E::ObjectNotFound {
            name,
            kind: "library",
        } => vec![name.clone(), "QSYS".into()],
        E::ObjectNotFound { name, .. } => qualified(name, "*LIBL"),
        E::Exists { name, kind } => {
            let mut v = qualified(name, "*N");
            v.push((*kind).into());
            v
        }
        E::Restrict { name, .. }
        | E::PrivilegeNotValid { name }
        | E::CannotGrant { name }
        | E::CheckOption { view: name } => qualified(name, "*N"),
        E::SchemaNotValid { schema, name } => vec![schema.clone(), name.clone()],
        E::ColumnNotFound { name }
        | E::AmbiguousColumn { name }
        | E::SystemName { name }
        | E::NullNotAllowed { column: name }
        | E::IdentityValue { column: name }
        | E::CursorState { cursor: name, .. }
        | E::Keyword { word: name, .. }
        | E::RowComparison { op: name }
        | E::OrderByNumber { n: name } => vec![name.clone()],
        // Messages whose one value is the detail.
        E::Unsupported { what }
        | E::Literal { what, .. }
        | E::Conversion { what }
        | E::Database { what, .. }
        | E::Signalled {
            what, code: -438, ..
        } => vec![what.clone()],
        _ => Vec::new(),
    }
}

/// A name as an error gives it, `schema.name` or `schema/name`: the
/// object, then its schema or `none` when it has none.
fn qualified(name: &str, none: &str) -> Vec<String> {
    match name.rsplit_once(['.', '/']) {
        Some((s, n)) if !s.is_empty() && !n.is_empty() => vec![n.into(), s.into()],
        _ => vec![name.into(), none.into()],
    }
}

/// The object a data change or a `DROP` names.
fn target_of(s: &crate::ast::Statement) -> Option<(Option<String>, String)> {
    use crate::ast::Statement as S;
    let o = match s {
        S::Insert(i) => &i.table,
        S::Update(u) => &u.table,
        S::Delete(d) => &d.table,
        S::DropTable { name, .. } | S::DropView { name, .. } | S::DropIndex(name) => name,
        _ => return None,
    };
    Some((
        o.schema.as_ref().map(ToString::to_string),
        o.name.to_string(),
    ))
}

/// Whether the run takes `s`: what a dynamic statement may be, and no
/// query for the commands.
fn check(s: &crate::ast::Statement, opts: &RunOpts) -> Result<()> {
    if opts.command && matches!(s, crate::ast::Statement::Select(_)) {
        return Err(SqlError::Unsupported {
            what: "a SELECT statement in RUNSQLSTM or RUNSQL".into(),
        });
    }
    crate::exec::dynamic::check_statement(s)
}

/// The severity of an SQLCODE: 30 for errors, 0 otherwise.
fn severity(sqlca: &Sqlca) -> u8 {
    if sqlca.is_error() { 30 } else { 0 }
}

/// Run a script. Each statement commits its own store transaction;
/// under `COMMIT(*CHG|*CS|*ALL)` the changes are also under commitment
/// control, committed at the end or rolled back on a stopping error.
pub fn runsqlstm(
    store: &mut Store,
    ctx: &mut SqlContext,
    text: &str,
    opts: &RunOpts,
) -> Result<RunReport> {
    runsqlstm_lent(&Owned(RefCell::new(store)), ctx, text, opts)
}

/// A store borrowed for the run: lent to each statement in turn.
struct Owned<'s>(RefCell<&'s mut Store>);

impl StoreLend for Owned<'_> {
    fn store(&self) -> RefMut<'_, Store> {
        RefMut::map(self.0.borrow_mut(), |s| &mut **s)
    }
}

/// [`runsqlstm`] over a store lent for each statement. Under a yielder
/// ([`SqlContext::yielder`]) each statement takes turns as an embedded
/// one does, and the run gives a turn between statements; a statement
/// that failed after it committed parts keeps them, as a change ended
/// part way does.
pub fn runsqlstm_lent(
    lender: &dyn StoreLend,
    ctx: &mut SqlContext,
    text: &str,
    opts: &RunOpts,
) -> Result<RunReport> {
    let begin = || Txn::lent(Box::new(|| lender.store()));
    let mut report = RunReport::default();
    ctx.naming = opts.naming;
    let _forced = crate::options::apply(opts.settings.in_force(ctx.job_formats.as_ref()));
    // DECMPT(*COMMA): the numbers' decimal commas read as points.
    let commas;
    let text = if opts.settings.comma {
        match crate::lex::decimal_comma(text) {
            Ok(t) => {
                commas = t;
                commas.as_str()
            }
            Err(e) => {
                let ca = Sqlca::from_error(&e);
                report.listing.push_str(&ca.line());
                report.listing.push('\n');
                report.errors = 1;
                report.severity = 40;
                return Ok(report);
            }
        }
    } else {
        text
    };
    let statements = match parse_all(text, opts.naming) {
        Ok(s) => s,
        Err(e) => {
            let ca = Sqlca::from_error(&e);
            report.listing.push_str(&ca.line());
            report.listing.push('\n');
            report.entries.push(RunEntry {
                sqlcode: ca.sqlcode,
                msgid: ca.msgid(),
                text: ca.sqlerrmc,
                values: values(&e),
                ..RunEntry::default()
            });
            report.errors = 1;
            report.severity = 40;
            return Ok(report);
        }
    };
    let lcklvl = match opts.commit {
        CommitOpt::None => None,
        CommitOpt::Chg => Some(LckLvl::Chg),
        CommitOpt::Cs => Some(LckLvl::Cs),
        CommitOpt::All => Some(LckLvl::All),
    };
    if let Some(l) = lcklvl
        && ctx.session.commit_def().is_none()
    {
        let mut t = begin()?;
        ctx.session.strcmtctl(&mut t, l, None, ctx.clock())?;
        t.commit()?;
    }
    if let Some(schema) = &opts.dftrdbcol {
        ctx.current_schema = qsname::Name::parse(schema).ok();
    }
    let mut stopped = false;
    // `CALL` is planned for the requester when it makes calls mid-run.
    let could_call = ctx.routine.can_call;
    ctx.routine.can_call = could_call || ctx.midcall.is_some();
    let r = run_statements(&begin, ctx, statements, opts, &mut report, &mut stopped);
    ctx.routine.can_call = could_call;
    r?;
    if lcklvl.is_some() {
        let mut t = begin()?;
        if stopped {
            ctx.session.rollbck(&mut t, ctx.now)?;
            report.listing.push_str("ROLLBACK\n");
        } else {
            ctx.session.commit(&mut t, ctx.now)?;
            report.listing.push_str("COMMIT\n");
        }
        crate::exec::cursor::end_of_unit(ctx);
        t.commit()?;
    }
    Ok(report)
}

/// The outcome of a `CALL` whose program the requester made: its
/// answer (`routine::Called`) as an SQLCA.
fn call_made(ctx: &SqlContext, plan: &crate::exec::routine::CallPlan) -> Sqlca {
    crate::exec::routine::compound::returned(ctx, &plan.routine);
    let Some(answer) = ctx.midcall.as_ref().and_then(|m| m(plan.clone())) else {
        return Sqlca::from_error(&crate::error::SqlError::Cancelled);
    };
    let Some(c) = crate::exec::routine::Called::from_inputs(&answer) else {
        return Sqlca::from_error(&crate::error::SqlError::Unsupported {
            what: format!("CALL {}: the answer was not understood", plan.routine),
        });
    };
    let mut ca = Sqlca::default();
    if c.sqlcode != 0 && c.sqlcode != 100 {
        ca = Sqlca {
            sqlcode: c.sqlcode,
            sqlstate: c.sqlstate,
            sqlerrmc: c.message,
            ..Sqlca::default()
        };
        if c.sqlcode > 0 {
            ca.sqlwarn[0] = 'W';
        }
    }
    ca.sqlerrd[0] = c.status;
    ca
}

fn run_statements<'l>(
    begin: &dyn Fn() -> store::Result<Txn<'l>>,
    ctx: &mut SqlContext,
    statements: Vec<crate::ast::Statement>,
    opts: &RunOpts,
    report: &mut RunReport,
    stopped: &mut bool,
) -> Result<()> {
    for (n, st) in statements.into_iter().enumerate() {
        // A turn for the others between statements.
        if n > 0
            && let Err(e) = ctx.between()
        {
            let _ = writeln!(report.listing, "{}", Sqlca::from_error(&e).line());
            report.errors += 1;
            report.severity = 40;
            *stopped = true;
            break;
        }
        report.statements += 1;
        let p = Prepared {
            statement: st,
            naming: opts.naming,
        };
        let name = crate::exec::statement_name(&p.statement);
        let target = target_of(&p.statement);
        let mut t = begin()?;
        let yields = ctx.yields();
        let (ca, outcome, err) = match check(&p.statement, opts) {
            Ok(()) => p.run_failed(&mut t, ctx, &[]),
            Err(e) => (Sqlca::from_error(&e), None, Some(e)),
        };
        ctx.release_held(&mut t);
        if ca.is_error() && ctx.yields() == yields {
            t.abort();
        } else {
            t.commit()?;
        }
        // A `CALL`'s program, made by the requester through the mid-call
        // path, the statement's outcome its answer.
        let (ca, err) = match ctx.routine.pending.take() {
            Some(plan) if !ca.is_error() => (call_made(ctx, &plan), None),
            _ => (ca, err),
        };
        let _ = writeln!(report.listing, "{name}: {}", ca.line());
        report.entries.push(entry(
            n,
            name,
            (&ca, err.as_ref()),
            outcome.as_ref(),
            target,
        ));
        show_rows(&mut report.listing, outcome.as_ref(), opts.show_rows);
        let sev = severity(&ca);
        report.severity = report.severity.max(sev);
        if ca.is_error() {
            report.errors += 1;
            if sev > opts.errlvl || ca.sqlcode == -952 {
                report
                    .listing
                    .push_str("Run ended: the error exceeds ERRLVL\n");
                report.severity = 40;
                *stopped = true;
                break;
            }
        }
    }
    Ok(())
}
