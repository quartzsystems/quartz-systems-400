// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Journal, commitment control and override commands.

use std::fmt::Write as _;

use db::cmt::LckLvl;
use db::odp::{Override, Position};
use dds::FileRef;
use jrn::journal::{CrtJrnOpts, Journal, NewReceiver};
use jrn::rcv::CrtJrnRcvOpts;
use jrn::{Filter, JrnError};
use qsname::{MemberSpec, Name};
use sql::SqlContext;

use super::{JOB, Params, db, db_err, file_id, now, object_name, typed_id, with_txn};
use crate::ipl::system::System;

fn jrn_err(e: &JrnError) -> String {
    match e.msgid() {
        Some(id) => format!("{id} {e}"),
        None => e.to_string(),
    }
}

/// `crtjrnrcv LIB/RCV [THRESHOLD(kb)] [TEXT('..')]`.
pub fn crtjrnrcv(system: &mut System, p: &Params) -> Result<String, String> {
    let qual = p.pos_or(0, "JRNRCV")?;
    let name = object_name(&qual)?;
    let opts = CrtJrnRcvOpts {
        text: p.text("TEXT"),
        threshold_kb: p.num("THRESHOLD")?.unwrap_or(0),
        now: now(),
        ..CrtJrnRcvOpts::default()
    };
    let (store, ctx) = db(system)?;
    with_txn(store, |txn| {
        let lib = ctx.library_for(txn, &name).map_err(|e| e.to_string())?;
        let n = SqlContext::sys_name(&name.name).map_err(|e| e.to_string())?;
        let id = jrn::rcv::crtjrnrcv(txn, lib, n, &opts).map_err(|e| jrn_err(&e))?;
        public(txn, id, p)?;
        Ok(format!("Journal receiver {qual} created."))
    })
}

/// `crtjrn LIB/JRN JRNRCV(LIB/RCV) [MNGRCV(*USER)] [DLTRCV(*YES)] [TEXT('..')]`.
pub fn crtjrn(system: &mut System, p: &Params) -> Result<String, String> {
    let qual = p.pos_or(0, "JRN")?;
    let name = object_name(&qual)?;
    let rcv = p.pos_or(1, "JRNRCV")?;
    let opts = CrtJrnOpts {
        text: p.text("TEXT"),
        mngrcv_system: p.upper("MNGRCV").as_deref() != Some("*USER"),
        dltrcv: p.yes("DLTRCV"),
        now: now(),
        ..CrtJrnOpts::default()
    };
    let (store, ctx) = db(system)?;
    with_txn(store, |txn| {
        let lib = ctx.library_for(txn, &name).map_err(|e| e.to_string())?;
        let n = SqlContext::sys_name(&name.name).map_err(|e| e.to_string())?;
        let rcv_id = typed_id(txn, ctx, &rcv, jrn::JRNRCV)?;
        let id = jrn::journal::crtjrn(txn, lib, n, rcv_id, &opts).map_err(|e| jrn_err(&e))?;
        public(txn, id, p)?;
        Ok(format!(
            "Journal {qual} created with receiver {rcv} attached."
        ))
    })
}

/// `chgjrn LIB/JRN [JRNRCV(*GEN|LIB/RCV)]`.
pub fn chgjrn(system: &mut System, p: &Params) -> Result<String, String> {
    let qual = p.pos_or(0, "JRN")?;
    let rcv = p.upper("JRNRCV").unwrap_or_else(|| "*GEN".into());
    let (store, ctx) = db(system)?;
    with_txn(store, |txn| {
        let jid = typed_id(txn, ctx, &qual, jrn::JRN)?;
        let new = if rcv == "*GEN" {
            NewReceiver::Gen
        } else {
            NewReceiver::Named(typed_id(txn, ctx, &rcv, jrn::JRNRCV)?)
        };
        let mut j = Journal::load(txn, jid).map_err(|e| jrn_err(&e))?;
        let id = j.chgjrn(txn, new, now()).map_err(|e| jrn_err(&e))?;
        let r = jrn::Receiver::load(txn, id).map_err(|e| jrn_err(&e))?;
        Ok(format!(
            "Journal {qual} now has receiver {} attached.",
            r.name()
        ))
    })
}

/// `dltjrn LIB/JRN`.
pub fn dltjrn(system: &mut System, p: &Params) -> Result<String, String> {
    let qual = p.pos_or(0, "JRN")?;
    let (store, ctx) = db(system)?;
    with_txn(store, |txn| {
        let jid = typed_id(txn, ctx, &qual, jrn::JRN)?;
        jrn::journal::dltjrn(txn, JOB, jid, now()).map_err(|e| jrn_err(&e))?;
        Ok(format!("Journal {qual} deleted."))
    })
}

/// `dltjrnrcv LIB/RCV`.
pub fn dltjrnrcv(system: &mut System, p: &Params) -> Result<String, String> {
    let qual = p.pos_or(0, "JRNRCV")?;
    let (store, ctx) = db(system)?;
    with_txn(store, |txn| {
        let id = typed_id(txn, ctx, &qual, jrn::JRNRCV)?;
        jrn::rcv::dltjrnrcv(txn, JOB, id).map_err(|e| jrn_err(&e))?;
        Ok(format!("Journal receiver {qual} deleted."))
    })
}

/// `dspjrnrcva LIB/RCV`.
pub fn dspjrnrcva(system: &mut System, p: &Params) -> Result<String, String> {
    let qual = p.pos_or(0, "JRNRCV")?;
    let (store, ctx) = db(system)?;
    with_txn(store, |txn| {
        let id = typed_id(txn, ctx, &qual, jrn::JRNRCV)?;
        jrn::dspjrnrcva(txn, id).map_err(|e| jrn_err(&e))
    })
}

/// `strjrnpf LIB/FILE JRN(LIB/JRN) [IMAGES(*BOTH)] [OMTJRNE(*OPNCLO)]`.
pub fn strjrnpf(system: &mut System, p: &Params) -> Result<String, String> {
    let qual = p.pos_or(0, "FILE")?;
    let jrn = p.pos_or(1, "JRN")?;
    let both = p.upper("IMAGES").as_deref() == Some("*BOTH");
    let omit = p.upper("OMTJRNE").as_deref() == Some("*OPNCLO");
    let (store, ctx) = db(system)?;
    with_txn(store, |txn| {
        let id = file_id(txn, ctx, &qual)?;
        let jid = typed_id(txn, ctx, &jrn, jrn::JRN)?;
        db::journal::strjrnpf(txn, JOB, id, jid, both, omit, now()).map_err(|e| db_err(&e))?;
        Ok(format!("Journaling of {qual} started to {jrn}."))
    })
}

/// `endjrnpf LIB/FILE`.
pub fn endjrnpf(system: &mut System, p: &Params) -> Result<String, String> {
    let qual = p.pos_or(0, "FILE")?;
    let (store, ctx) = db(system)?;
    with_txn(store, |txn| {
        let id = file_id(txn, ctx, &qual)?;
        db::journal::endjrnpf(txn, JOB, id, now()).map_err(|e| db_err(&e))?;
        Ok(format!("Journaling of {qual} ended."))
    })
}

/// The filter `FILE`, `MBR`, `JRNCDE`, `ENTTYP`, `FROMENT`, `TOENT` and
/// `JOB` describe.
fn filter(p: &Params) -> Result<Filter, String> {
    let mut f = Filter {
        from_seq: p.num("FROMENT")?,
        to_seq: p.num("TOENT")?,
        job: p.num("JOB")?,
        ..Filter::default()
    };
    if let Some(file) = p.kw("FILE") {
        let name = object_name(file)?;
        let lib = name
            .schema
            .as_ref()
            .map(|s| Name::parse(&s.value).map_err(|e| e.to_string()))
            .transpose()?;
        let mbr = p
            .upper("MBR")
            .map(|m| Name::parse(&m).map_err(|e| e.to_string()))
            .transpose()?;
        f.object = Some((
            lib,
            Name::parse(&name.name.value).map_err(|e| e.to_string())?,
            mbr,
        ));
    }
    if let Some(codes) = p.upper("JRNCDE") {
        f.codes = codes
            .split_whitespace()
            .filter_map(|c| c.bytes().next())
            .collect();
    }
    if let Some(types) = p.upper("ENTTYP") {
        f.types = types
            .split_whitespace()
            .filter(|t| t.len() == 2)
            .map(|t| [t.as_bytes()[0], t.as_bytes()[1]])
            .collect();
    }
    Ok(f)
}

/// `dspjrn LIB/JRN [FILE(LIB/F) MBR(M) JRNCDE(R) ENTTYP(PT) FROMENT(n) TOENT(n) JOB(n)]`.
pub fn dspjrn(system: &mut System, p: &Params) -> Result<String, String> {
    let qual = p.pos_or(0, "JRN")?;
    let f = filter(p)?;
    if p.upper("OUTPUT").as_deref() == Some("*OUTFILE") {
        return outfile(system, p, &qual, &f);
    }
    let (store, ctx) = db(system)?;
    with_txn(store, |txn| {
        let jid = typed_id(txn, ctx, &qual, jrn::JRN)?;
        let entries = jrn::dspjrn(txn, jid, &f).map_err(|e| jrn_err(&e))?;
        let mut out = jrn::render(&entries);
        let _ = writeln!(out, "{} entries", entries.len());
        Ok(out)
    })
}

/// `DSPJRN OUTPUT(*OUTFILE) OUTFILE(LIB/FILE) [OUTMBR(M)]`: one `*TYPE1`
/// record per entry, its 125-byte heading then the entry-specific data.
/// A file that exists keeps its own format and takes the bytes as they
/// are, as `CPYF FMTOPT(*NOCHK)` would (a model file such as `QAJBACG`
/// then reads field for field); a new one is made in the `*TYPE1` format
/// with `JOESD` as long as the longest entry's data.
fn outfile(system: &mut System, p: &Params, qual: &str, f: &Filter) -> Result<String, String> {
    let target = p
        .kw("OUTFILE")
        .ok_or("CPD0071 OUTFILE is required with OUTPUT(*OUTFILE)")?
        .to_string();
    let member = p
        .upper("OUTMBR")
        .and_then(|m| m.split_whitespace().next().map(str::to_string))
        .filter(|m| m != "*FIRST")
        .map(|m| Name::parse(&m).map_err(|e| e.to_string()))
        .transpose()?
        .map_or(MemberSpec::First, MemberSpec::Name);
    let local = system
        .sysvals
        .as_ref()
        .map_or(0, |v| i64::from(v.zone().offset_at(now())));
    let datfmt = system
        .attrs
        .get(&system.current_job)
        .map_or_else(|| "*YMD".to_string(), |a| a.datfmt.clone());
    let snmp = object_name(qual)?
        .name
        .to_string()
        .trim()
        .eq_ignore_ascii_case(osobjects::snmp::log::JOURNAL);
    let four = matches!(p.upper("OUTFILFMT").as_deref(), Some("*TYPE4" | "*TYPE5"));
    let (store, ctx) = db(system)?;
    with_txn(store, |txn| {
        let jid = typed_id(txn, ctx, qual, jrn::JRN)?;
        let entries = jrn::dspjrn(txn, jid, f).map_err(|e| jrn_err(&e))?;
        if snmp {
            return snmp_outfile(txn, ctx, &target, member, &entries, four, local, &datfmt);
        }
        let longest = entries.iter().map(|e| e.data.len()).max().unwrap_or(0);
        let fmt = acg::type1_definition(longest)?.format;
        let file = if let Ok(id) = file_id(txn, ctx, &target) {
            id
        } else {
            let name = object_name(&target)?;
            let lib = ctx.library_for(txn, &name).map_err(|e| e.to_string())?;
            let n = SqlContext::sys_name(&name.name).map_err(|e| e.to_string())?;
            let def = acg::type1_definition(longest)?;
            let opts = db::file::CreateFileOpts {
                now: now(),
                ..db::file::CreateFileOpts::default()
            };
            db::file::create_pf(txn, lib, n, &def, &opts).map_err(|e| db_err(&e))?
        };
        let records = entries
            .iter()
            .map(|e| acg::type1_record(&fmt, e, local, &datfmt))
            .collect::<Result<Vec<_>, _>>()?;
        let n = db::util::put_records(txn, JOB, file, member, &records, 0x40, now())
            .map_err(|e| db_err(&e))?;
        Ok(format!("{n} entries written to {target}."))
    })
}

/// The SNMP log's outfile (docs/SNMP.md §7): `QSNMP`'s `M`/`SN` entries
/// in `QATOSLOG`'s layout (`OUTFILFMT(*TYPE1)` to `*TYPE3`) or
/// `QATOSLO4`'s (`*TYPE4`, `*TYPE5`); a new file is made in that
/// format.
#[allow(clippy::too_many_arguments)]
fn snmp_outfile(
    txn: &mut store::txn::Txn<'_>,
    ctx: &SqlContext,
    target: &str,
    member: MemberSpec,
    entries: &[jrn::Entry],
    four: bool,
    local: i64,
    datfmt: &str,
) -> Result<String, String> {
    use osobjects::snmp::log as slog;
    let def = slog::definition(four)?;
    let file = if let Ok(id) = file_id(txn, ctx, target) {
        id
    } else {
        let name = object_name(target)?;
        let lib = ctx.library_for(txn, &name).map_err(|e| e.to_string())?;
        let n = SqlContext::sys_name(&name.name).map_err(|e| e.to_string())?;
        let opts = db::file::CreateFileOpts {
            now: now(),
            ..db::file::CreateFileOpts::default()
        };
        db::file::create_pf(txn, lib, n, &def, &opts).map_err(|e| db_err(&e))?
    };
    let records = entries
        .iter()
        .filter(|e| e.code == slog::CODE && e.kind == slog::KIND)
        .map(|e| {
            let h = slog::Heading {
                seq: e.seq,
                code: e.code,
                kind: e.kind,
                at: i64::try_from(e.time).unwrap_or(0) + local,
                datfmt: datfmt.to_string(),
            };
            slog::outfile_record(&def.format, &h, &e.data)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let n = db::util::put_records(txn, JOB, file, member, &records, 0x40, now())
        .map_err(|e| db_err(&e))?;
    Ok(format!("{n} entries written to {target}."))
}

/// `apyjrnchg` (`apply`) or `rmvjrnchg` `LIB/JRN [FILE(LIB/F) FROMENT(n) TOENT(n) CMTBDY(*YES)]`.
pub fn apply(system: &mut System, p: &Params, forward: bool) -> Result<String, String> {
    let qual = p.pos_or(0, "JRN")?;
    let range = db::journal::JrnRange {
        from_seq: p.num("FROMENT")?,
        to_seq: p.num("TOENT")?,
        ..db::journal::JrnRange::default()
    };
    let cmtbdy = p.yes("CMTBDY");
    let file = p.kw("FILE").map(str::to_string);
    let (store, ctx) = db(system)?;
    with_txn(store, |txn| {
        let jid = typed_id(txn, ctx, &qual, jrn::JRN)?;
        let files = match &file {
            Some(f) => Some(vec![file_id(txn, ctx, f)?]),
            None => None,
        };
        let r = if forward {
            db::journal::apyjrnchg(txn, JOB, jid, files.as_deref(), &range, cmtbdy, now())
        } else {
            db::journal::rmvjrnchg(txn, JOB, jid, files.as_deref(), &range, cmtbdy, now())
        }
        .map_err(|e| db_err(&e))?;
        Ok(format!(
            "{} entries {}, {} skipped{}.",
            r.applied,
            if forward { "applied" } else { "removed" },
            r.skipped,
            r.range
                .map_or(String::new(), |(a, b)| format!(" (sequence {a} to {b})"))
        ))
    })
}

/// `strcmtctl [LCKLVL(*CHG|*CS|*ALL)] [DFTJRN(LIB/JRN)] [CMTSCOPE(*JOB|*ACTGRP)]
/// [ACTGRP(name)]`: under `*ACTGRP` the definition belongs to the named
/// activation group, else to the one opening files now.
pub fn strcmtctl(system: &mut System, p: &Params) -> Result<String, String> {
    let lcklvl = match p.upper("LCKLVL").as_deref() {
        None | Some("*CHG") => LckLvl::Chg,
        Some("*CS") => LckLvl::Cs,
        Some("*ALL") => LckLvl::All,
        Some(x) => return Err(format!("LCKLVL({x}) is not *CHG, *CS or *ALL")),
    };
    let dft = p.kw("DFTJRN").map(str::to_string);
    let actgrp = p.upper("ACTGRP");
    let by_group = match p.upper("CMTSCOPE").as_deref() {
        None | Some("*ACTGRP") => true,
        Some("*JOB") => false,
        Some(x) => return Err(format!("CPD0084 CMTSCOPE({x}) is not *ACTGRP or *JOB")),
    };
    let (store, ctx) = db(system)?;
    with_txn(store, |txn| {
        let dft_jrn = match &dft {
            Some(j) => Some(typed_id(txn, ctx, j, jrn::JRN)?),
            None => None,
        };
        // A console command line is the default activation group's, whose
        // definition is the job's.
        let group = actgrp
            .clone()
            .unwrap_or_else(|| ctx.session.opener().to_string());
        let scope = if by_group && group != db::odp::ovrdbf::DFTACTGRP {
            db::cmt::CmtScope::ActGrp(group)
        } else {
            db::cmt::CmtScope::Job
        };
        ctx.session
            .strcmtctl_in(txn, lcklvl, dft_jrn, now(), scope)
            .map_err(|e| db_err(&e))?;
        Ok(
            format!("Commitment control started with LCKLVL({lcklvl:?}).")
                .to_ascii_uppercase()
                .replace("COMMITMENT CONTROL STARTED", "Commitment control started"),
        )
    })
}

/// `commit`.
pub fn commit(system: &mut System) -> Result<String, String> {
    let (store, ctx) = db(system)?;
    with_txn(store, |txn| {
        let cycle = ctx.session.commit(txn, None).map_err(|e| db_err(&e))?;
        sql::exec::cursor::end_of_unit(ctx);
        Ok(if cycle == 0 {
            "Nothing to commit.".to_string()
        } else {
            format!("Commit cycle {cycle} committed.")
        })
    })
}

/// `rollbck`.
pub fn rollbck(system: &mut System) -> Result<String, String> {
    let (store, ctx) = db(system)?;
    with_txn(store, |txn| {
        let r = ctx.session.rollbck(txn, None).map_err(|e| db_err(&e))?;
        sql::exec::cursor::end_of_unit(ctx);
        Ok(format!("Rolled back: {} record changes undone.", r.applied))
    })
}

/// `endcmtctl`.
pub fn endcmtctl(system: &mut System) -> Result<String, String> {
    let (store, ctx) = db(system)?;
    with_txn(store, |txn| {
        let r = ctx.session.endcmtctl(txn, None).map_err(|e| db_err(&e))?;
        Ok(format!(
            "Commitment control ended; {} record changes undone.",
            r.applied
        ))
    })
}

/// `CALLLVL(n)`: the call level the job says issued the command; 0,
/// command level, when typed at a console.
pub fn call_level(p: &Params) -> u32 {
    p.kw("CALLLVL")
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0)
}

/// `ovrdbf FILE(F) [TOFILE(LIB/F) MBR(M) SHARE(*YES) LVLCHK(*NO) INHWRT(*YES)
/// POSITION(*START|*END|*RRN n) SECURE(*YES) OVRSCOPE(*JOB) CALLLVL(n)]`.
pub fn ovrdbf(system: &mut System, p: &Params) -> Result<String, String> {
    let file = p.pos_or(0, "FILE")?;
    let fname = Name::parse(&file).map_err(|e| format!("FILE({file}): {e}"))?;
    let mut o = Override::new(fname);
    if let Some(t) = p.kw("TOFILE") {
        o = o.tofile(FileRef::parse(t).map_err(|e| format!("TOFILE({t}): {e}"))?);
    }
    if let Some(m) = p.upper("MBR") {
        o = o.member(match m.as_str() {
            "*FIRST" => MemberSpec::First,
            "*LAST" => MemberSpec::Last,
            "*ALL" => MemberSpec::All,
            other => {
                MemberSpec::Name(Name::parse(other).map_err(|e| format!("MBR({other}): {e}"))?)
            }
        });
    }
    if let Some(s) = p.upper("SHARE") {
        o = o.share(s == "*YES");
    }
    if let Some(l) = p.upper("LVLCHK") {
        o = o.lvlchk(l == "*YES");
    }
    if let Some(i) = p.upper("INHWRT") {
        o = o.inhwrt(i == "*YES");
    }
    if let Some(pos) = p.upper("POSITION") {
        let words: Vec<&str> = pos.split_whitespace().collect();
        o = o.position(match words.as_slice() {
            ["*START"] => Position::Start,
            ["*END"] => Position::End,
            ["*RRN", n] => Position::Rrn(
                n.parse()
                    .map_err(|_| format!("POSITION({pos}): a record number is needed"))?,
            ),
            _ => return Err(format!("POSITION({pos}) is not *START, *END or *RRN n")),
        });
    }
    if p.upper("SECURE").as_deref() == Some("*YES") {
        o = o.secure();
    }
    match p.upper("OVRSCOPE").as_deref() {
        None | Some("*ACTGRPDFN" | "*CALLLVL") => {}
        Some("*JOB") => o = o.scope("*JOB"),
        Some(s) => return Err(format!("CPD0084 OVRSCOPE({s}) is not valid")),
    }
    o = o.level(call_level(p));
    let (_, ctx) = db(system)?;
    ctx.session.ovrdbf(o);
    Ok(format!(
        "Override of {file} in effect ({} total).",
        ctx.session.overrides().len()
    ))
}

/// `dltovr FILE(F|*ALL) [LVL(*|*JOB) CALLLVL(n)]`, or `dltovr ENDLVL(n)`
/// from the job when call level `n` returned. Message file overrides
/// go with the database and printer ones.
pub fn dltovr(system: &mut System, p: &Params) -> Result<String, String> {
    if let Some(n) = p.kw("ENDLVL") {
        let level: u32 = n
            .trim()
            .parse()
            .map_err(|_| format!("CPD0084 ENDLVL({n}) is not valid"))?;
        let (_, ctx) = db(system)?;
        let k = ctx.session.end_level(level);
        let k = k + super::prtf::end_level(system, level) + super::dspf::end_level(system, level);
        let before = system.svc.msgf_overrides.len();
        system.svc.msgf_overrides.retain(|o| o.level < level);
        let k = k + before - system.svc.msgf_overrides.len();
        return Ok(format!("{k} override(s) deleted."));
    }
    let file = p.pos_or(0, "FILE")?;
    let level = call_level(p);
    let every_level = matches!(p.upper("LVL").as_deref(), Some("*JOB" | "*ALL"));
    let fname = if file.eq_ignore_ascii_case("*ALL") {
        None
    } else {
        Some(Name::parse(&file).map_err(|e| format!("FILE({file}): {e}"))?)
    };
    let (_, ctx) = db(system)?;
    let n = if every_level {
        ctx.session.dltovr(fname)
    } else {
        ctx.session.dltovr_at(fname, level)
    };
    let n = n + super::prtf::dltovr(system, &file, (!every_level).then_some(level));
    let n = n + super::dspf::dltovr(system, &file, (!every_level).then_some(level));
    let before = system.svc.msgf_overrides.len();
    system.svc.msgf_overrides.retain(|o| {
        (!every_level && o.level != level)
            || (!file.eq_ignore_ascii_case("*ALL") && !o.file.eq_ignore_ascii_case(&file))
    });
    let n = n + before - system.svc.msgf_overrides.len();
    Ok(format!("{n} override(s) deleted."))
}

/// `ovrmsgf MSGF(F) TOMSGF(LIB/F) [SECURE(*YES)] [CALLLVL(n)]`.
pub fn ovrmsgf(system: &mut System, p: &Params) -> Result<String, String> {
    let file = p.pos_or(0, "MSGF")?.to_ascii_uppercase();
    Name::parse(&file).map_err(|e| format!("CPD0078 MSGF({file}): {e}"))?;
    let to = p.pos_or(1, "TOMSGF")?.to_ascii_uppercase();
    let (lib, name) = to
        .split_once('/')
        .map_or(("*LIBL", to.as_str()), |(l, n)| (l, n));
    Name::parse(name).map_err(|e| format!("CPD0078 TOMSGF({to}): {e}"))?;
    let level = call_level(p);
    let table = &mut system.svc.msgf_overrides;
    table.retain(|o| o.file != file || o.level != level);
    table.push(super::MsgfOvr {
        file: file.clone(),
        to: (lib.to_string(), name.to_string()),
        level,
        secure: p.upper("SECURE").as_deref() == Some("*YES"),
    });
    Ok(format!(
        "Override of message file {file} in effect ({} message file override(s)).",
        table.len()
    ))
}

/// `agend ACTGRP(name) OPTION(*NORMAL|*ABNORMAL)`: the job says a named
/// activation group ended: its overrides go, its commitment definition
/// commits (`*NORMAL`) or rolls back and ends.
pub fn agend(system: &mut System, p: &Params) -> Result<String, String> {
    let name = p.pos_or(0, "ACTGRP")?.to_ascii_uppercase();
    let normal = p.upper("OPTION").as_deref() != Some("*ABNORMAL");
    let (store, ctx) = db(system)?;
    ctx.session.reclaim(&name);
    with_txn(store, |txn| {
        let ended = ctx.session.end_actgrp_in(txn, &name, normal);
        ctx.session.reclaim_in(txn, &name);
        // What was undone stays undone: the transaction is kept.
        Ok(ended.map_or_else(
            |e| format!("activation group {name}: {e}"),
            |()| String::new(),
        ))
    })
}

/// `AUT()` of `CRTJRN` and `CRTJRNRCV`: `*LIBCRTAUT` (the default) keeps
/// what the library gave; `*EXCLUDE`, `*USE`, `*CHANGE` or `*ALL` set
/// `*PUBLIC`.
fn public(txn: &mut store::Txn<'_>, id: store::obj::ObjectId, p: &Params) -> Result<(), String> {
    let Some(aut) = p.upper("AUT").filter(|a| a != "*LIBCRTAUT") else {
        return Ok(());
    };
    let a = sec::auth::bits::Auth::parse(&[aut.as_str()], false)
        .map_err(|e| format!("CPD0084 AUT({aut}): {e}"))?;
    sec::auth::grant::set_public(txn, id, Some(a)).map_err(|e| e.to_string())
}

/// The entry as RCVJRNE and the outfiles show it: a record-level
/// entry's data is the record image's bytes.
fn as_shown(e: &jrn::Entry) -> jrn::Entry {
    let mut e = e.clone();
    if e.code == b'R'
        && let Ok(img) = jrn::RecordImage::decode(&e.data)
    {
        e.data = img.record;
    }
    e
}

/// `RCVJRNE`'s entries: `line` is the `dspjrn` filter; each matching
/// entry as a `*TYPE1` record (`QJORDJE`'s layout), and the last
/// sequence number seen (0 for none).
pub fn type1_entries(system: &mut System, line: &str) -> Result<(Vec<Vec<u8>>, u64), String> {
    let p = Params::parse(line);
    let qual = p.pos_or(0, "JRN")?;
    let f = filter(&p)?;
    let local = system
        .sysvals
        .as_ref()
        .map_or(0, |v| i64::from(v.zone().offset_at(now())));
    let datfmt = system
        .attrs
        .get(&system.current_job)
        .map_or_else(|| "*YMD".to_string(), |a| a.datfmt.clone());
    let (store, ctx) = db(system)?;
    with_txn(store, |txn| {
        let jid = typed_id(txn, ctx, &qual, jrn::JRN)?;
        let entries = jrn::dspjrn(txn, jid, &f).map_err(|e| jrn_err(&e))?;
        let shown: Vec<jrn::Entry> = entries.iter().map(as_shown).collect();
        let longest = shown.iter().map(|e| e.data.len()).max().unwrap_or(0);
        let fmt = acg::type1_definition(longest)?.format;
        let last = shown.last().map_or(0, |e| e.seq);
        let records = shown
            .iter()
            .map(|e| acg::type1_record(&fmt, e, local, &datfmt))
            .collect::<Result<Vec<_>, _>>()?;
        Ok((records, last))
    })
}

/// One change `CMPJRNIMG` compares: the record number, the sequence
/// numbers and the images.
struct Change {
    rrn: u64,
    seqs: (u64, u64),
    before: Vec<u8>,
    after: Vec<u8>,
}

/// A change with its differing byte runs: offset from 1, before, after.
pub struct Compared {
    /// The record number.
    pub rrn: u64,
    /// The two entries' sequence numbers.
    pub seqs: (u64, u64),
    /// The runs that differ.
    pub runs: Vec<(usize, Vec<u8>, Vec<u8>)>,
}

/// `CMPJRNIMG FILE() MBR() CMPOPT() RCDNBR()`: the journal the file is
/// journaled to, its `R` entries for the member compared; the changes
/// that differ and how many entries were compared.
pub fn cmpjrnimg(
    system: &mut System,
    (file, mbr): (&str, &str),
    after_only: bool,
    rcdnbr: Option<u64>,
) -> Result<(Vec<Compared>, usize), String> {
    let (store, ctx) = db(system)?;
    with_txn(store, |txn| {
        let fid = file_id(txn, ctx, file)?;
        let desc = db::file::describe(txn, fid).map_err(|e| db_err(&e))?;
        if desc.attr.journal == store::obj::ObjectId::NONE {
            return Err(format!("CPF7060 {file}"));
        }
        let name = object_name(file)?;
        let lib = match name.schema.as_ref() {
            Some(s) => Some(Name::parse(&s.value).map_err(|e| e.to_string())?),
            None => None,
        };
        let member = if mbr.is_empty() || mbr == "*FIRST" {
            None
        } else {
            Some(Name::parse(mbr).map_err(|e| e.to_string())?)
        };
        let f = Filter {
            object: Some((
                lib,
                Name::parse(&name.name.value).map_err(|e| e.to_string())?,
                member,
            )),
            codes: vec![b'R'],
            ..Filter::default()
        };
        let entries = jrn::dspjrn(txn, desc.attr.journal, &f).map_err(|e| jrn_err(&e))?;
        let mut changes = Vec::new();
        let mut compared = 0;
        let mut last_after: std::collections::HashMap<u64, (u64, Vec<u8>)> =
            std::collections::HashMap::new();
        let mut pending: Option<(u64, u64, Vec<u8>)> = None;
        for e in &entries {
            let img = as_shown(e).data;
            match &e.kind {
                b"UB" => pending = Some((e.count, e.seq, img)),
                b"UP" => {
                    compared += 1;
                    if after_only {
                        if rcdnbr.is_none_or(|n| n == e.count)
                            && let Some((s, prev)) = last_after.get(&e.count)
                        {
                            changes.push(Change {
                                rrn: e.count,
                                seqs: (*s, e.seq),
                                before: prev.clone(),
                                after: img.clone(),
                            });
                        }
                    } else if let Some((rrn, s, before)) = pending.take()
                        && rrn == e.count
                        && rcdnbr.is_none_or(|n| n == rrn)
                    {
                        changes.push(Change {
                            rrn,
                            seqs: (s, e.seq),
                            before,
                            after: img.clone(),
                        });
                    }
                    last_after.insert(e.count, (e.seq, img));
                }
                b"PT" | b"PX" => {
                    last_after.insert(e.count, (e.seq, img));
                }
                _ => {}
            }
        }
        let out = changes
            .into_iter()
            .map(|c| {
                let n = c.before.len().max(c.after.len());
                let mut runs = Vec::new();
                let mut i = 0;
                while i < n {
                    if c.before.get(i) == c.after.get(i) {
                        i += 1;
                        continue;
                    }
                    let start = i;
                    while i < n && c.before.get(i) != c.after.get(i) {
                        i += 1;
                    }
                    let part = |b: &[u8]| b.get(start..i.min(b.len())).unwrap_or(&[]).to_vec();
                    runs.push((start + 1, part(&c.before), part(&c.after)));
                }
                Compared {
                    rrn: c.rrn,
                    seqs: c.seqs,
                    runs,
                }
            })
            .filter(|c| !c.runs.is_empty())
            .collect();
        Ok((out, compared))
    })
}
