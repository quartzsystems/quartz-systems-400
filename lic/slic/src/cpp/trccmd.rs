// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `TRCCNN` and `TRCTCPAPP` over the traces of `stgsvc::nettrace`. Both
//! need `*SERVICE` or the `QIBM_SERVICE_TRACE` function (`CPF39A8`,
//! `TCP4583` otherwise) and write an `ST` audit entry for each setting
//! (`docs/SECURITY.md`, `AuditST`). The listings go to `QSYSPRT` or, for
//! `TRCCNN OUTPUT(*STMF)`, a stream file. What QS/400 does not do is
//! refused with `CPD0084` naming the parameter (`docs/TCPIP.md`,
//! "Diagnostic commands").

use cmd::Value;
use cmd::block::Parms;
use ifs::Errno;
use ifs::client::{IfsClient, write_all};
use ifs::ops::OpenArgs;
use ifs::ops::flags::{O_CCSID, O_CREAT, O_EXCL, O_TRUNC, O_WRONLY};
use nettools::msg::{Kind, Msg};
use nettools::trace::app::{self, App, NetAdr, Watch};
use nettools::trace::cnn::{Status, Table, TrcType};
use nettools::trace::filter::Filter;
use nettools::trace::listing::{self, Format};
use nettools::trace::msg::{self as tmsg, why};
use stg::proto::{CmdMsg, CmdReply};

use crate::ipl::system::System;
use crate::stgsvc::nettrace as nt;

/// A message and its substitution data.
type Out = (Msg, Vec<u8>);

/// Run `TRCCNN` or `TRCTCPAPP`; `None` for another command.
pub fn run(system: &mut System, name: &str, parms: &Parms) -> Option<CmdReply> {
    let r = match name {
        "TRCCNN" => trccnn(system, parms),
        "TRCTCPAPP" => trctcpapp(system, parms),
        _ => return None,
    };
    Some(match r {
        Ok(msgs) => reply(&msgs),
        Err(m) => escape(&m),
    })
}

/// `*SERVICE` or `QIBM_SERVICE_TRACE`; `refused` otherwise.
fn authorized(system: &mut System, what: &str, refused: Msg) -> Result<(), Out> {
    let Some(session) = sec::guard::current() else {
        return Ok(());
    };
    let p = session.borrow().principal.clone();
    if p.has(sec::profile::SpecialAuth::SERVICE)
        || crate::stgsvc::security::function_allowed(system, "QIBM_SERVICE_TRACE")
    {
        return Ok(());
    }
    p.require(sec::profile::SpecialAuth::SERVICE, what)
        .map_err(|_| (refused, Vec::new()))
}

/// The user the command runs as.
fn user() -> String {
    sec::guard::current().map_or_else(
        || "QSECOFR".to_string(),
        |s| s.borrow().principal.user.clone(),
    )
}

/// The job, `number/user/name`.
fn job(system: &System) -> String {
    system.jobs.get(system.current_job).map_or_else(
        || format!("{:06}", system.current_job),
        |j| format!("{:06}/{}/{}", j.number, j.user, j.name),
    )
}

/// An `ST` entry: function `func`, the trace setting `trci`.
pub(crate) fn audit(func: &str, trci: &str, set: &[(&'static str, &str)]) {
    let mut e = sec::audit::Event::new(sec::audit::Kind::St)
        .set("ETYP", "A")
        .set("FUNC", func)
        .set("TRCI", trci);
    for (k, v) in set {
        e = e.set(k, *v);
    }
    sec::audit::record(e.by(&user()));
}

fn unsupported(kwd: &str, why: &str) -> Out {
    (tmsg::not_allowed(kwd, why), data(&[(kwd, 10)]))
}

fn data(parts: &[(&str, usize)]) -> Vec<u8> {
    cmd::error::data(parts)
}

/// A value without quotes, upper case.
fn word(v: Option<&Value>) -> String {
    v.map(Value::source)
        .unwrap_or_default()
        .trim()
        .trim_matches('\'')
        .trim()
        .to_ascii_uppercase()
}

/// A text value without its quotes, blank for none.
fn plain(v: Option<&Value>) -> String {
    match v {
        Some(Value::Char(s)) => s.trim().to_string(),
        Some(other) => other.source().trim().trim_matches('\'').trim().to_string(),
        None => String::new(),
    }
}

/// A parameter given with a value other than `none`.
fn given(parms: &Parms, kwd: &str, none: &[&str]) -> bool {
    let v = parms.name(kwd);
    parms.specified(kwd) && !v.is_empty() && !none.contains(&v.as_str())
}

// --- TRCCNN

fn trccnn(system: &mut System, parms: &Parms) -> Result<Vec<Out>, Out> {
    authorized(system, "TRCCNN", tmsg::cnn_not_auth())?;
    match parms.name("SET").as_str() {
        "*ON" | "ON" => cnn_on(system, parms),
        "*OFF" | "OF" => cnn_off(system, parms),
        "*END" | "CN" => {
            let name = parms.text("TRCTBL");
            let t = nt::cnn_take(&name).map_err(|m| (m, data(&[(&name, 10)])))?;
            audit("TC", "E", &[("ONAM", &t.name)]);
            Ok(vec![(tmsg::cnn_ended(&t.name), data(&[(&t.name, 10)]))])
        }
        // BLOCKED(netdiag): SET(*FORMAT) needs a trace kept as a spooled file.
        _ => Err(unsupported("SET", why::FORMAT)),
    }
}

/// `SIZE` in bytes: `*MAX` 1 GiB, `*MIN` 128 KiB, else units of KB or MB.
fn size(parms: &Parms) -> Result<u64, Out> {
    const MAX: u64 = 1 << 30;
    let e = parms.elems("SIZE");
    let first = word(e.first().copied().flatten());
    let n = match first.as_str() {
        "*MAX" | "-1" => return Ok(MAX),
        "*MIN" | "-2" => return Ok(128 * 1024),
        // The default, 16000, is a special value of its own: it comes
        // through the parameter block as 0.
        "" | "0" => 16_000,
        t => t.parse::<u64>().ok().filter(|n| *n > 0).unwrap_or(16_000),
    };
    let unit = match word(e.get(1).copied().flatten()).as_str() {
        "*MB" | "2" => 1024 * 1024,
        _ => 1024,
    };
    let bytes = n.saturating_mul(unit);
    if bytes > MAX {
        return Err(unsupported("SIZE", why::SIZE));
    }
    Ok(bytes)
}

/// `TCPDTA`'s elements as a filter.
fn filter(parms: &Parms) -> Result<Filter, Out> {
    let e = parms.elems("TCPDTA");
    let at = |i: usize| e.get(i).copied().flatten();
    let ports = |i: usize| -> Vec<String> {
        at(i)
            .map(Value::items)
            .unwrap_or_default()
            .into_iter()
            .map(|v| word(Some(v)))
            .collect()
    };
    let (lp, rp) = (ports(1), ports(2));
    let lp: Vec<&str> = lp.iter().map(String::as_str).collect();
    let rp: Vec<&str> = rp.iter().map(String::as_str).collect();
    Filter::parse(
        &word(at(0)),
        &lp,
        &rp,
        &plain(at(3)),
        &plain(at(4)),
        &word(at(5)),
    )
    .map_err(|err| unsupported("TCPDTA", &why::filter(&err)))
}

fn cnn_on(system: &mut System, parms: &Parms) -> Result<Vec<Out>, Out> {
    let mut types = Vec::new();
    for v in parms.list("TRCTYPE") {
        let t = TrcType::parse(&word(Some(v))).ok_or_else(|| unsupported("TRCTYPE", why::SSL))?;
        if t == TrcType::Ssl {
            // BLOCKED(netdiag): the TLS stack has no tap for plain data yet.
            return Err(unsupported("TRCTYPE", why::SSL));
        }
        types.push(t);
    }
    if types.is_empty() {
        types.push(TrcType::Ip);
    }
    for kwd in [
        "WCHMSG",
        "WCHMSGQ",
        "WCHJOB",
        "WCHLICLOG",
        "WCHPAL",
        "WCHTIMO",
    ] {
        if given(parms, kwd, &["*NONE", "NONE", "*", "*NOMAX", "0"]) {
            return Err(unsupported(kwd, why::WATCH));
        }
    }
    for kwd in ["TRCPGM", "TRCPGMITV", "RUNPTY"] {
        if given(parms, kwd, &["*NONE", "0", "25"]) {
            return Err(unsupported(kwd, why::TRCPGM));
        }
    }
    let wrap = !matches!(parms.name("TRCFULL").as_str(), "*STOPTRC" | "S");
    let bytes = size(parms)?;
    let f = filter(parms)?;
    let name = parms.text("TRCTBL");
    let ty: Vec<&str> = types.iter().map(|t| t.name()).collect();
    let t = Table::new(
        &name,
        types.clone(),
        wrap,
        bytes,
        f,
        &user(),
        &job(system),
        nt::now_us(),
    );
    // The name the table got (`*GEN` makes one).
    let (made, m) = nt::cnn_start(t).map_err(|m| (m, data(&[(&name, 10)])))?;
    audit("TC", "A", &[("ONAM", &made), ("ETRC", &ty.join(""))]);
    Ok(vec![(m, data(&[(&made, 10)]))])
}

/// `FMTDTA` and `CCSID`.
fn format(parms: &Parms) -> Result<Format, Out> {
    let fmtdta = parms
        .int("FMTDTA")
        .filter(|n| *n > 0)
        .and_then(|n| u32::try_from(n).ok());
    let ccsid = match parms.name("CCSID").as_str() {
        "*ASCII" => 819,
        "*EBCDIC" | "" => 37,
        t => t.parse::<u16>().unwrap_or(37),
    };
    if !listing::shows(ccsid) {
        return Err(unsupported("CCSID", why::CCSID));
    }
    Ok(Format { fmtdta, ccsid })
}

fn cnn_off(system: &mut System, parms: &Parms) -> Result<Vec<Out>, Out> {
    let to_stmf = matches!(parms.name("OUTPUT").as_str(), "*STMF" | "F");
    let fmt = if to_stmf {
        Format::default()
    } else {
        format(parms)?
    };
    let name = parms.text("TRCTBL");
    let t = nt::cnn_take(&name).map_err(|m| (m, data(&[(&name, 10)])))?;
    let off = nt::offset(system, t.started);
    let lines = listing::listing(&t, fmt, off);
    let mut out = Vec::new();
    if t.status != Status::Active {
        let cause = t.failure.clone().unwrap_or_else(|| "*STOPTRC".into());
        out.push((
            tmsg::cnn_stopped(&t.name, &cause),
            data(&[(&t.name, 10), ("", 4)]),
        ));
    }
    let to = if to_stmf {
        let e = parms.elems("TOSTMF");
        let path = plain(e.first().copied().flatten());
        let replace = matches!(word(e.get(1).copied().flatten()).as_str(), "*YES" | "Y");
        let mut text = lines.join("\n");
        text.push('\n');
        write_stmf(system, &path, text.as_bytes(), 1208, replace)?;
        path
    } else {
        crate::svc::security::print_as(system, "QSYSPRT", "TRCCNN", &lines, false)
            .map_err(|e| (tmsg::write_failed(&e), data(&[(&t.name, 10), ("", 4)])))?;
        "QSYSPRT".to_string()
    };
    audit("TC", "O", &[("ONAM", &t.name)]);
    out.push((tmsg::cnn_written(&t.name, &to), data(&[(&t.name, 10)])));
    Ok(out)
}

/// Write `bytes` to the stream file `path` as the job, tagged `ccsid`;
/// `CPFA0A0` when it exists and `replace` is false.
pub(crate) fn write_stmf(
    system: &mut System,
    path: &str,
    bytes: &[u8],
    ccsid: u32,
    replace: bool,
) -> Result<(), Out> {
    let excl = if replace { O_TRUNC } else { O_EXCL };
    super::stmf::with_job(system, |c: &dyn IfsClient| {
        let fd = c.open(
            path,
            OpenArgs::new(O_WRONLY | O_CREAT | O_CCSID | excl)
                .mode(0o644)
                .conv(ccsid),
        )?;
        let w = write_all(c, fd, bytes);
        let _ = c.close(fd);
        w
    })
    .map_err(|e: Errno| {
        if e == Errno::EEXIST {
            let b = ccsid::to_ebcdic(path).unwrap_or_default();
            let mut d = u32::try_from(b.len()).unwrap_or(0).to_be_bytes().to_vec();
            d.extend(b);
            (tmsg::dump_exists(path), d)
        } else {
            let why = format!("{path}: {}", e.text());
            (tmsg::write_failed(&why), data(&[("", 10), ("", 4)]))
        }
    })
}

// --- TRCTCPAPP

/// The application's name as its messages carry it (`*CHAR 9`).
fn app_data(a: App) -> Vec<u8> {
    data(&[(a.name(), 9)])
}

fn trctcpapp(system: &mut System, parms: &Parms) -> Result<Vec<Out>, Out> {
    authorized(system, "TRCTCPAPP", tmsg::app_not_auth())?;
    let text = parms.name("APP");
    let a = App::parse(&text).ok_or_else(|| unsupported("APP", why::APP_PARM))?;
    if !a.wired() {
        return Err((tmsg::app_not_here(a.name()), Vec::new()));
    }
    let set = parms.name("SET");
    match set.as_str() {
        "*OFF" => {
            let t = nt::app_take(a).map_err(|m| (m, app_data(a)))?;
            let title = app::title(a, &parms.text("TITLE"));
            let lines = app::listing(&t, &title, nt::offset(system, t.started));
            crate::svc::security::print_as(system, "QSYSPRT", "TRCTCPAPP", &lines, false)
                .map_err(|e| (tmsg::write_failed(&e), data(&[("", 10), ("", 4)])))?;
            audit("TA", "O", &[("TAPP", a.name())]);
            Ok(vec![(tmsg::app_printed(a.name()), app_data(a))])
        }
        "*END" => {
            nt::app_take(a).map_err(|m| (m, app_data(a)))?;
            audit("TA", "E", &[("TAPP", a.name())]);
            Ok(vec![(tmsg::app_ended(a.name()), app_data(a))])
        }
        "*CHK" => {
            audit("TA", "C", &[("TAPP", a.name())]);
            Ok(vec![(nt::app_check(a), app_data(a))])
        }
        _ => app_on(parms, a),
    }
}

/// `RMTNETADR` or `LCLNETADR`: `None` when not given.
fn netadr(parms: &Parms, kwd: &str) -> Result<Option<NetAdr>, Out> {
    if !parms.specified(kwd) {
        return Ok(None);
    }
    let e = parms.elems(kwd);
    let at = |i: usize| e.get(i).copied().flatten();
    if word(at(0)) == "*UNIX" {
        return Err(unsupported(kwd, why::APP_PARM));
    }
    let addr = plain(at(1));
    if addr.is_empty() {
        return Ok(None);
    }
    NetAdr::parse(&addr, &word(at(2)), &word(at(3)))
        .map(Some)
        .map_err(|m| {
            let d = data(&[(&addr, 15)]);
            (m, d)
        })
}

fn app_on(parms: &Parms, a: App) -> Result<Vec<Out>, Out> {
    if parms
        .list("ADLTRC")
        .iter()
        .any(|v| word(Some(v)) != "*NONE")
    {
        return Err(unsupported("ADLTRC", why::ADLTRC));
    }
    if given(parms, "TRCPGM", &["*NONE"]) {
        return Err(unsupported("TRCPGM", why::TRCPGM));
    }
    for kwd in [
        "WCHMSG",
        "WCHMSGQ",
        "WCHJOB",
        "WCHLICLOG",
        "WCHPAL",
        "WCHTIMO",
        "TRCPGMITV",
        "RUNPTY",
    ] {
        if given(parms, kwd, &["*NONE", "NONE", "*", "*NOMAX", "0", "25"]) {
            return Err(unsupported(kwd, why::WATCH));
        }
    }
    for kwd in [
        "MAILADR",
        "HOST",
        "DEVD",
        "DEVTYPE",
        "TRCPNT",
        "ARGLIST",
        "VPNSVR",
        "CERTTYPE",
        "DNS",
        "PPPCNNPRF",
        "TCPTRCDTA",
        "QOSTRCTYPE",
        "HTTPSVR",
        "INSTANCE",
        "TRCLVL",
        "PKTTRCPNT",
        "CFGOBJ",
        "CFGTYPE",
        "JOB",
    ] {
        if given(
            parms,
            kwd,
            &["*ALL", "*NO", "*", "*PPPALL", "*ERROR", "*TRAFFIC"],
        ) {
            return Err(unsupported(kwd, why::APP_PARM));
        }
    }
    let user_given = plain(parms.get("USER"));
    let watch = Watch {
        user: (!user_given.is_empty()).then(|| user_given.to_ascii_uppercase()),
        remote: netadr(parms, "RMTNETADR")?,
        local: netadr(parms, "LCLNETADR")?,
    };
    let mb = parms
        .int("MAXSTG")
        .filter(|n| *n > 0)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or_else(|| a.default_maxstg());
    let wrap = parms.name("TRCFULL") != "*STOPTRC";
    let me = user();
    let t = app::Trace::new(a, watch, mb, wrap, &me, nt::now_us());
    let m = nt::app_on(t).map_err(|m| (m, app_data(a)))?;
    audit(
        "TA",
        "A",
        &[
            ("TAPP", a.name()),
            ("TPRF", &user_given.to_ascii_uppercase()),
        ],
    );
    Ok(vec![(m, app_data(a))])
}

fn kind_code(k: Kind) -> u8 {
    match k {
        Kind::Info => 1,
        Kind::Comp => 4,
        Kind::Diag => 5,
        Kind::Escape => 7,
    }
}

fn reply(msgs: &[Out]) -> CmdReply {
    let text = msgs.iter().fold(String::new(), |mut s, (m, _)| {
        s.push_str(&m.line());
        s.push('\n');
        s
    });
    CmdReply {
        text,
        messages: msgs
            .iter()
            .map(|(m, d)| CmdMsg {
                msgid: m.id.into(),
                kind: kind_code(m.kind),
                data: d.clone(),
            })
            .collect(),
        ..CmdReply::default()
    }
}

fn escape((m, d): &Out) -> CmdReply {
    CmdReply {
        text: format!("{}\n", m.line()),
        escape: Some(CmdMsg {
            msgid: m.id.into(),
            kind: 7,
            data: d.clone(),
        }),
        ..CmdReply::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_lose_their_quotes() {
        assert_eq!(word(Some(&Value::Char("'*tcp'".into()))), "*TCP");
        assert_eq!(plain(Some(&Value::Char("/tmp/x.txt".into()))), "/tmp/x.txt");
        assert_eq!(plain(None), "");
    }
}
