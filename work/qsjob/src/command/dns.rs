// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The DNS tools in the job, `QDNS`'s processing programs: `QTOBLOOKUP`
//! (`NSLOOKUP`, `STRDNSQRY`), `QTOBDIG` (`DIG`, `STRDIGQRY`), `QTOBHOST`
//! (`HOST`, `STRHOSTQRY`) and `QTOBUPDATE` (`NSUPDATE`, `RUNDNSUPD`).
//! As IBM's do, each builds the tool's command line from the values its
//! parameters map to and runs it (`nettools::dns::run`); the output
//! goes to the terminal display, a spooled file in batch, or `TOSTMF`.
//! The name servers and search list are `CHGTCPDMN`'s.

use std::net::SocketAddr;

use cmd::Resolved;
use cmd::block::Parms;
use ifs::client::{IfsClient, read_all, write_all};
use ifs::ops::OpenArgs;
use ifs::ops::flags::{O_CCSID, O_CREAT, O_RDONLY, O_TEXT_CREAT, O_TEXTDATA, O_TRUNC, O_WRONLY};
use mi::Job;
use nettools::dns::dig::when;
use nettools::dns::run::{self as tools, Env, Run};
use qir::MsgType;
use stg::Client;
use stg::remote::RemoteIfs;
use stg::tcp::{TcpOp, TcpReply};
use tcpcfg::resolver::HostConfig;

use super::{Fail, parms_of};
use crate::console::host::Host;

/// The DNS commands; `None` for another command.
pub fn run(job: &mut Job, host: &Host, r: &Resolved) -> Option<Result<String, Fail>> {
    let p = parms_of(r);
    Some(match r.name.as_str() {
        "DIG" | "STRDIGQRY" => dig(job, host, r, &p),
        "HOST" | "STRHOSTQRY" => host_cmd(job, host, r, &p),
        "NSLOOKUP" | "STRDNSQRY" => nslookup(job, host, r, &p),
        "NSUPDATE" | "RUNDNSUPD" => nsupdate(job, host, r, &p),
        _ => return None,
    })
}

/// The job's view of the outside: `CHGTCPDMN`'s servers and search
/// list, the clock, the IFS.
struct JobEnv<'a> {
    host: &'a Host,
    cfg: HostConfig,
}

impl<'a> JobEnv<'a> {
    fn new(host: &'a Host) -> Self {
        let cfg = match host.link.borrow_mut().with(|l| l.tcp(TcpOp::HostConfig)) {
            TcpReply::HostConfig { cfg } => cfg,
            _ => HostConfig::default(),
        };
        Self { host, cfg }
    }
}

impl Env for JobEnv<'_> {
    fn servers(&self) -> Vec<SocketAddr> {
        self.cfg
            .dns
            .iter()
            .map(|a| SocketAddr::new(*a, self.cfg.port))
            .collect()
    }

    fn search(&self) -> Vec<String> {
        if self.cfg.dmn_sch_list.is_empty() && !self.cfg.dmn_name.is_empty() {
            return vec![self.cfg.dmn_name.clone()];
        }
        self.cfg.dmn_sch_list.clone()
    }

    fn now(&self) -> u64 {
        self.host.link.borrow_mut().with(Client::now).unix
    }

    fn when(&self) -> String {
        let n = self.host.link.borrow_mut().with(Client::now);
        when(n.unix, n.offset_min)
    }

    fn read(&mut self, path: &str) -> Result<String, String> {
        let c = RemoteIfs::new(self.host.link.clone());
        let fd = c
            .open(
                path,
                OpenArgs::new(O_RDONLY | O_TEXTDATA | O_CCSID).conv(UTF8),
            )
            .map_err(|e| format!("{path}: {}", e.text()))?;
        let r = read_all(&c, fd).map_err(|e| format!("{path}: {}", e.text()));
        let _ = c.close(fd);
        r.map(|b| String::from_utf8_lossy(&b).into_owned())
    }
}

/// Stream files are read and written as UTF-8.
const UTF8: u32 = 1208;

/// `*CHAR *VARY 2` message data.
fn vary(s: &str) -> Vec<u8> {
    let b = ccsid::to_ebcdic(s).unwrap_or_default();
    let mut v = u16::try_from(b.len()).unwrap_or(0).to_be_bytes().to_vec();
    v.extend_from_slice(&b);
    v
}

/// A `QTOBMSGF` message's first-level text with its data.
fn text_of(id: &str, data: &[u8]) -> String {
    msgf::source::product_files()
        .into_iter()
        .find(|(_, _, f)| f.name == "QTOBMSGF")
        .and_then(|(_, _, f)| f.find(id).map(|d| format!("{id} {}", d.format(data))))
        .unwrap_or_else(|| id.to_string())
}

/// A `QTOBMSGF` escape.
fn escape(id: &str, data: Vec<u8>) -> Fail {
    Fail {
        msgid: id.to_string(),
        text: text_of(id, &data),
        data,
    }
}

/// `DNS0001`: a value QS/400 does not implement.
fn unsupported(kwd: &str, value: &str) -> Fail {
    let mut d = vary(kwd);
    d.extend(vary(value));
    escape("DNS0001", d)
}

/// A parameter's value as its special value maps it (`+short`, `-x`);
/// empty for one that maps to blanks.
fn word(p: &Parms, kwd: &str) -> String {
    p.text(kwd).trim().to_string()
}

/// A path parameter: empty for `*NONE` and `*STDOUT`.
fn path(p: &Parms, kwd: &str) -> String {
    let t = word(p, kwd);
    if t.starts_with('*') { String::new() } else { t }
}

fn push(args: &mut Vec<String>, w: &str) {
    if !w.is_empty() {
        args.push(w.to_string());
    }
}

/// `DIG`'s parameters as `dig`'s command line.
#[allow(clippy::too_many_lines)]
fn dig_args(p: &Parms) -> Result<Vec<String>, Fail> {
    if word(p, "SIGCHASE").starts_with('+') {
        return Err(unsupported("SIGCHASE", "*YES"));
    }
    if word(p, "TOPDOWN").starts_with('+') {
        return Err(unsupported("TOPDOWN", "*YES"));
    }
    let trusted = path(p, "TRUSTEDKEY");
    if !trusted.is_empty() {
        return Err(unsupported("TRUSTEDKEY", &trusted));
    }
    let aa = word(p, "SETAAFLAG");
    if !aa.is_empty() && !matches!(aa.as_str(), "+aaonly" | "+noaaonly") {
        return Err(unsupported("SETAAFLAG", &aa));
    }
    let mut a = Vec::new();
    let name = word(p, "HOSTNAME");
    let reverse = word(p, "REVERSE");
    if reverse.is_empty() {
        push(&mut a, &name);
        a.push("-t".into());
        a.push(word(p, "TYPE"));
    } else {
        for w in reverse.split_whitespace() {
            a.push(w.to_string());
        }
        a.push(name);
        if p.specified("TYPE") {
            a.push("-t".into());
            a.push(word(p, "TYPE"));
        }
    }
    a.push("-c".into());
    a.push(word(p, "CLASS"));
    let server = word(p, "DMNNAMSVR");
    if !server.eq_ignore_ascii_case("*CFG") && !server.is_empty() {
        a.push(format!("@{server}"));
    }
    let port = p.int("PORT").unwrap_or(53);
    if port != 53 {
        a.push("-p".into());
        a.push(port.to_string());
    }
    a.push(format!("+time={}", p.int("TIMEOUT").unwrap_or(5)));
    push(&mut a, &word(p, "USEDMNSCHL"));
    let list = word(p, "DMNSCHLIST");
    if !list.is_empty() && !list.eq_ignore_ascii_case("*CFG") {
        a.push(format!("+domain={list}"));
    }
    let src = word(p, "SRCADR");
    if !src.is_empty() {
        a.push("-b".into());
        a.push(src);
    }
    let batch = path(p, "BCHFILE");
    if !batch.is_empty() {
        a.push("-f".into());
        a.push(batch);
    }
    for k in [
        "IPVSN",
        "PROTOCOL",
        "SETRDFLAG",
        "SETAAFLAG",
        "SETADFLAG",
        "SETCDFLAG",
        "MULTILINE",
        "SHORT",
        "IDENTIFY",
        "PRTQRY",
        "PRTCLASS",
        "PRTTTL",
        "PRTALL",
        "CMD",
        "COMMENTS",
        "STATS",
        "QUESTION",
        "ANSWER",
        "AUTHORITY",
        "ADDITIONAL",
    ] {
        push(&mut a, &word(p, k));
    }
    let keyfile = path(p, "KEYFILE");
    if !keyfile.is_empty() {
        a.push("-k".into());
        a.push(keyfile);
    }
    let keyname = path(p, "KEYNAME");
    if !keyname.is_empty() {
        a.push("-y".into());
        a.push(keyname);
    }
    for k in ["STOPFAIL", "UDPTRUNC", "NSSCH", "TRACE"] {
        push(&mut a, &word(p, k));
    }
    if p.specified("UDPTRIES") {
        a.push(format!("+tries={}", p.int("UDPTRIES").unwrap_or(3)));
    }
    if p.specified("UDPNBRRTY") {
        a.push(format!("+retry={}", p.int("UDPNBRRTY").unwrap_or(2)));
    }
    a.push(format!("+ndots={}", p.int("NBRDOTS").unwrap_or(1)));
    let bufsize = p.int("BUFSIZE").unwrap_or(0);
    if bufsize > 0 {
        a.push(format!("+bufsize={bufsize}"));
    }
    a.push(format!("+edns={}", p.int("EDNS").unwrap_or(0)));
    for k in ["NOEDNS", "BESTEFFORT", "DNSSEC", "EDNSIDRQS"] {
        push(&mut a, &word(p, k));
    }
    Ok(a)
}

/// `HOST`'s parameters as `host`'s command line.
fn host_args(p: &Parms) -> Vec<String> {
    let mut a = Vec::new();
    for k in [
        "SOA",
        "AXFR",
        "IP6INT",
        "SETRDFLAG",
        "PROTOCOL",
        "DEBUG",
        "IPVSN",
    ] {
        push(&mut a, &word(p, k));
    }
    a.push("-N".into());
    a.push(p.int("NBRDOTS").unwrap_or(1).to_string());
    a.push("-W".into());
    a.push(p.int("TIMEOUT").unwrap_or(5).to_string());
    a.push("-R".into());
    a.push((p.int("UDPNBRRTY").unwrap_or(2) + 1).to_string());
    if p.specified("TYPE") || word(p, "AXFR").is_empty() {
        a.push("-t".into());
        a.push(word(p, "TYPE"));
    }
    a.push("-c".into());
    a.push(word(p, "CLASS"));
    a.push(word(p, "HOSTNAME"));
    let server = word(p, "DMNNAMSVR");
    if !server.eq_ignore_ascii_case("*CFG") && !server.is_empty() {
        a.push(server);
    }
    a
}

/// Where a run's output goes: `TOSTMF`, the terminal display, a spooled
/// file in batch, or the caller's text.
fn deliver(
    job: &mut Job,
    host: &Host,
    r: &Resolved,
    p: &Parms,
    run: &Run,
    cmd: &str,
) -> Result<String, Fail> {
    let mut text = run.out.clone();
    text.push_str(&run.err);
    let file = path(p, "TOSTMF");
    let mut back = String::new();
    if !file.is_empty() {
        write_stmf(host, &file, &text)?;
        let data = vary(&file);
        let line = text_of("DNS0042", &data);
        super::log(job, "DNS0042", &data, MsgType::Comp, Some(&line));
        back = format!("{line}\n");
    } else if !text.is_empty() {
        if crate::panels::shows_panels(host, r) {
            crate::devtools::qsh::show_output(host, &text);
        } else if matches!(host.start.role.as_str(), "BATCH" | "SPAWN") {
            let lines: Vec<String> = text.lines().map(str::to_string).collect();
            if crate::qsh::cmd::print(host, "QPRINT", &lines).is_err() {
                back.clone_from(&text);
            }
        } else {
            back.clone_from(&text);
        }
    }
    if run.status != 0 {
        let why = run
            .err
            .lines()
            .chain(run.out.lines())
            .rfind(|l| !l.trim().is_empty())
            .unwrap_or_default()
            .trim_start_matches(';')
            .trim()
            .to_string();
        let mut data = vary(cmd);
        data.extend(vary(&why));
        data.extend(run.status.to_be_bytes());
        let mut f = escape("DNS0024", data);
        f.text = format!("{back}{}", f.text);
        return Err(f);
    }
    Ok(back)
}

fn write_stmf(host: &Host, file: &str, text: &str) -> Result<(), Fail> {
    let c = RemoteIfs::new(host.link.clone());
    let fail = |why: &str| {
        let mut d = vary(file);
        d.extend(vary(why));
        escape("DNS0035", d)
    };
    let fd = c
        .open(
            file,
            OpenArgs::new(O_WRONLY | O_CREAT | O_TRUNC | O_CCSID | O_TEXTDATA | O_TEXT_CREAT)
                .mode(0o644)
                .conv(UTF8)
                .text_conv(UTF8),
        )
        .map_err(|e| fail(e.text()))?;
    let r = write_all(&c, fd, text.as_bytes()).map_err(|e| fail(e.text()));
    let _ = c.close(fd);
    r
}

/// `DIG`, `STRDIGQRY`.
fn dig(job: &mut Job, host: &Host, r: &Resolved, p: &Parms) -> Result<String, Fail> {
    let args = dig_args(p)?;
    let mut env = JobEnv::new(host);
    let run = tools::dig::run(&mut env, &args);
    deliver(job, host, r, p, &run, &r.name)
}

/// `HOST`, `STRHOSTQRY`.
fn host_cmd(job: &mut Job, host: &Host, r: &Resolved, p: &Parms) -> Result<String, Fail> {
    let args = host_args(p);
    let mut env = JobEnv::new(host);
    let run = tools::host::run(&mut env, &args);
    deliver(job, host, r, p, &run, &r.name)
}

/// `NSLOOKUP`, `STRDNSQRY`: one name, or the session at the display.
fn nslookup(job: &mut Job, host: &Host, r: &Resolved, p: &Parms) -> Result<String, Fail> {
    let name = path(p, "HOSTNAME");
    let server = word(p, "DMNNAMSVR");
    let server = (!server.eq_ignore_ascii_case("*CFG") && !server.is_empty()).then_some(server);
    let mut env = JobEnv::new(host);
    if !name.is_empty() {
        let run = tools::lookup::run(&mut env, &name, server.as_deref());
        return deliver(job, host, r, p, &run, &r.name);
    }
    if !crate::panels::shows_panels(host, r) {
        return Err(Fail::no_display(&r.name));
    }
    // BLOCKED(netdiag): IBM's interactive NSLOOKUP display was not
    // captured (no query may be sent from pub400); the session runs on
    // the QSH terminal display.
    let (mut sess, first) = tools::lookup::Session::new(&mut env, server.as_deref());
    let mut step = |line: &str| {
        let (out, flow) = sess.line(&mut env, line);
        (flow == nettools::dns::nslookup::Flow::Next).then_some(out)
    };
    crate::devtools::qsh::line_session(host, &first, "> ", &mut step);
    Ok(String::new())
}

/// `NSUPDATE`, `RUNDNSUPD`: a batch file, or lines typed at the display.
fn nsupdate(job: &mut Job, host: &Host, r: &Resolved, p: &Parms) -> Result<String, Fail> {
    if !word(p, "LOCALHOST").is_empty() {
        return Err(unsupported("LOCALHOST", "*YES"));
    }
    let o = tools::nsupdate::Opts {
        debug: !word(p, "DEBUG").is_empty(),
        keyspec: Some(path(p, "KEYNAME")).filter(|s| !s.is_empty()),
        keyfile: Some(path(p, "KEYFILE")).filter(|s| !s.is_empty()),
        limit: u32::try_from(p.int("TIMEOUT").unwrap_or(300)).unwrap_or(300),
        interval: u32::try_from(p.int("UDPRTYITV").unwrap_or(3)).unwrap_or(3),
        retries: u32::try_from(p.int("UDPNBRRTY").unwrap_or(3)).unwrap_or(3),
        tcp: !word(p, "PROTOCOL").is_empty(),
    };
    let mut env = JobEnv::new(host);
    let batch = path(p, "BCHFILE");
    if !batch.is_empty() {
        let script = env.read(&batch).map_err(|why| {
            let mut d = vary(&batch);
            d.extend(vary(&why));
            escape("DNS0004", d)
        })?;
        let run = tools::nsupdate::run(&mut env, &o, &script);
        return deliver(job, host, r, p, &run, &r.name);
    }
    if !crate::panels::shows_panels(host, r) {
        return Err(Fail::no_display(&r.name));
    }
    let mut sess = match tools::nsupdate::session(&mut env, &o) {
        Ok(s) => s,
        Err(why) => {
            let name = o
                .keyspec
                .clone()
                .or_else(|| o.keyfile.clone())
                .unwrap_or_default();
            let _ = why;
            return Err(escape("DNS0016", vary(&name)));
        }
    };
    // BLOCKED(netdiag): IBM's interactive NSUPDATE display was not
    // captured; the session runs on the QSH terminal display.
    let mut step = |line: &str| {
        let mut out = String::new();
        let flow = sess.line(line, &mut out);
        (flow == nettools::dns::update::Flow::Next).then_some(out)
    };
    crate::devtools::qsh::line_session(host, "", "> ", &mut step);
    Ok(String::new())
}
