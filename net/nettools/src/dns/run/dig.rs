// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `dig [@server] [-b address] [-c class] [-f file] [-k keyfile] [-p
//! port] [-q name] [-t type] [-x address] [-y [alg:]name:key] [-4] [-6]
//! [-i] [name] [type] [class] [+[no]option ...]` as BIND 9.16 runs it:
//! one question, its answer printed with BIND's columns, and the
//! statistics; `+short`, `+trace`, `+nssearch`, zone transfers and
//! batch files. DNSSEC validation (`+sigchase`, `+topdown`,
//! `+trusted-key`) is not done: those options are refused.

use std::fmt::Write as _;
use std::net::{IpAddr, SocketAddr};
use std::time::Instant;

use super::args::{abbrev, plus, words};
use super::{Env, Run, configured, key_of, server_addrs};
use crate::dns::client::{ClientError, Exchange, Options, new_id};
use crate::dns::dig::{Show, Style, banner, sections, short, stats, view_of};
use crate::dns::name::{Name, reverse, reverse_int};
use crate::dns::text::{Layout, rdata_with};
use crate::dns::tsig::Key;
use crate::dns::types::{class, ednsopt, rcode, rtype};
use crate::dns::wire::{Edns, Message, Rdata};

/// The root servers' addresses (`+trace` starts there when the
/// configured server does not name them).
const ROOTS: &[(&str, &str)] = &[
    ("a.root-servers.net.", "198.41.0.4"),
    ("b.root-servers.net.", "170.247.170.2"),
    ("c.root-servers.net.", "192.33.4.12"),
    ("d.root-servers.net.", "199.7.91.13"),
    ("e.root-servers.net.", "192.203.230.10"),
    ("f.root-servers.net.", "192.5.5.241"),
    ("g.root-servers.net.", "192.112.36.4"),
    ("h.root-servers.net.", "198.97.190.53"),
    ("i.root-servers.net.", "192.36.148.17"),
    ("j.root-servers.net.", "192.58.128.30"),
    ("k.root-servers.net.", "193.0.14.129"),
    ("l.root-servers.net.", "199.7.83.42"),
    ("m.root-servers.net.", "202.12.27.33"),
];

/// The options of one query.
#[derive(Clone, Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct Opts {
    /// The name asked.
    pub name: Option<String>,
    /// The type.
    pub qtype: Option<u16>,
    /// The class.
    pub qclass: u16,
    /// `@server`.
    pub server: Option<String>,
    /// `-p`.
    pub port: Option<u16>,
    /// `-b`.
    pub source: Option<IpAddr>,
    /// `-4`, `-6`.
    pub v4: bool,
    /// `-6`.
    pub v6: bool,
    /// `-i` with `-x`: `ip6.int`.
    pub ip6int: bool,
    /// `-f`.
    pub batch: Option<String>,
    /// `-k`.
    pub keyfile: Option<String>,
    /// `-y`.
    pub keyspec: Option<String>,
    /// `+tcp`, `+vc`.
    pub tcp: bool,
    /// `+ignore`.
    pub ignore: bool,
    /// `+fail`: no next server after `SERVFAIL`.
    pub fail: bool,
    /// `+besteffort`.
    pub besteffort: bool,
    /// `+recurse`.
    pub recurse: bool,
    /// `+aaonly`.
    pub aa: bool,
    /// `+adflag`.
    pub ad: bool,
    /// `+cdflag`.
    pub cd: bool,
    /// What is printed.
    pub show: Show,
    /// `+short`.
    pub short: bool,
    /// `+identify`.
    pub identify: bool,
    /// `+qr`.
    pub qr: bool,
    /// `+cmd`.
    pub cmd: bool,
    /// `+stats`.
    pub stats: bool,
    /// `+search`.
    pub search: bool,
    /// `+domain=`.
    pub domain: Option<String>,
    /// `+nssearch`.
    pub nssearch: bool,
    /// `+trace`.
    pub trace: bool,
    /// `+tries=` (or `+retry=` plus one).
    pub tries: u32,
    /// `+time=`.
    pub time: u32,
    /// `+ndots=`.
    pub ndots: usize,
    /// `+bufsize=`.
    pub bufsize: u16,
    /// `+edns=` version; `None` for `+noedns`.
    pub edns: Option<u8>,
    /// `+dnssec`.
    pub dnssec: bool,
    /// `+nsid`.
    pub nsid: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            name: None,
            qtype: None,
            qclass: class::IN,
            server: None,
            port: None,
            source: None,
            v4: false,
            v6: false,
            ip6int: false,
            batch: None,
            keyfile: None,
            keyspec: None,
            tcp: false,
            ignore: false,
            fail: true,
            besteffort: false,
            recurse: true,
            aa: false,
            ad: true,
            cd: false,
            show: Show::all(),
            short: false,
            identify: false,
            qr: false,
            cmd: true,
            stats: true,
            search: false,
            domain: None,
            nssearch: false,
            trace: false,
            tries: 3,
            time: 5,
            ndots: 1,
            bufsize: 4096,
            edns: Some(0),
            dnssec: false,
            nsid: false,
        }
    }
}

fn num<T: std::str::FromStr>(w: &str, v: Option<&String>) -> Result<T, String> {
    v.and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("Invalid option: +{w}"))
}

/// One `+option`.
#[allow(clippy::too_many_lines)] // one arm per option
fn plus_opt(o: &mut Opts, opt: &str) -> Result<(), String> {
    let (on, w, v) = plus(opt);
    let w = w.as_str();
    let s = &mut o.show;
    match w {
        "all" => {
            s.comments = on;
            s.question = on;
            s.answer = on;
            s.authority = on;
            s.additional = on;
            o.stats = on;
            o.cmd = on;
        }
        "comments" => s.comments = on,
        "question" => s.question = on,
        "answer" => s.answer = on,
        "authority" => s.authority = on,
        "additional" => s.additional = on,
        "cl" => s.class = on,
        "ttlid" => s.ttl = on,
        "cmd" => o.cmd = on,
        "stats" => o.stats = on,
        "qr" => o.qr = on,
        "short" => {
            o.short = on;
            if on {
                s.comments = false;
                o.stats = false;
                o.cmd = false;
            }
        }
        "identify" => o.identify = on,
        "tcp" | "vc" => o.tcp = on,
        "ignore" => o.ignore = on,
        "fail" => o.fail = on,
        "besteffort" => o.besteffort = on,
        "recurse" => o.recurse = on,
        "aaonly" | "aaflag" => o.aa = on,
        "adflag" => o.ad = on,
        "cdflag" => o.cd = on,
        "search" | "defname" => o.search = on,
        "domain" => o.domain = v.filter(|d| !d.is_empty()),
        "nssearch" => o.nssearch = on,
        "trace" => {
            o.trace = on;
            if on {
                o.recurse = false;
                s.additional = false;
                s.comments = false;
                o.stats = false;
            }
        }
        "tries" => o.tries = num::<u32>(w, v.as_ref())?.max(1),
        "retry" => o.tries = num::<u32>(w, v.as_ref())? + 1,
        "time" => o.time = num::<u32>(w, v.as_ref())?.max(1),
        "ndots" => o.ndots = num(w, v.as_ref())?,
        "bufsize" => {
            o.bufsize = num(w, v.as_ref())?;
            if o.edns.is_none() {
                o.edns = Some(0);
            }
        }
        "edns" => {
            o.edns = if on {
                Some(match &v {
                    Some(_) => num(w, v.as_ref())?,
                    None => 0,
                })
            } else {
                None
            };
        }
        "dnssec" => {
            o.dnssec = on;
            if on && o.edns.is_none() {
                o.edns = Some(0);
            }
        }
        "nsid" => o.nsid = on,
        x if abbrev(x, "multiline", 4) => s.multiline = on,
        _ => return Err(format!("Invalid option: +{opt}")),
    }
    Ok(())
}

/// Parse a command line onto `o`.
pub fn parse(o: &mut Opts, args: &[String]) -> Result<(), String> {
    let mut i = 0;
    let mut reverse_of: Option<IpAddr> = None;
    while i < args.len() {
        let a = &args[i];
        i += 1;
        if let Some(s) = a.strip_prefix('@') {
            o.server = Some(s.to_string());
        } else if let Some(p) = a.strip_prefix('+') {
            plus_opt(o, p)?;
        } else if a.len() > 1 && a.starts_with('-') {
            let flag = &a[1..2];
            let rest = &a[2..];
            match flag {
                "4" => o.v4 = true,
                "6" => o.v6 = true,
                "i" => o.ip6int = true,
                "t" | "c" | "x" | "q" | "p" | "b" | "f" | "k" | "y" => {
                    let v = if rest.is_empty() {
                        let Some(v) = args.get(i) else {
                            return Err(format!("option requires an argument -- {flag}"));
                        };
                        i += 1;
                        v.clone()
                    } else {
                        rest.to_string()
                    };
                    match flag {
                        "t" => {
                            o.qtype =
                                Some(rtype::parse(&v).ok_or_else(|| format!("invalid type: {v}"))?);
                        }
                        "c" => {
                            o.qclass =
                                class::parse(&v).ok_or_else(|| format!("invalid class: {v}"))?;
                        }
                        "x" => {
                            reverse_of =
                                Some(v.parse().map_err(|_| format!("Invalid IP address {v}"))?);
                        }
                        "q" => o.name = Some(v),
                        "p" => {
                            o.port = Some(v.parse().map_err(|_| format!("Invalid port {v}"))?);
                        }
                        "b" => {
                            let addr = v.split('#').next().unwrap_or_default();
                            o.source =
                                Some(addr.parse().map_err(|_| format!("invalid address {v}"))?);
                        }
                        "f" => o.batch = Some(v),
                        "k" => o.keyfile = Some(v),
                        _ => o.keyspec = Some(v),
                    }
                }
                _ => return Err(format!("Invalid option: {a}")),
            }
        } else if let Some(t) = rtype::parse(a).filter(|_| o.qtype.is_none() || o.name.is_some()) {
            o.qtype = Some(t);
        } else if let Some(c) = class::parse(a).filter(|_| o.name.is_some()) {
            o.qclass = c;
        } else {
            o.name = Some(a.clone());
        }
    }
    if let Some(addr) = reverse_of {
        o.name = Some(if o.ip6int {
            reverse_int(addr)
        } else {
            reverse(addr)
        });
        if o.qtype.is_none() {
            o.qtype = Some(rtype::PTR);
        }
    }
    Ok(())
}

/// The query of `o` for `name`.
fn query(o: &Opts, name: Name, qtype: u16) -> Message {
    let mut q = Message::query(new_id(), name, qtype, o.qclass, o.recurse);
    q.header.aa = o.aa;
    q.header.ad = o.ad;
    q.header.cd = o.cd;
    if let Some(version) = o.edns {
        let mut options = Vec::new();
        if o.nsid {
            options.push((ednsopt::NSID, Vec::new()));
        }
        q.additional.push(
            Edns {
                udp_size: o.bufsize,
                version,
                dnssec_ok: o.dnssec,
                options,
                ..Edns::default()
            }
            .record(),
        );
    }
    q
}

fn options(o: &Opts, servers: Vec<SocketAddr>) -> Options {
    Options {
        servers,
        tcp: o.tcp,
        ignore_truncation: o.ignore,
        timeout: std::time::Duration::from_secs(u64::from(o.time)),
        tries: o.tries,
        source: o.source,
        next_on_failure: !o.fail,
        best_effort: o.besteffort,
    }
}

/// The servers asked: `@server` or the configured ones.
fn servers(env: &mut dyn Env, o: &Opts) -> Vec<SocketAddr> {
    match &o.server {
        Some(s) => server_addrs(env, s, o.port.unwrap_or(53), o.v4, o.v6),
        None => configured(env, o.port, o.v4, o.v6),
    }
}

/// Send `q` (signed with `key`) and take the answer.
fn ask(
    env: &mut dyn Env,
    q: &Message,
    key: Option<&Key>,
    opts: &Options,
) -> Result<(Exchange, usize, Option<String>), ClientError> {
    let (bytes, mac) = match key {
        Some(k) => {
            let (b, mac) = k
                .sign(q, env.now(), 300)
                .map_err(|e| ClientError::Io(e.to_string()))?;
            (b, Some(mac))
        }
        None => (q.encode()?, None),
    };
    let x = env.exchange(&bytes, opts)?;
    let bad = match (key, mac) {
        (Some(k), Some(mac)) => k.verify(&x.bytes, &mac).err().map(|e| e.to_string()),
        _ => None,
    };
    Ok((x, bytes.len(), bad))
}

/// The `;; SERVER:` name: as given, or the address.
fn server_label(o: &Opts, x: &Exchange) -> String {
    match &o.server {
        Some(s) if s.parse::<IpAddr>().is_err() => s.clone(),
        _ => x.server.ip().to_string(),
    }
}

/// Run `dig` with `args` (the words after the program name).
pub fn run(env: &mut dyn Env, args: &[String]) -> Run {
    let mut o = Opts::default();
    if let Err(e) = parse(&mut o, args) {
        return Run::usage(&e);
    }
    let mut r = Run::default();
    if o.cmd && !o.short {
        r.out.push_str(&banner(&args.join(" ")));
    }
    if let Some(file) = o.batch.clone() {
        let text = match env.read(&file) {
            Ok(t) => t,
            Err(e) => {
                let _ = writeln!(r.err, "{e}");
                r.status = 10;
                return r;
            }
        };
        for line in text.lines() {
            let w = words(line);
            if w.is_empty() || line.trim_start().starts_with(';') {
                continue;
            }
            let mut each = o.clone();
            each.batch = None;
            each.name = None;
            each.qtype = None;
            if let Err(e) = parse(&mut each, &w) {
                let _ = writeln!(r.err, "{e}");
                r.status = 1;
                continue;
            }
            let one = lookup(env, &each, &w.join(" "));
            r.out.push_str(&one.out);
            r.err.push_str(&one.err);
            r.status = r.status.max(one.status);
        }
        return r;
    }
    let one = lookup(env, &o, &args.join(" "));
    r.out.push_str(&one.out);
    r.err.push_str(&one.err);
    r.status = one.status;
    r
}

/// One lookup of a parsed command line.
fn lookup(env: &mut dyn Env, o: &Opts, _line: &str) -> Run {
    let mut r = Run::default();
    let key = match key_of(env, o.keyspec.as_deref(), o.keyfile.as_deref()) {
        Ok(k) => k,
        Err(e) => {
            let _ = writeln!(r.err, "{e}");
            r.status = 10;
            return r;
        }
    };
    let (name, qtype) = match &o.name {
        Some(n) => (n.clone(), o.qtype.unwrap_or(rtype::A)),
        None => (".".to_string(), o.qtype.unwrap_or(rtype::NS)),
    };
    if o.trace {
        return trace(env, o, &name, qtype);
    }
    if o.nssearch {
        return nssearch(env, o, &name);
    }
    let servers = servers(env, o);
    if servers.is_empty() {
        let _ = writeln!(
            r.out,
            ";; connection timed out; no servers could be reached"
        );
        r.status = 9;
        return r;
    }
    let opts = options(o, servers);
    let mut candidates = vec![name.clone()];
    if o.search && !name.ends_with('.') {
        let list = o.domain.clone().map_or_else(|| env.search(), |d| vec![d]);
        candidates = crate::dns::client::candidates(&name, &list, o.ndots, true);
    }
    if qtype == rtype::AXFR {
        return transfer(env, o, &name, &opts, key.as_ref());
    }
    let mut last = None;
    for c in &candidates {
        let Ok(n) = Name::parse(c) else {
            let _ = writeln!(r.err, "'{c}' is not a legal name");
            r.status = 10;
            return r;
        };
        let q = query(o, n, qtype);
        if o.qr {
            r.out.push_str(";; Sending:\n");
            r.out.push_str(&sections(
                &view_of(&q, o.show.multiline),
                &o.show,
                Style::Columns,
            ));
            if let Ok(b) = q.encode() {
                let _ = writeln!(r.out, ";; QUERY SIZE: {}\n", b.len());
            }
        }
        match ask(env, &q, key.as_ref(), &opts) {
            Ok(got) => {
                let nx = got.0.answer.rcode() == rcode::NXDOMAIN;
                last = Some(got);
                if !nx {
                    break;
                }
            }
            Err(ClientError::Wire(e)) => {
                let _ = writeln!(r.out, ";; Got bad packet: {e}");
                r.status = 9;
                return r;
            }
            Err(e @ ClientError::Io(_)) => {
                let _ = writeln!(r.out, ";; {e}");
                r.status = 9;
                return r;
            }
            Err(_) => {
                r.out
                    .push_str(";; connection timed out; no servers could be reached\n");
                r.status = 9;
                return r;
            }
        }
    }
    let Some((x, _, bad)) = last else {
        return r;
    };
    print_answer(&mut r.out, env, o, &x);
    if let Some(e) = bad {
        let _ = writeln!(r.out, ";; Couldn't verify signature: {e}");
    }
    r
}

/// The answer as BIND prints it.
fn print_answer(out: &mut String, env: &dyn Env, o: &Opts, x: &Exchange) {
    let ms = x.elapsed.as_millis();
    if o.short {
        let id = o.identify.then(|| (x.server.ip().to_string(), ms));
        out.push_str(&short(
            &x.answer,
            id.as_ref().map(|(s, m)| (s.as_str(), *m)),
        ));
        return;
    }
    if x.tcp && !o.tcp {
        out.push_str(";; Truncated, retrying in TCP mode.\n");
    }
    if let Some(d) = &x.damage {
        let _ = writeln!(
            out,
            ";; Warning: Message parser reports malformed message packet: {d}"
        );
    }
    if o.show.comments {
        out.push_str(";; Got answer:\n");
        if x.answer.header.tc && !x.tcp {
            out.push_str(";; Truncated answer\n");
        }
    }
    let v = view_of(&x.answer, o.show.multiline);
    out.push_str(&sections(&v, &o.show, Style::Columns));
    if o.stats {
        out.push_str(&stats(
            ms,
            &x.server.ip().to_string(),
            x.server.port(),
            &env.when(),
            x.bytes.len(),
        ));
        let label = server_label(o, x);
        if label != x.server.ip().to_string() {
            *out = out.replacen(
                &format!("({})\n;; WHEN", x.server.ip()),
                &format!("({label})\n;; WHEN"),
                1,
            );
        }
    } else if !o.show.comments {
        // BIND ends a quiet answer with nothing more.
    } else {
        out.push('\n');
    }
}

/// `-t AXFR`: every record of the zone.
fn transfer(env: &mut dyn Env, o: &Opts, name: &str, opts: &Options, key: Option<&Key>) -> Run {
    let mut r = Run::default();
    let Ok(n) = Name::parse(name) else {
        r.status = 10;
        return r;
    };
    let q = query(o, n, rtype::AXFR);
    let signed = match key {
        Some(k) => k
            .sign(&q, env.now(), 300)
            .map(|(b, _)| b)
            .map_err(|e| e.to_string()),
        None => q.encode().map_err(|e| e.to_string()),
    };
    let bytes = match signed {
        Ok(b) => b,
        Err(e) => {
            let _ = writeln!(r.err, "{e}");
            r.status = 10;
            return r;
        }
    };
    let mut records = 0;
    let mut messages = 0;
    let mut size = 0;
    let mut text = String::new();
    let mut show = o.show;
    show.comments = false;
    show.question = false;
    let mut refused = None;
    let got = crate::dns::client::transfer(&bytes, opts, &mut |m, len| {
        messages += 1;
        size += len;
        if m.rcode() != rcode::NOERROR {
            refused = Some(m.rcode());
            return;
        }
        records += m.answers.len();
        let v = view_of(m, o.show.multiline);
        text.push_str(&sections(&v, &show, Style::Columns));
    });
    r.out.push_str(&text);
    match got {
        Ok((server, elapsed, _)) if refused.is_none() => {
            if o.stats {
                let _ = write!(
                    r.out,
                    ";; Query time: {} msec\n;; SERVER: {}#{}({})\n;; WHEN: {}\n;; XFR size: {records} records (messages {messages}, bytes {size})\n\n",
                    elapsed.as_millis(),
                    server.ip(),
                    server.port(),
                    server.ip(),
                    env.when()
                );
            }
        }
        Err(ClientError::NoServers | ClientError::TimedOut) => {
            r.out
                .push_str(";; connection timed out; no servers could be reached\n");
            r.status = 9;
        }
        _ => {
            r.out.push_str("; Transfer failed.\n");
        }
    }
    r
}

/// The addresses of a name server: its glue in `m`, else looked up.
fn ns_addrs(env: &mut dyn Env, m: &Message, ns: &Name, o: &Opts) -> Vec<IpAddr> {
    let mut v: Vec<IpAddr> = m
        .additional
        .iter()
        .filter(|r| r.name.eq_ignore_case(ns))
        .filter_map(|r| match &r.data {
            Rdata::A(a) if !o.v6 => Some(IpAddr::V4(*a)),
            Rdata::Aaaa(a) if !o.v4 => Some(IpAddr::V6(*a)),
            _ => None,
        })
        .collect();
    if v.is_empty() {
        v = server_addrs(env, &ns.to_string(), 53, o.v4, o.v6)
            .into_iter()
            .map(|s| s.ip())
            .collect();
    }
    v
}

fn ns_names(rs: &[crate::dns::wire::Record]) -> Vec<Name> {
    rs.iter()
        .filter(|r| r.rtype == rtype::NS)
        .filter_map(|r| match &r.data {
            Rdata::Name(n) => Some(n.clone()),
            _ => None,
        })
        .collect()
}

/// `+trace`: from the root down, each referral printed with where it
/// came from.
fn trace(env: &mut dyn Env, o: &Opts, name: &str, qtype: u16) -> Run {
    let mut r = Run::default();
    let mut show = o.show;
    show.comments = false;
    show.question = false;
    let Ok(target) = Name::parse(name) else {
        r.status = 10;
        return r;
    };
    // The root servers, from the configured server.
    let mut first = o.clone();
    first.recurse = true;
    let resolver = servers(env, o);
    let root_q = query(&first, Name::root(), rtype::NS);
    let Ok((x, _, _)) = ask(env, &root_q, None, &options(o, resolver)) else {
        r.out
            .push_str(";; connection timed out; no servers could be reached\n");
        r.status = 9;
        return r;
    };
    let v = view_of(&x.answer, o.show.multiline);
    r.out.push_str(&sections(&v, &show, Style::Columns));
    let _ = writeln!(
        r.out,
        ";; Received {} bytes from {}#{}({}) in {} ms\n",
        x.bytes.len(),
        x.server.ip(),
        x.server.port(),
        x.server.ip(),
        x.elapsed.as_millis()
    );
    let names = ns_names(&x.answer.answers);
    let mut v = Vec::new();
    for n in names {
        for a in ns_addrs(env, &x.answer, &n, o) {
            v.push((n.to_string(), a));
        }
    }
    let mut servers_now: Vec<(String, IpAddr)> = v;
    if servers_now.is_empty() {
        servers_now = ROOTS
            .iter()
            .filter_map(|(n, a)| a.parse().ok().map(|a| ((*n).to_string(), a)))
            .collect();
    }
    for _ in 0..16 {
        let mut step = o.clone();
        step.recurse = false;
        let q = query(&step, target.clone(), qtype);
        let mut got = None;
        for (label, addr) in &servers_now {
            let opts = options(o, vec![SocketAddr::new(*addr, o.port.unwrap_or(53))]);
            if let Ok((x, _, _)) = ask(env, &q, None, &opts) {
                got = Some((label.clone(), x));
                break;
            }
        }
        let Some((label, x)) = got else {
            r.out
                .push_str(";; connection timed out; no servers could be reached\n");
            r.status = 9;
            return r;
        };
        let v = view_of(&x.answer, o.show.multiline);
        r.out.push_str(&sections(&v, &show, Style::Columns));
        let _ = writeln!(
            r.out,
            ";; Received {} bytes from {}#{}({}) in {} ms\n",
            x.bytes.len(),
            x.server.ip(),
            x.server.port(),
            label.trim_end_matches('.'),
            x.elapsed.as_millis()
        );
        let referral = ns_names(&x.answer.authority);
        if !x.answer.answers.is_empty()
            || x.answer.rcode() != rcode::NOERROR
            || referral.is_empty()
            || x.answer.header.aa
        {
            break;
        }
        let mut next = Vec::new();
        for n in referral {
            for a in ns_addrs(env, &x.answer, &n, o) {
                next.push((n.to_string(), a));
            }
        }
        if next.is_empty() {
            break;
        }
        servers_now = next;
    }
    r
}

/// `+nssearch`: the zone's `SOA` from each of its name servers.
fn nssearch(env: &mut dyn Env, o: &Opts, name: &str) -> Run {
    let mut r = Run::default();
    let Ok(zone) = Name::parse(name) else {
        r.status = 10;
        return r;
    };
    let resolver = servers(env, o);
    let opts = options(o, resolver);
    let mut nsq = o.clone();
    nsq.recurse = true;
    let Ok((x, _, _)) = ask(env, &query(&nsq, zone.clone(), rtype::NS), None, &opts) else {
        r.out
            .push_str(";; connection timed out; no servers could be reached\n");
        r.status = 9;
        return r;
    };
    let mut names = ns_names(&x.answer.answers);
    names.sort_by_key(ToString::to_string);
    let mut soa_q = o.clone();
    soa_q.recurse = false;
    let q = query(&soa_q, zone, rtype::SOA);
    let mut any = false;
    for n in names {
        for a in ns_addrs(env, &x.answer, &n, o) {
            let one = options(o, vec![SocketAddr::new(a, o.port.unwrap_or(53))]);
            let started = Instant::now();
            match ask(env, &q, None, &one) {
                Ok((y, _, _)) => {
                    if let Some(s) = y.answer.answers.iter().find(|r| r.rtype == rtype::SOA) {
                        any = true;
                        let _ = writeln!(
                            r.out,
                            "SOA {} from server {a} in {} ms.",
                            rdata_with(rtype::SOA, &s.data, Layout::default()),
                            started.elapsed().as_millis()
                        );
                    }
                }
                Err(_) => {
                    let _ = writeln!(
                        r.out,
                        ";; connection timed out; no servers could be reached"
                    );
                }
            }
        }
    }
    if !any {
        r.status = 9;
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dns::fixture::{Server, sample};
    use crate::dns::run::testenv::Fixed;

    fn env(s: &Server) -> Fixed {
        Fixed {
            servers: vec![s.addr],
            search: vec!["example.test".into()],
            files: vec![(
                "/tmp/batch".into(),
                "www.example.test a +short\nexample.test mx +short\n".into(),
            )],
        }
    }

    fn dig(e: &mut Fixed, line: &str) -> Run {
        run(e, &words(line))
    }

    #[test]
    fn answers_in_columns() {
        let s = Server::start("127.0.0.1:0".parse().unwrap(), sample()).unwrap();
        let mut e = env(&s);
        let r = dig(&mut e, "www.example.test");
        assert_eq!(r.status, 0);
        assert!(r.out.starts_with("\n; <<>> dig (QS/400 "), "{}", r.out);
        assert!(
            r.out
                .contains(";; ->>HEADER<<- opcode: QUERY, status: NOERROR, id: ")
        );
        assert!(
            r.out
                .contains(";; OPT PSEUDOSECTION:\n; EDNS: version: 0, flags:; udp: ")
        );
        assert!(r.out.contains(";www.example.test.\t\tIN\tA\n"), "{}", r.out);
        assert!(
            r.out
                .contains("www.example.test.\t300\tIN\tA\t192.0.2.10\n"),
            "{}",
            r.out
        );
        assert!(
            r.out
                .contains(";; WHEN: Tue Dec 15 12:00:00 UTC 2026\n;; MSG SIZE  rcvd: ")
        );
        let r = dig(&mut e, "+short example.test mx");
        assert_eq!(r.out, "10 mail.example.test.\n");
        let r = dig(&mut e, "-x 192.0.2.25 +short");
        assert_eq!(r.out, "mail.example.test.\n");
        let r = dig(&mut e, "nosuch.example.test +noall +comments");
        assert!(r.out.contains("status: NXDOMAIN"), "{}", r.out);
        let r = dig(&mut e, "www +search +short");
        assert_eq!(r.out, "192.0.2.10\n");
        let r = dig(&mut e, "-f /tmp/batch");
        assert!(
            r.out.ends_with("192.0.2.10\n10 mail.example.test.\n"),
            "{}",
            r.out
        );
    }

    #[test]
    fn transfer_and_failures() {
        let s = Server::start("127.0.0.1:0".parse().unwrap(), sample()).unwrap();
        let mut e = env(&s);
        let r = dig(&mut e, "example.test axfr");
        assert!(
            r.out.contains(";; XFR size: 12 records (messages 2, "),
            "{}",
            r.out
        );
        let r = dig(&mut e, "big.example.test txt +noedns +noall +answer");
        assert!(
            r.out.contains(";; Truncated, retrying in TCP mode.\n"),
            "{}",
            r.out
        );
        let r = dig(&mut e, "slow.example.test +time=1 +tries=1");
        assert_eq!(r.status, 9);
        assert!(
            r.out
                .ends_with(";; connection timed out; no servers could be reached\n")
        );
        let r = dig(&mut e, "+bogus");
        assert_eq!(r.status, 1);
        assert_eq!(r.err, "Invalid option: +bogus\n");
    }
}
