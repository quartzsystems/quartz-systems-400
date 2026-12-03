// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Database commands on the `db`, `sql` and `jrn` library functions:
//! `CHGPF`, `CHGLF`, `CHGSRCPF`, `CHGPFM`, `RNMM`, `CPYSRCF`, `RUNSQL`,
//! `RUNSQLSTM`, `SNDJRNE`, `WRKJRNA`, `WRKJRN`.

use std::fmt::Write as _;

use cmd::block::Parms;
use db::chg::{ChgLf, ChgPf};
use db::file::{Maint, Recover, Size, Wait};
use qsname::{MemberSpec, Name};
use sql::run::{CommitOpt, RunOpts, RunReport, runsqlstm};
use stg::proto::CmdReply;
use store::obj::{JobHandle, ObjectId, ops, types};
use store::txn::Txn;

use super::direct::{failed, in_store, lib_or, plain};
use super::escape;

/// The `*JRN` type code.
fn jrn_type() -> u16 {
    types::type_by_name("*JRN").map_or(0x0018, |t| t.code)
}
use crate::ipl::system::{System, now_unix};

/// Run `name`, or `None` when it is not one of these.
pub fn run(system: &mut System, name: &str, parms: &Parms) -> Option<CmdReply> {
    let r = match name {
        "CHGPF" | "CHGSRCPF" => chgpf(system, name, parms),
        "CHGLF" => chglf(system, parms),
        "CHGPFM" | "CHGLFM" => chgpfm(system, parms),
        "RNMM" => rnmm(system, parms),
        "INZPFM" => inzpfm(system, parms),
        "CPYSRCF" => cpysrcf(system, parms),
        "RUNSQL" => return Some(runsql(system, parms)),
        "RUNSQLSTM" => return Some(runsqlstm_cmd(system, parms)),
        "SNDJRNE" => sndjrne(system, parms),
        "WRKJRNA" | "WRKJRN" => wrkjrna(system, parms),
        _ => return None,
    };
    Some(match r {
        Ok(text) => plain(text),
        Err(e) => failed(name, &e),
    })
}

/// The job's lock owner handle.
fn job_handle(system: &System) -> JobHandle {
    JobHandle(
        system
            .jobs
            .get(system.current_job)
            .map_or(u64::from(system.current_job), |j| j.handle),
    )
}

/// A file by `(name, library)`.
fn file(
    txn: &mut Txn<'_>,
    qsys: ObjectId,
    names: &ops::NameContext,
    (name, lib): &(String, String),
) -> Result<ObjectId, String> {
    wm::obj::find(txn, qsys, names, &lib_or(lib), name, types::FILE)
        .map_err(|_| format!("CPF9812 file {name} in library {} not found", lib_or(lib)))
}

fn member(parms: &Parms, kw: &str) -> Result<MemberSpec, String> {
    Ok(match parms.name(kw).as_str() {
        "" | "*FIRST" => MemberSpec::First,
        "*LAST" => MemberSpec::Last,
        "*ALL" => MemberSpec::All,
        m => MemberSpec::Name(Name::parse(m).map_err(|e| format!("CPD0078 {kw}({m}): {e}"))?),
    })
}

/// `*YES`/`*NO` when the caller gave the keyword.
fn yes_no(parms: &Parms, kw: &str) -> Option<bool> {
    parms.specified(kw).then(|| parms.yes(kw))
}

fn wait(parms: &Parms, kw: &str) -> Result<Option<Wait>, String> {
    if !parms.specified(kw) {
        return Ok(None);
    }
    Ok(Some(match parms.name(kw).as_str() {
        "*IMMED" => Wait::Immed,
        "*CLS" | "*NOMAX" => Wait::NoMax,
        _ => Wait::Seconds(
            u16::try_from(parms.int(kw).unwrap_or(0))
                .map_err(|_| format!("CPD0084 {kw}: 1 to 32767"))?,
        ),
    }))
}

fn maint(parms: &Parms) -> Result<Option<Maint>, String> {
    Ok(match parms.name("MAINT").as_str() {
        "" => None,
        "*IMMED" => Some(Maint::Immed),
        "*DLY" => Some(Maint::Dly),
        "*REBLD" => Some(Maint::Rebld),
        v => return Err(format!("CPD0084 MAINT({v}) is not valid")),
    })
}

fn recover(parms: &Parms) -> Result<Option<Recover>, String> {
    Ok(match parms.name("RECOVER").as_str() {
        "" => None,
        "*NO" => Some(Recover::No),
        "*AFTIPL" => Some(Recover::AftIpl),
        "*IPL" => Some(Recover::Ipl),
        v => return Err(format!("CPD0084 RECOVER({v}) is not valid")),
    })
}

fn text_change(parms: &Parms) -> Option<String> {
    parms.specified("TEXT").then(|| {
        let t = parms.text("TEXT");
        if t == "*BLANK" { String::new() } else { t }
    })
}

fn chgpf(system: &mut System, name: &str, parms: &Parms) -> Result<String, String> {
    let q = parms.qual("FILE");
    let mut out = String::new();
    if parms.specified("SRCFILE") && name == "CHGPF" {
        let (sn, sl) = parms.qual("SRCFILE");
        let mbr = {
            let m = parms.name("SRCMBR");
            if m.is_empty() || m == "*FILE" {
                q.0.clone()
            } else {
                m
            }
        };
        let line = format!(
            "chgpf {}/{} SRCFILE({}/{sn}) SRCMBR({mbr})",
            lib_or(&q.1),
            q.0,
            lib_or(&sl)
        );
        let r = super::direct::old(system, &line).map_err(|e| e.trim_end().to_string())?;
        if super::leading_msgid(r.trim()).is_some_and(|id| !id.starts_with("CPC")) {
            return Err(r.trim_end().to_string());
        }
        out = r;
    }
    let mut c = ChgPf {
        now: now_unix(),
        ..ChgPf::default()
    };
    if parms.specified("SIZE") {
        let e = parms.elems("SIZE");
        let word = |i: usize| e.get(i).copied().flatten().map(cmd::Value::source);
        c.size = Some(if word(0).as_deref() == Some("*NOMAX") {
            Size::NOMAX
        } else {
            let n = |i: usize, d: u32| -> Result<u32, String> {
                word(i).map_or(Ok(d), |w| {
                    w.trim()
                        .parse()
                        .map_err(|_| "CPD0084 SIZE: numbers are needed".to_string())
                })
            };
            Size {
                initial: n(0, 10_000)?,
                increment: n(1, 1000)?,
                max_increments: n(2, 3)?,
            }
        });
    }
    if parms.specified("MAXMBRS") {
        c.max_members = Some(if parms.name("MAXMBRS") == "*NOMAX" {
            0
        } else {
            u32::try_from(parms.int("MAXMBRS").unwrap_or(1)).unwrap_or(1)
        });
    }
    c.reusedlt = yes_no(parms, "REUSEDLT");
    c.share = yes_no(parms, "SHARE");
    c.lvlchk = yes_no(parms, "LVLCHK");
    c.frcaccpth = yes_no(parms, "FRCACCPTH");
    c.alwupd = yes_no(parms, "ALWUPD");
    c.alwdlt = yes_no(parms, "ALWDLT");
    c.maint = maint(parms)?;
    c.recover = recover(parms)?;
    if parms.specified("FRCRATIO") {
        c.frcratio = Some(if parms.name("FRCRATIO") == "*NONE" {
            0
        } else {
            u16::try_from(parms.int("FRCRATIO").unwrap_or(0)).unwrap_or(0)
        });
    }
    c.wait_file = wait(parms, "WAITFILE")?;
    c.wait_rcd = wait(parms, "WAITRCD")?;
    if parms.specified("CCSID") && parms.name("CCSID") != "*SAME" {
        c.ccsid = parms.int("CCSID").and_then(|n| u16::try_from(n).ok());
    }
    c.text = text_change(parms);
    let job = job_handle(system);
    in_store(system, |txn, qsys, names| {
        let id = file(txn, qsys, names, &q)?;
        db::chg::chgpf(txn, job, id, &c)
            .map_err(|e| format!("{} {e}", e.msgid().unwrap_or("CPF3204")))?;
        Ok(format!("{out}File {} changed.\n", q.0))
    })
}

/// `INZPFM`: through the console word.
fn inzpfm(system: &mut System, parms: &Parms) -> Result<String, String> {
    let q = parms.qual("FILE");
    let mbr = parms.name("MBR");
    let records = parms.name("RECORDS");
    let n = parms.int("TOTRCDS").unwrap_or(1);
    let line = format!(
        "inzpfm {}/{} MBR({}) RECORDS({}) TOTRCDS({n})",
        lib_or(&q.1),
        q.0,
        if mbr.is_empty() { "*FIRST" } else { &mbr },
        if records.is_empty() { "*DFT" } else { &records }
    );
    let r = super::direct::old(system, &line).map_err(|e| e.trim_end().to_string())?;
    if super::leading_msgid(r.trim()).is_some_and(|id| !id.starts_with("CPC")) {
        return Err(r.trim_end().to_string());
    }
    Ok(r)
}

fn chglf(system: &mut System, parms: &Parms) -> Result<String, String> {
    let q = parms.qual("FILE");
    let c = ChgLf {
        maint: maint(parms)?,
        recover: recover(parms)?,
        share: yes_no(parms, "SHARE"),
        lvlchk: yes_no(parms, "LVLCHK"),
        wait_file: wait(parms, "WAITFILE")?,
        wait_rcd: wait(parms, "WAITRCD")?,
        frcaccpth: yes_no(parms, "FRCACCPTH"),
        text: text_change(parms),
        now: now_unix(),
    };
    let job = job_handle(system);
    in_store(system, |txn, qsys, names| {
        let id = file(txn, qsys, names, &q)?;
        db::chg::chglf(txn, job, id, &c)
            .map_err(|e| format!("{} {e}", e.msgid().unwrap_or("CPF3204")))?;
        Ok(format!("File {} changed.\n", q.0))
    })
}

fn chgpfm(system: &mut System, parms: &Parms) -> Result<String, String> {
    let q = parms.qual("FILE");
    let mbr = parms.name("MBR");
    let m = Name::parse(&mbr).map_err(|e| format!("CPD0078 MBR({mbr}): {e}"))?;
    let text = text_change(parms);
    let srctype = parms
        .specified("SRCTYPE")
        .then(|| match parms.name("SRCTYPE").as_str() {
            "*NONE" | "" => Ok(None),
            t => Name::parse(t)
                .map(Some)
                .map_err(|e| format!("CPD0078 SRCTYPE({t}): {e}")),
        });
    let srctype = srctype.transpose()?;
    let now = now_unix();
    in_store(system, |txn, qsys, names| {
        let id = file(txn, qsys, names, &q)?;
        db::file::chgpfm(txn, id, m, text.as_deref(), srctype, now)
            .map_err(|e| format!("{} {e}", e.msgid().unwrap_or("CPF3204")))?;
        Ok(format!("Member {mbr} of file {} changed.\n", q.0))
    })
}

fn rnmm(system: &mut System, parms: &Parms) -> Result<String, String> {
    let q = parms.qual("FILE");
    let from = parms.name("MBR");
    let to = parms.name("NEWMBR");
    let f = Name::parse(&from).map_err(|e| format!("CPD0078 MBR({from}): {e}"))?;
    let t = Name::parse(&to).map_err(|e| format!("CPD0078 NEWMBR({to}): {e}"))?;
    let now = now_unix();
    in_store(system, |txn, qsys, names| {
        let id = file(txn, qsys, names, &q)?;
        db::file::rename_member(txn, id, f, t, now)
            .map_err(|e| format!("{} {e}", e.msgid().unwrap_or("CPF3204")))?;
        Ok(format!("Member {from} of file {} renamed to {to}.\n", q.0))
    })
}

fn cpysrcf(system: &mut System, parms: &Parms) -> Result<String, String> {
    let from = parms.qual("FROMFILE");
    let to = parms.qual("TOFILE");
    let from_mbr = member(parms, "FROMMBR")?;
    let to_mbr = match parms.name("TOMBR").as_str() {
        "" | "*FROMMBR" => None,
        m => Some(Name::parse(m).map_err(|e| format!("CPD0078 TOMBR({m}): {e}"))?),
    };
    let job = job_handle(system);
    let now = now_unix();
    in_store(system, |txn, qsys, names| {
        let f = file(txn, qsys, names, &from)?;
        let t = file(txn, qsys, names, &to)?;
        let fdesc = db::file::describe(txn, f).map_err(|e| e.to_string())?;
        let entry = db::util::member_of(&fdesc, from_mbr).map_err(|e| e.to_string())?;
        let fail = |e: db::DbError| format!("{} {e}", e.msgid().unwrap_or("CPF3204"));
        db::auth::check(txn, "file.open-input", f).map_err(fail)?;
        let mut lines = db::source::records(txn, f, MemberSpec::Name(entry.name)).map_err(fail)?;
        let target = to_mbr.unwrap_or(entry.name);
        let tdesc = db::file::describe(txn, t).map_err(|e| e.to_string())?;
        if tdesc.members.iter().any(|m| m.name == target) {
            if parms.name("MBROPT") == "*ADD" {
                let mut old =
                    db::source::records(txn, t, MemberSpec::Name(target)).map_err(fail)?;
                old.append(&mut lines);
                lines = old;
            }
        } else {
            db::file::add_member(txn, t, target, "", entry.srctype, now).map_err(fail)?;
        }
        // SRCOPT(*SAME) keeps each record's number and date, as IBM's
        // does; *SEQNBR renumbers from SRCSEQ, *DATE clears the dates.
        let opts: Vec<String> = parms
            .list("SRCOPT")
            .iter()
            .map(|v| v.source().to_ascii_uppercase())
            .collect();
        if opts.iter().any(|o| o == "*SEQNBR") {
            let seq: Vec<Option<String>> = parms
                .elems("SRCSEQ")
                .iter()
                .map(|v| v.map(cmd::Value::source))
                .collect();
            let hundredths = |v: Option<&String>, d: u32| {
                v.and_then(|v| qdecimal::Decimal::parse(v).ok())
                    .and_then(|d| d.rescale(2, qdecimal::Rounding::Truncate).ok())
                    .and_then(|d| d.mantissa_i128())
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(d)
            };
            let (start, step) = (
                hundredths(seq.first().and_then(Option::as_ref), 100),
                hundredths(seq.get(1).and_then(Option::as_ref), 100),
            );
            for (i, l) in lines.iter_mut().enumerate() {
                l.0 = start + step * u32::try_from(i).unwrap_or(0);
            }
        }
        if opts.iter().any(|o| o == "*DATE") {
            for l in &mut lines {
                l.1 = 0;
            }
        }
        let n =
            db::source::write_records(txn, job, t, target, &lines, Some(entry.srctype), None, now)
                .map_err(fail)?;
        Ok(format!(
            "{n} record(s) copied from member {} of {} to member {target} of {}.\n",
            entry.name, from.0, to.0
        ))
    })
}

/// The run options `RUNSQL` and `RUNSQLSTM` take beyond commitment
/// control, naming, `ERRLVL` and `DFTRDBCOL`: each checked against what
/// the engine does, a value it would not honour refused (`SQL0084`).
/// `ALWCPYDTA`, `ALWBLK`, `DLYPRP`, `LANGID` (with `SRTSEQ(*HEX)`),
/// `TGTRLS` and the listing options have no effect here.
const CHECKED_OPTIONS: &[&str] = &[
    "DATFMT",
    "DATSEP",
    "TIMFMT",
    "TIMSEP",
    "DECMPT",
    "SRTSEQ",
    "SQLCURRULE",
    "DECRESULT",
    "CONACC",
    "USRPRF",
    "DYNUSRPRF",
    "SAAFLAG",
    "FLAGSTD",
];

fn check_run_options(parms: &Parms) -> Result<(), String> {
    // The statements run dynamically, under the user's own authority:
    // a program's owner has nothing to adopt here.
    for name in ["USRPRF", "DYNUSRPRF"] {
        let v = parms.name(name);
        if parms.specified(name) && !matches!(v.as_str(), "" | "*NAMING" | "*USER") {
            return Err(format!(
                "SQL0084 {name}({v}): the statements run with the user's authority"
            ));
        }
    }
    for name in CHECKED_OPTIONS {
        if !parms.specified(name) {
            continue;
        }
        let value = match *name {
            "DECRESULT" | "SRTSEQ" => parms.text(name),
            _ => parms.name(name),
        };
        if let sql::options::Check::Unsupported(what) = sql::options::check(name, value.trim()) {
            return Err(format!("SQL0084 {what}"));
        }
    }
    Ok(())
}

/// `PROCESS(*SYN)`: the statements are checked, none is run.
fn syntax_only(parms: &Parms) -> bool {
    parms.specified("PROCESS") && parms.name("PROCESS") == "*SYN"
}

/// The report of a syntax check.
fn syntax_report(text: &str, naming: sql::Naming) -> RunReport {
    match sql::parse_all(text, naming) {
        Ok(s) => RunReport {
            listing: String::new(),
            statements: u32::try_from(s.len()).unwrap_or(u32::MAX),
            ..RunReport::default()
        },
        Err(e) => {
            let ca = sql::Sqlca::from_error(&e);
            RunReport {
                listing: format!("{}\n", ca.line()),
                statements: 0,
                errors: 1,
                severity: 30,
                entries: vec![sql::RunEntry {
                    sqlcode: ca.sqlcode,
                    msgid: ca.msgid(),
                    text: ca.sqlerrmc,
                    values: sql::run::values(&e),
                    ..sql::RunEntry::default()
                }],
            }
        }
    }
}

/// `MARGINS(n)`: each source record cut at column `n`.
fn margins(parms: &Parms, text: String) -> String {
    // The right margin: the group's one element.
    let right = match parms.elems("MARGINS").first() {
        Some(Some(cmd::Value::Num(d))) => d.mantissa_i128().and_then(|m| i64::try_from(m).ok()),
        _ => parms.int("MARGINS"),
    };
    match right {
        Some(n) if parms.specified("MARGINS") && n > 0 => {
            let n = usize::try_from(n).unwrap_or(usize::MAX);
            text.lines()
                .map(|l| l.chars().take(n).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n")
        }
        _ => text,
    }
}

fn run_opts(parms: &Parms, system: &System) -> Result<RunOpts, String> {
    check_run_options(parms)?;
    Ok(RunOpts {
        commit: match parms.name("COMMIT").as_str() {
            "" | "*NONE" | "*NC" => CommitOpt::None,
            "*CHG" | "*UR" => CommitOpt::Chg,
            "*CS" => CommitOpt::Cs,
            "*ALL" | "*RS" | "*RR" => CommitOpt::All,
            x => return Err(format!("CPD0084 COMMIT({x}) is not valid")),
        },
        naming: match parms.name("NAMING").as_str() {
            "" => crate::svc::db::naming(system),
            "*SYS" => sql::Naming::Sys,
            "*SQL" => sql::Naming::Sql,
            x => return Err(format!("CPD0084 NAMING({x}) is not valid")),
        },
        errlvl: u8::try_from(parms.int("ERRLVL").unwrap_or(10)).unwrap_or(10),
        dftrdbcol: parms
            .specified("DFTRDBCOL")
            .then(|| parms.name("DFTRDBCOL"))
            .filter(|c| c != "*NONE"),
        show_rows: 20,
        command: true,
        settings: run_settings(parms, system),
    })
}

/// The date, time and decimal options of a run: `*JOB` values are the
/// job's (`SqlContext::job_formats`), `DECMPT(*JOB|*SYSVAL)` the job's
/// decimal format now.
fn run_settings(parms: &Parms, system: &System) -> sql::options::Settings {
    let word = |k: &str| {
        if parms.specified(k) {
            parms.text(k).trim().to_ascii_uppercase()
        } else {
            String::new()
        }
    };
    let datfmt = match word("DATFMT").as_str() {
        "" => "*JOB".to_string(),
        w => w.to_string(),
    };
    let timfmt = match word("TIMFMT").as_str() {
        "" => "*HMS".to_string(),
        w => w.to_string(),
    };
    let decresult = parms
        .specified("DECRESULT")
        .then(|| sql::options::decresult(&parms.text("DECRESULT")))
        .flatten();
    sql::options::Settings {
        datfmt,
        datsep: word("DATSEP"),
        timfmt,
        timsep: word("TIMSEP"),
        comma: match word("DECMPT").as_str() {
            "*COMMA" => true,
            "*PERIOD" => false,
            _ => crate::svc::db::job_decimal_comma(system),
        },
        decresult,
        systime_no: word("SYSTIME") == "*NO",
        ..sql::options::Settings::default()
    }
}

/// `RUNSQL SQL('statement')`: one statement, `SQL9010` when it fails.
/// Run at once like this (the console capturing lines, no fiber to be
/// had) a `CALL` or a change a trigger fires for is refused SQL0084;
/// taking turns from a job's `run_cmd_calling` the job makes those
/// calls (`runsql_long`).
fn runsql(system: &mut System, parms: &Parms) -> CmdReply {
    let text = parms.text("SQL");
    let opts = match run_opts(parms, system) {
        Ok(o) => o,
        Err(e) => return failed("RUNSQL", &e),
    };
    let formats = crate::svc::db::job_formats(system);
    let report = crate::svc::db::db(system).and_then(|(store, ctx)| {
        ctx.job_formats = formats;
        runsqlstm(store, ctx, &text, &opts).map_err(|e| e.to_string())
    });
    runsql_reply(report, &mut msg_data(system))
}

/// Message data from values, laid out as the message's description in
/// the file its prefix names declares.
fn msg_data(system: &mut System) -> impl FnMut(&str, &[String]) -> Vec<u8> + '_ {
    |id, values| {
        let file = (sysapi::param::file_of(id).to_string(), "*LIBL".to_string());
        crate::stgsvc::msgs::description(system, id, &file)
            .map(|d| d.data_of(values))
            .unwrap_or_default()
    }
}

/// `RUNSQL`'s reply: when the statement failed, its SQL message as a
/// diagnostic, then `SQL9010`. `data` lays out a message's values.
fn runsql_reply(
    report: Result<RunReport, String>,
    data: &mut dyn FnMut(&str, &[String]) -> Vec<u8>,
) -> CmdReply {
    let report = match report {
        Ok(r) => r,
        Err(e) => return failed("RUNSQL", &e),
    };
    if report.errors > 0 {
        let mut reply = escape(
            "SQL9010",
            "RUNSQL",
            &format!("the statement failed\n{}", report.listing),
        );
        reply.messages = report
            .entries
            .iter()
            .filter(|e| e.sqlcode < 0)
            .map(|e| stg::proto::CmdMsg {
                msgid: e.msgid.clone(),
                kind: 2,
                data: data(&e.msgid, &e.values),
            })
            .collect();
        return reply;
    }
    plain(report.listing)
}

/// The statements `RUNSQLSTM` runs: its source member or stream file.
fn runsqlstm_text(system: &mut System, parms: &Parms) -> Result<String, String> {
    let q = parms.qual("SRCFILE");
    let mbr = member(parms, "SRCMBR")?;
    // SRCSTMF: the statements are a stream file read in the job's name.
    let stmf = parms
        .specified("SRCSTMF")
        .then(|| parms.text("SRCSTMF"))
        .filter(|s| !s.is_empty());
    match stmf {
        Some(path) => super::stmf::read_as_job(system, &path),
        None => in_store(system, |txn, qsys, names| {
            let id = file(txn, qsys, names, &q)?;
            db::source::srcget(txn, id, mbr)
                .map_err(|e| format!("{} {e}", e.msgid().unwrap_or("CPF3204")))
        })
        .map(|t| margins(parms, t)),
    }
}

/// `RUNSQLSTM SRCFILE(lib/file) SRCMBR(m)` or `SRCSTMF(path)`: the statements;
/// `SQL9006` when errors passed `ERRLVL`.
fn runsqlstm_cmd(system: &mut System, parms: &Parms) -> CmdReply {
    let (text, opts) =
        match runsqlstm_text(system, parms).and_then(|t| Ok((t, run_opts(parms, system)?))) {
            Ok(v) => v,
            Err(e) => return failed("RUNSQLSTM", &e),
        };
    if syntax_only(parms) {
        let report = syntax_report(&text, opts.naming);
        return runsqlstm_done(system, parms, &text, Ok(report), opts.errlvl);
    }
    let formats = crate::svc::db::job_formats(system);
    let report = crate::svc::db::db(system).and_then(|(store, ctx)| {
        ctx.job_formats = formats;
        runsqlstm(store, ctx, &text, &opts).map_err(|e| e.to_string())
    });
    runsqlstm_done(system, parms, &text, report, opts.errlvl)
}

/// `OUTPUT(*PRINT)`: the listing spooled as a file named after the
/// source member or stream file (`sql::listing`, pub400's layout).
fn print_listing(system: &mut System, parms: &Parms, text: &str, report: &RunReport) {
    if parms.name("OUTPUT") != "*PRINT" {
        return;
    }
    let stmf = parms
        .specified("SRCSTMF")
        .then(|| parms.text("SRCSTMF"))
        .filter(|s| !s.is_empty());
    let (name, source) = if let Some(path) = &stmf {
        let stem = path.rsplit('/').next().unwrap_or(path);
        let stem = stem.split('.').next().unwrap_or(stem).to_ascii_uppercase();
        (stem, vec![("TXT0942", path.clone())])
    } else {
        let (file, lib) = parms.qual("SRCFILE");
        let mbr = parms.name("SRCMBR");
        let lib = if lib.is_empty() {
            "*LIBL".to_string()
        } else {
            lib
        };
        (
            mbr.clone(),
            vec![("TXT0943", format!("{lib}/{file}")), ("TXT0944", mbr)],
        )
    };
    let value = |kwd: &str| -> String {
        match kwd {
            "TGTRLS" => release::RELEASE.to_string(),
            "*SRCCCSID" | "*JOBCCSID" => "37".into(),
            "*DECPREC" | "*DECSCALE" | "*DECDIV" => {
                let e = parms.elems("DECRESULT");
                let i = match kwd {
                    "*DECPREC" => 0,
                    "*DECSCALE" => 1,
                    _ => 2,
                };
                e.get(i)
                    .copied()
                    .flatten()
                    .map_or_else(|| ["31", "31", "0"][i].to_string(), cmd::Value::source)
            }
            "MARGINS" => parms
                .elems("MARGINS")
                .first()
                .copied()
                .flatten()
                .map_or_else(|| "80".into(), cmd::Value::source),
            "PRTFILE" => {
                let (f, l) = parms.qual("PRTFILE");
                format!(
                    "{}/{}",
                    if l.is_empty() { "*LIBL" } else { &l },
                    if f.is_empty() { "QSYSPRT" } else { &f }
                )
            }
            "ERRLVL" => parms.int("ERRLVL").unwrap_or(10).to_string(),
            k => {
                let v = parms.text(k);
                if v.is_empty() { "*JOB".into() } else { v }
            }
        }
    };
    let (y, mo, d, hh, mm, ss) = crate::platform::rtc::unix_to_civil(crate::svc::db::now());
    let l = sql::listing::Listing {
        product: release::PRODUCT_ID,
        release: &release::RELEASE.to_string(),
        name: &name,
        source,
        value: &value,
        stamp: (
            format!("{:02}-{mo:02}-{d:02}", y % 100),
            format!("{hh:02}:{mm:02}:{ss:02}"),
        ),
        changed: None,
        records: text.lines().map(str::to_string).collect(),
    };
    let cell = std::cell::RefCell::new(&mut *system);
    let words = |id: &str, v: &[&str]| crate::stgsvc::msgs::text(&mut cell.borrow_mut(), id, v);
    let lines = sql::listing::listing(&l, report, text, &words);
    let system = cell.into_inner();
    if let Err(e) = crate::svc::security::print_as(system, &name, &name, &lines, true) {
        eprintln!("qsstg: RUNSQLSTM listing not spooled: {e}");
    }
}

/// `RUNSQLSTM`'s listing's messages as diagnostics, at the source member
/// or stream file the statements came from.
fn sql_diags(
    system: &mut System,
    parms: &Parms,
    text: &str,
    report: &RunReport,
) -> Vec<stg::proto::CompileDiag> {
    let stmf = parms
        .specified("SRCSTMF")
        .then(|| parms.text("SRCSTMF"))
        .filter(|s| !s.is_empty());
    let at = stmf.map_or_else(
        || {
            let (file, lib) = parms.qual("SRCFILE");
            super::compdiags::member(&lib_or(&lib), &file, &parms.name("SRCMBR"))
        },
        compdiag::Where::Path,
    );
    let cell = std::cell::RefCell::new(&mut *system);
    let words = |id: &str, v: &[&str]| crate::stgsvc::msgs::text(&mut cell.borrow_mut(), id, v);
    let mut help = |id: &str, v: &[String]| super::compdiags::help(&mut cell.borrow_mut())(id, v);
    super::compdiags::wire(sql::listing::diagnostics(
        report, text, &at, &words, &mut help,
    ))
}

/// `RUNSQLSTM` ended: its listing printed, its reply with the listing's
/// messages as diagnostics.
fn runsqlstm_done(
    system: &mut System,
    parms: &Parms,
    text: &str,
    report: Result<RunReport, String>,
    errlvl: u8,
) -> CmdReply {
    let diagnostics = match &report {
        Ok(r) => {
            print_listing(system, parms, text, r);
            sql_diags(system, parms, text, r)
        }
        Err(_) => Vec::new(),
    };
    let mut reply = runsqlstm_reply(report, errlvl);
    reply.diagnostics = diagnostics;
    reply
}

fn runsqlstm_reply(report: Result<RunReport, String>, errlvl: u8) -> CmdReply {
    let report = match report {
        Ok(r) => r,
        Err(e) => return failed("RUNSQLSTM", &e),
    };
    let summary = format!(
        "{}{} statement(s), {} error(s), severity {}\n",
        report.listing, report.statements, report.errors, report.severity
    );
    if report.severity > errlvl {
        return escape("SQL9006", "RUNSQLSTM", &summary);
    }
    plain(summary)
}

/// `RUNSQL` and `RUNSQLSTM` taking turns (`super::longcmd`): the
/// statements read now, run on the store lent to them, each statement
/// yielding as an embedded one does, a turn between statements.
pub(super) fn runsql_long(
    system: &mut System,
    name: &str,
    parms: &Parms,
    job: JobHandle,
) -> Result<super::longcmd::Long, Box<CmdReply>> {
    let runsql = name == "RUNSQL";
    let text = if runsql {
        Ok(parms.text("SQL"))
    } else {
        runsqlstm_text(system, parms)
    };
    let prepared = text.and_then(|t| {
        Ok((
            t,
            run_opts(parms, system)?,
            super::longcmd::context(system, job)?,
        ))
    });
    let (text, opts, mut ctx) = match prepared {
        Ok(v) => v,
        Err(e) => return Err(Box::new(failed(name, &e))),
    };
    ctx.job_formats = crate::svc::db::job_formats(system);
    let parms = parms.clone();
    if !runsql && syntax_only(&parms) {
        let report = syntax_report(&text, opts.naming);
        return Ok(Box::new(move |_: &super::longcmd::Work<'_>| {
            Box::new(move |system: &mut System| {
                runsqlstm_done(system, &parms, &text, Ok(report), opts.errlvl)
            })
        }));
    }
    Ok(Box::new(move |w: &super::longcmd::Work<'_>| {
        ctx.yielder = Some(w.yielder());
        // CALL and trigger programs: made by the job, when it makes them.
        ctx.midcall = w.midcall();
        let report =
            sql::runsqlstm_lent(w.lender(), &mut ctx, &text, &opts).map_err(|e| e.to_string());
        Box::new(move |system: &mut System| {
            if runsql {
                return runsql_reply(report, &mut msg_data(system));
            }
            runsqlstm_done(system, &parms, &text, report, opts.errlvl)
        })
    }))
}

fn sndjrne(system: &mut System, parms: &Parms) -> Result<String, String> {
    let q = parms.qual("JRN");
    let kind = {
        let t = parms.name("TYPE");
        if t.is_empty() { "00".to_string() } else { t }
    };
    let data = ccsid::to_ebcdic(&parms.text("ENTDTA")).unwrap_or_default();
    let job = job_handle(system);
    in_store(system, |txn, qsys, names| {
        let id = wm::obj::find(txn, qsys, names, &lib_or(&q.1), &q.0, jrn_type())
            .map_err(|_| format!("CPF9801 journal {}/{} not found", lib_or(&q.1), q.0))?;
        let mut j = jrn::Journal::load(txn, id).map_err(|e| e.to_string())?;
        let seq = j
            .sndjrne(txn, job, &kind, &data)
            .map_err(|e| format!("{} {e}", e.msgid().unwrap_or("CPD9D07")))?;
        Ok(format!("Entry {seq} sent to journal {}.\n", q.0))
    })
}

/// `WRKJRNA`: the receiver directory and the journaled objects.
fn wrkjrna(system: &mut System, parms: &Parms) -> Result<String, String> {
    let q = parms.qual("JRN");
    in_store(system, |txn, qsys, names| {
        let id = wm::obj::find(txn, qsys, names, &lib_or(&q.1), &q.0, jrn_type())
            .map_err(|_| format!("CPF9801 journal {}/{} not found", lib_or(&q.1), q.0))?;
        let j = jrn::Journal::load(txn, id).map_err(|e| e.to_string())?;
        let mut out = format!("Journal {}:\n  Receiver directory:\n", q.0);
        let attached = j.attached(txn).ok().map(|r| r.id);
        for d in j.receivers(txn).map_err(|e| e.to_string())? {
            let (_, h) = ops::read_header(txn, d.receiver).map_err(|e| e.to_string())?;
            let _ = writeln!(
                out,
                "    {:<10} {:<10} {}{}",
                h.name,
                d.status.name(),
                sec::cmd::civil(d.attached),
                if attached == Some(d.receiver) {
                    "  (attached)"
                } else {
                    ""
                }
            );
        }
        out.push_str("  Journaled objects:\n");
        for o in j.objects(txn).map_err(|e| e.to_string())? {
            let (_, h) = ops::read_header(txn, o.object).map_err(|e| e.to_string())?;
            let ty = store::obj::types::type_by_code(o.object_type)
                .map_or_else(|| format!("*{:04X}", o.object_type), |t| t.name.to_string());
            let _ = writeln!(
                out,
                "    {:<10} {:<8} IMAGES({}) OMTJRNE({}) since {}",
                h.name,
                ty,
                if o.both_images { "*BOTH" } else { "*AFTER" },
                if o.omit_open_close {
                    "*OPNCLO"
                } else {
                    "*NONE"
                },
                sec::cmd::civil(o.started)
            );
        }
        Ok(out)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shipped description of `id`.
    fn shipped(id: &str) -> msgf::MsgDesc {
        msgf::MsgLookup::describe(
            &mut msgf::BuiltinMsgs::new(),
            id,
            sysapi::param::file_of(id),
            "*LIBL",
        )
        .expect("shipped")
    }

    #[test]
    fn runsql_failure_sends_its_sql_message_before_sql9010() {
        let e = sql::SqlError::ObjectNotFound {
            name: "QTEMP.NOSUCH".into(),
            kind: "table",
        };
        let ca = sql::Sqlca::from_error(&e);
        let report = RunReport {
            statements: 1,
            errors: 1,
            severity: 30,
            entries: vec![sql::RunEntry {
                sqlcode: ca.sqlcode,
                msgid: ca.msgid(),
                text: ca.sqlerrmc,
                values: sql::run::values(&e),
                ..sql::RunEntry::default()
            }],
            ..RunReport::default()
        };
        let mut data = |id: &str, v: &[String]| shipped(id).data_of(v);
        let r = runsql_reply(Ok(report), &mut data);
        assert_eq!(r.messages.len(), 1, "{r:?}");
        let m = &r.messages[0];
        assert_eq!((m.msgid.as_str(), m.kind), ("SQL0204", 2));
        assert_eq!(
            shipped("SQL0204").format(&m.data),
            "NOSUCH in QTEMP not found."
        );
        assert_eq!(r.escape.expect("escape").msgid, "SQL9010");
    }
}
