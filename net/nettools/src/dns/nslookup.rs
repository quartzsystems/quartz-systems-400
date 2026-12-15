// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `nslookup`'s session: the settings (`set type=`, `set port=` ...),
//! the server in use (`server`, `lserver`), one lookup and its lines
//! (`Server:`, `Address:`, `Name:`, `text = ...`), and the interactive
//! commands. QSH's `nslookup` and the `NSLOOKUP` command run it over
//! their own [`Ask`]; [`Style`] keeps QSH's wording where it differs
//! from BIND's.

use std::fmt::Write as _;

use super::dig::Style;
use super::name::{bare, reverse};
use super::types::{class, rcode, rtype};

/// One record as the session sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rec {
    /// The owner, without its final dot.
    pub name: String,
    /// The type.
    pub rtype: u16,
    /// Time to live.
    pub ttl: u32,
    /// The data in presentation form.
    pub data: String,
}

/// An answer as the session sees it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// The server that answered (an address).
    pub server: String,
    /// Its port.
    pub port: u16,
    /// The response code.
    pub rcode: u16,
    /// From a server with authority for the zone.
    pub authoritative: bool,
    /// The name asked after the search list.
    pub qname: String,
    /// The answers.
    pub answers: Vec<Rec>,
    /// The authority records.
    pub authority: Vec<Rec>,
    /// The additional records.
    pub additional: Vec<Rec>,
    /// The `set debug` text of the exchange (BIND's layout), when the
    /// asker made one.
    pub debug: Option<String>,
}

/// What the session asks through.
pub trait Ask {
    /// Ask `name` for `qtype` at `server` (an address; `None`: the
    /// configured servers) with the settings' port, class, recursion,
    /// time-out and retries. The error is the text the session prints.
    fn ask(
        &mut self,
        name: &str,
        qtype: u16,
        server: Option<&str>,
        s: &Settings,
    ) -> Result<Answer, String>;
}

/// The session's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Settings {
    /// QSH's wording or BIND's.
    pub style: Style,
    /// `set type=`.
    pub qtype: Option<u16>,
    /// `set class=`.
    pub class: u16,
    /// The server named by the user and its address.
    pub server: Option<(String, String)>,
    /// `set port=`.
    pub port: u16,
    /// `set [no]recurse`.
    pub recurse: bool,
    /// `set timeout=`, seconds.
    pub timeout: u32,
    /// `set retry=`.
    pub retry: u32,
    /// `set [no]debug`.
    pub debug: bool,
    /// `set [no]d2`.
    pub d2: bool,
    /// `set [no]vc`: TCP.
    pub vc: bool,
    /// `set [no]search`.
    pub search: bool,
    /// `set domain=`.
    pub domain: Option<String>,
    /// `set ndots=`.
    pub ndots: u32,
}

impl Settings {
    /// The defaults.
    #[must_use]
    pub fn new(style: Style) -> Self {
        Self {
            style,
            qtype: None,
            class: class::IN,
            server: None,
            port: 53,
            recurse: true,
            timeout: 5,
            retry: 3,
            debug: false,
            d2: false,
            vc: false,
            search: true,
            domain: None,
            ndots: 1,
        }
    }

    /// Apply `-opt` or a `set opt` value.
    pub fn set_option(&mut self, opt: &str) -> Result<(), String> {
        let (k, v) = opt.split_once('=').unwrap_or((opt, ""));
        let k = k.to_ascii_lowercase();
        let bind = self.style == Style::Columns;
        let num = |v: &str, what: &str| -> Result<u32, String> {
            v.parse::<u32>().map_err(|_| {
                if bind {
                    format!("invalid {what} '{v}'")
                } else {
                    format!("The {what} {v} is not valid.")
                }
            })
        };
        match k.as_str() {
            "type" | "query" | "querytype" | "q" | "ty" => match rtype::parse(v) {
                Some(t) => self.qtype = Some(t),
                None if bind => return Err(format!("unknown query type: {v}")),
                None => return Err(format!("The record type {v} is not known.")),
            },
            "port" | "po" => match v.parse() {
                Ok(p) => self.port = p,
                Err(_) if bind => return Err(format!("invalid port '{v}'")),
                Err(_) => return Err(format!("The port {v} is not valid.")),
            },
            "recurse" | "rec" => self.recurse = true,
            "norecurse" | "norec" => self.recurse = false,
            _ if !bind => match k.as_str() {
                "timeout" | "retry" | "domain" | "class" | "cl" | "ndots" | "debug" | "nodebug"
                | "d2" | "nod2" | "vc" | "novc" | "search" | "nosearch" | "defname"
                | "nodefname" => {}
                _ => return Err(format!("The option -{opt} is not valid.")),
            },
            "timeout" | "ti" => self.timeout = num(v, "timeout")?.max(1),
            "retry" | "ret" => self.retry = num(v, "retry")?.max(1),
            "ndots" => self.ndots = num(v, "ndots")?,
            "class" | "cl" => match class::parse(v) {
                Some(c) => self.class = c,
                None => return Err(format!("unknown query class: {v}")),
            },
            "domain" | "do" => self.domain = Some(v.trim_end_matches('.').to_string()),
            "debug" | "deb" => self.debug = true,
            "nodebug" | "nodeb" => {
                self.debug = false;
                self.d2 = false;
            }
            "d2" => {
                self.debug = true;
                self.d2 = true;
            }
            "nod2" => self.d2 = false,
            "vc" => self.vc = true,
            "novc" => self.vc = false,
            "search" | "sea" | "defname" | "def" => self.search = true,
            "nosearch" | "nosea" | "nodefname" | "nodef" => self.search = false,
            _ => return Err(format!("*** Invalid option: {k}")),
        }
        Ok(())
    }

    /// The server's address in use, when one was named.
    #[must_use]
    pub fn server_addr(&self) -> Option<&str> {
        self.server.as_ref().map(|(_, a)| a.as_str())
    }
}

/// Name `s` (an address or a name looked up) as the server.
pub fn use_server(ask: &mut dyn Ask, st: &mut Settings, s: &str) -> Result<(), String> {
    if s.parse::<std::net::IpAddr>().is_ok() {
        st.server = Some((s.to_string(), s.to_string()));
        return Ok(());
    }
    let mut probe = st.clone();
    probe.qtype = None;
    probe.recurse = true;
    let found = ask.ask(s, rtype::A, None, &probe).ok().and_then(|a| {
        a.answers
            .iter()
            .find(|r| r.rtype == rtype::A || r.rtype == rtype::AAAA)
            .map(|r| r.data.clone())
    });
    match found {
        Some(addr) => {
            st.server = Some((s.to_string(), addr));
            Ok(())
        }
        None if st.style == Style::Columns => {
            Err(format!("*** Can't find address for server {s}: NXDOMAIN"))
        }
        None => Err(format!("The server {s} cannot be found.")),
    }
}

fn soa_fields(data: &str) -> Option<[&str; 7]> {
    let f: Vec<&str> = data.split_whitespace().collect();
    if f.len() != 7 {
        return None;
    }
    Some([f[0], f[1], f[2], f[3], f[4], f[5], f[6]])
}

/// The lines of one record.
#[must_use]
pub fn record_lines(r: &Rec, style: Style) -> String {
    let n = &r.name;
    match r.rtype {
        rtype::A | rtype::AAAA => format!("Name:\t{n}\nAddress: {}\n", r.data),
        rtype::CNAME => format!("{n}\tcanonical name = {}\n", r.data),
        rtype::MX => format!("{n}\tmail exchanger = {}\n", r.data),
        rtype::NS => format!("{n}\tnameserver = {}\n", r.data),
        rtype::TXT => format!("{n}\ttext = {}\n", r.data),
        rtype::PTR => format!("{n}\tname = {}\n", r.data),
        rtype::SRV => format!("{n}\tservice = {}\n", r.data),
        rtype::SOA => match soa_fields(&r.data) {
            Some(f) => format!(
                "{n}\n\torigin = {}\n\tmail addr = {}\n\tserial = {}\n\trefresh = {}\n\tretry = {}\n\texpire = {}\n\tminimum = {}\n",
                bare(f[0]),
                bare(f[1]),
                f[2],
                f[3],
                f[4],
                f[5],
                f[6]
            ),
            None => format!("{n}\tSOA = {}\n", r.data),
        },
        t if style == Style::Columns => format!("{n}\trdata_{t} = {}\n", r.data),
        t => format!("{n}\t{} = {}\n", rtype::name(t), r.data),
    }
}

/// The `Server:` and `Address:` lines.
#[must_use]
pub fn header(label: &str, addr: &str, port: u16) -> String {
    format!("Server:\t\t{label}\nAddress:\t{addr}#{port}\n\n")
}

/// Look up one name into `out`; the status (0 found, 1 not). An error
/// is a server that could not be reached: QSH prints it apart.
pub fn lookup(
    ask: &mut dyn Ask,
    out: &mut String,
    st: &Settings,
    name: &str,
) -> Result<i32, String> {
    let addr = name.parse::<std::net::IpAddr>().ok();
    let (qname, types) = match (st.qtype, addr) {
        (None, Some(a)) => (reverse(a), vec![rtype::PTR]),
        (Some(t), Some(a)) if t == rtype::PTR => (reverse(a), vec![t]),
        (Some(t), _) => (name.to_string(), vec![t]),
        (None, None) => (name.to_string(), vec![rtype::A, rtype::AAAA]),
    };
    let server = st.server_addr().map(ToString::to_string);
    let mut answers: Vec<Answer> = Vec::new();
    for t in types {
        match ask.ask(&qname, t, server.as_deref(), st) {
            Ok(a) => {
                let stop = a.rcode != rcode::NOERROR;
                answers.push(a);
                if stop {
                    break;
                }
            }
            Err(e) => {
                if st.style == Style::Columns {
                    out.push_str(&e);
                    out.push_str("\n\n");
                    return Ok(1);
                }
                return Err(e);
            }
        }
    }
    let first = &answers[0];
    match &st.server {
        Some((label, addr)) => out.push_str(&header(label, addr, st.port)),
        None if st.style == Style::Columns => {
            out.push_str(&header(&first.server, &first.server, first.port));
        }
        None => out.push_str(&header(&first.server, &first.server, st.port)),
    }
    for a in &answers {
        if let Some(d) = &a.debug {
            out.push_str(d);
        }
    }
    if let Some(bad) = answers.iter().find(|a| a.rcode != rcode::NOERROR) {
        let _ = writeln!(
            out,
            "** server can't find {qname}: {}\n",
            rcode::name(bad.rcode)
        );
        return Ok(1);
    }
    if !first.authoritative {
        out.push_str("Non-authoritative answer:\n");
    }
    let mut seen: Vec<&Rec> = Vec::new();
    for a in &answers {
        for r in &a.answers {
            if seen.contains(&r) {
                continue;
            }
            seen.push(r);
            out.push_str(&record_lines(r, st.style));
        }
    }
    if seen.is_empty() {
        let _ = writeln!(out, "*** Can't find {qname}: No answer");
    }
    if st.style == Style::Columns {
        let auth: Vec<&Rec> = answers.iter().flat_map(|a| &a.authority).collect();
        if !auth.is_empty() {
            out.push_str("\nAuthoritative answers can be found from:\n");
            for r in auth {
                out.push_str(&record_lines(r, st.style));
            }
        }
    }
    out.push('\n');
    Ok(0)
}

/// `set all`.
#[must_use]
pub fn show_all(st: &Settings, default: &str) -> String {
    let (label, addr) = st
        .server
        .clone()
        .unwrap_or_else(|| (default.to_string(), default.to_string()));
    let mut out = format!("Default server: {label}\nAddress: {addr}#{}\n\n", st.port);
    let qt = st.qtype.map_or_else(|| "A".to_string(), rtype::name);
    if st.style == Style::Columns {
        let on = |b: bool, w: &str| if b { w.to_string() } else { format!("no{w}") };
        out.push_str("Set options:\n");
        let _ = writeln!(
            out,
            "  {}\t\t\t{}\t\t{}",
            on(st.vc, "vc"),
            on(st.debug, "debug"),
            on(st.d2, "d2")
        );
        let _ = writeln!(
            out,
            "  {}\t\t{}",
            on(st.search, "search"),
            on(st.recurse, "recurse")
        );
        let _ = writeln!(
            out,
            "  timeout = {}\t\tretry = {}\tport = {}\tndots = {}",
            st.timeout, st.retry, st.port, st.ndots
        );
        let _ = writeln!(
            out,
            "  querytype = {:<8}\tclass = {}",
            qt,
            class::name(st.class)
        );
        if let Some(d) = &st.domain {
            let _ = writeln!(out, "  srchlist = {d}");
        }
        return out;
    }
    out.push_str("Set options:\n");
    let _ = writeln!(out, "  querytype = {qt}");
    let _ = writeln!(out, "  port = {}", st.port);
    out.push_str(if st.recurse {
        "  recurse\n"
    } else {
        "  norecurse\n"
    });
    out
}

/// What an interactive line did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    /// Read the next line.
    Next,
    /// `exit`: end the session.
    Exit,
}

/// One interactive line: its output into `out`, a server not reached
/// into `err` (QSH's standard error; BIND prints it in `out`).
/// `default` is the configured server's address (`set all` shows it).
pub fn command(
    ask: &mut dyn Ask,
    out: &mut String,
    err: &mut String,
    st: &mut Settings,
    line: &str,
    default: &dyn Fn(&mut dyn Ask) -> String,
) -> Flow {
    let words: Vec<&str> = line.split_whitespace().collect();
    let bind = st.style == Style::Columns;
    match words.as_slice() {
        [] => {}
        ["exit"] => return Flow::Exit,
        ["server" | "lserver", s] => match use_server(ask, st, s) {
            Ok(()) => {
                let (label, addr) = st.server.clone().unwrap_or_default();
                let _ = writeln!(
                    out,
                    "Default server: {label}\nAddress: {addr}#{}\n",
                    st.port
                );
            }
            Err(msg) if bind => {
                out.push_str(&msg);
                out.push('\n');
            }
            Err(msg) => {
                let _ = writeln!(out, "*** {msg}");
            }
        },
        ["set", "all"] => {
            let d = default(ask);
            out.push_str(&show_all(st, &d));
        }
        ["set", opt] => {
            if let Err(msg) = st.set_option(opt) {
                if bind {
                    out.push_str(&msg);
                    out.push('\n');
                } else {
                    let _ = writeln!(out, "*** {msg}");
                }
            }
        }
        [w, ..]
            if bind
                && ["ls", "finger", "root", "view"]
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(w)) =>
        {
            let _ = writeln!(out, "The '{w}' command is not implemented.");
        }
        [w, ..] if bind && (w.eq_ignore_ascii_case("help") || *w == "?") => {
            let _ = writeln!(out, "The '{w}' command is not yet implemented.");
        }
        [name] => {
            if let Err(e) = lookup(ask, out, st, name) {
                fail(st, out, err, &e);
            }
        }
        [name, server] => {
            let mut once = st.clone();
            match use_server(ask, &mut once, server) {
                Ok(()) => {
                    if let Err(e) = lookup(ask, out, &once, name) {
                        fail(st, out, err, &e);
                    }
                }
                Err(msg) if bind => {
                    out.push_str(&msg);
                    out.push('\n');
                }
                Err(msg) => {
                    let _ = writeln!(out, "*** {msg}");
                }
            }
        }
        _ if bind => out.push_str("*** Invalid command\n"),
        _ => out.push_str("*** The command is not valid.\n"),
    }
    Flow::Next
}

/// A lookup that reached no server: BIND prints it with the answers,
/// QSH on standard error.
fn fail(st: &Settings, out: &mut String, err: &mut String, e: &str) {
    let to = if st.style == Style::Columns { out } else { err };
    to.push_str(e);
    to.push('\n');
}

/// BIND's `set debug` text of one exchange.
#[must_use]
pub fn debug_text(qname: &str, qtype: u16, qclass: u16, a: &Answer) -> String {
    let mut s = String::from("------------\n");
    s.push_str("    QUESTIONS:\n");
    let _ = writeln!(
        s,
        "\t{qname}, type = {}, class = {}",
        rtype::name(qtype),
        class::name(qclass)
    );
    for (title, rs) in [
        ("ANSWERS", &a.answers),
        ("AUTHORITY RECORDS", &a.authority),
        ("ADDITIONAL RECORDS", &a.additional),
    ] {
        let _ = writeln!(s, "    {title}:");
        for r in rs {
            let _ = writeln!(s, "    ->  {}", r.name);
            let body = match r.rtype {
                rtype::A | rtype::AAAA => format!("\tinternet address = {}\n", r.data),
                _ => record_lines(r, Style::Columns)
                    .split_once('\t')
                    .map_or_else(|| format!("\t{}\n", r.data), |(_, b)| format!("\t{b}")),
            };
            s.push_str(&body);
            let _ = writeln!(s, "\tttl = {}", r.ttl);
        }
    }
    s.push_str("------------\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake;

    impl Ask for Fake {
        fn ask(
            &mut self,
            name: &str,
            t: u16,
            _: Option<&str>,
            _: &Settings,
        ) -> Result<Answer, String> {
            let mut a = Answer {
                server: "10.0.0.53".into(),
                port: 53,
                qname: name.into(),
                ..Answer::default()
            };
            if name.starts_with("nosuch") {
                a.rcode = rcode::NXDOMAIN;
            } else if t == rtype::A {
                a.answers.push(Rec {
                    name: name.into(),
                    rtype: rtype::A,
                    ttl: 60,
                    data: "192.0.2.1".into(),
                });
            }
            Ok(a)
        }
    }

    #[test]
    fn lookups_in_both_styles() {
        for style in [Style::Fixed, Style::Columns] {
            let st = Settings::new(style);
            let mut out = String::new();
            assert_eq!(lookup(&mut Fake, &mut out, &st, "www.example.test"), Ok(0));
            assert_eq!(
                out,
                "Server:\t\t10.0.0.53\nAddress:\t10.0.0.53#53\n\nNon-authoritative answer:\nName:\twww.example.test\nAddress: 192.0.2.1\n\n"
            );
            let mut out = String::new();
            assert_eq!(
                lookup(&mut Fake, &mut out, &st, "nosuch.example.test"),
                Ok(1)
            );
            assert!(out.ends_with("** server can't find nosuch.example.test: NXDOMAIN\n\n"));
        }
    }

    #[test]
    fn interactive_commands() {
        let mut st = Settings::new(Style::Columns);
        let mut out = String::new();
        let mut err = String::new();
        let dflt = |_: &mut dyn Ask| "10.0.0.53".to_string();
        assert_eq!(
            command(
                &mut Fake,
                &mut out,
                &mut err,
                &mut st,
                "ls example.test",
                &dflt
            ),
            Flow::Next
        );
        assert_eq!(out, "The 'ls' command is not implemented.\n");
        out.clear();
        command(
            &mut Fake,
            &mut out,
            &mut err,
            &mut st,
            "set timeout=9",
            &dflt,
        );
        command(&mut Fake, &mut out, &mut err, &mut st, "set retry=2", &dflt);
        command(&mut Fake, &mut out, &mut err, &mut st, "set debug", &dflt);
        command(
            &mut Fake,
            &mut out,
            &mut err,
            &mut st,
            "set port=5353",
            &dflt,
        );
        assert_eq!(
            (st.timeout, st.retry, st.debug, st.port),
            (9, 2, true, 5353)
        );
        command(
            &mut Fake,
            &mut out,
            &mut err,
            &mut st,
            "set type=bogus",
            &dflt,
        );
        assert_eq!(out, "unknown query type: bogus\n");
        out.clear();
        command(
            &mut Fake,
            &mut out,
            &mut err,
            &mut st,
            "server 192.0.2.53",
            &dflt,
        );
        assert_eq!(
            out,
            "Default server: 192.0.2.53\nAddress: 192.0.2.53#5353\n\n"
        );
        assert_eq!(
            command(&mut Fake, &mut out, &mut err, &mut st, "exit", &dflt),
            Flow::Exit
        );
    }
}
