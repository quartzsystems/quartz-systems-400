// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `host [-aCdilrTvw] [-c class] [-N ndots] [-R retries] [-t type] [-W
//! wait] [-4] [-6] name [server]` as BIND 9.16 runs it: one line a
//! record; an address is looked up by its reverse name; with no type a
//! name is asked for its A, AAAA and MX records. `-v` shows each answer
//! as `dig` does, `-C` each name server's SOA, `-l` the zone.

use std::fmt::Write as _;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use super::{Env, Run, configured, server_addrs};
use crate::dns::client::{self, ClientError, Exchange, Options, new_id};
use crate::dns::dig::{Show, Style, data_of, sections, view_of};
use crate::dns::host::{
    line, nameserver, no_record, not_found, received, server_preamble, timed_out, trying,
};
use crate::dns::name::{Name, reverse, reverse_int};
use crate::dns::types::{class, rcode, rtype};
use crate::dns::wire::{Message, Rdata};

/// `host`'s options.
#[derive(Clone, Debug)]
#[allow(clippy::struct_excessive_bools)]
struct Opts {
    verbose: bool,
    soa: bool,
    list: bool,
    ip6int: bool,
    recurse: bool,
    tcp: bool,
    v4: bool,
    v6: bool,
    qtype: Option<u16>,
    qclass: u16,
    ndots: usize,
    tries: u32,
    wait: u32,
    name: String,
    server: Option<String>,
}

#[allow(clippy::too_many_lines)] // one arm per option
fn parse(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts {
        verbose: false,
        soa: false,
        list: false,
        ip6int: false,
        recurse: true,
        tcp: false,
        v4: false,
        v6: false,
        qtype: None,
        qclass: class::IN,
        ndots: 1,
        tries: 1,
        wait: 5,
        name: String::new(),
        server: None,
    };
    let mut ops = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        i += 1;
        let Some(flags) = a.strip_prefix('-').filter(|f| !f.is_empty()) else {
            ops.push(a.clone());
            continue;
        };
        for (at, c) in flags.char_indices() {
            match c {
                'a' => {
                    o.verbose = true;
                    o.qtype = Some(rtype::ANY);
                }
                'd' | 'v' => o.verbose = true,
                'C' => o.soa = true,
                'l' => o.list = true,
                'i' => o.ip6int = true,
                'r' => o.recurse = false,
                'T' => o.tcp = true,
                'w' => o.wait = 86_400,
                '4' => o.v4 = true,
                '6' => o.v6 = true,
                'c' | 'N' | 'R' | 't' | 'W' | 'm' => {
                    let rest = &flags[at + 1..];
                    let v = if rest.is_empty() {
                        let Some(v) = args.get(i) else {
                            return Err(format!("host: option requires an argument -- '{c}'"));
                        };
                        i += 1;
                        v.clone()
                    } else {
                        rest.to_string()
                    };
                    match c {
                        'c' => {
                            o.qclass = class::parse(&v)
                                .ok_or_else(|| format!("host: invalid class: {v}"))?;
                        }
                        'N' => {
                            o.ndots = v.parse().map_err(|_| format!("host: invalid ndots: {v}"))?;
                        }
                        'R' => {
                            let n: u32 = v
                                .parse()
                                .map_err(|_| format!("host: invalid retries: {v}"))?;
                            o.tries = n.max(1);
                        }
                        't' => {
                            o.qtype = Some(
                                rtype::parse(&v)
                                    .ok_or_else(|| format!("host: invalid type: {v}"))?,
                            );
                        }
                        'W' => {
                            o.wait = v
                                .parse::<u32>()
                                .map_err(|_| format!("host: invalid wait: {v}"))?
                                .max(1);
                        }
                        _ => {}
                    }
                    break;
                }
                _ => return Err(format!("host: invalid option -- '{c}'")),
            }
        }
    }
    match ops.as_slice() {
        [n] => o.name.clone_from(n),
        [n, s] => {
            o.name.clone_from(n);
            o.server = Some(s.clone());
        }
        _ => {
            return Err(
                "Usage: host [-aCdilrTvw] [-c class] [-N ndots] [-R number] [-t type] [-W time] [-4] [-6] hostname [server]"
                    .to_string(),
            );
        }
    }
    Ok(o)
}

fn options(o: &Opts, servers: Vec<SocketAddr>) -> Options {
    Options {
        servers,
        tcp: o.tcp || o.list,
        timeout: Duration::from_secs(u64::from(o.wait)),
        tries: o.tries,
        next_on_failure: true,
        ..Options::default()
    }
}

fn ask(
    env: &mut dyn Env,
    o: &Opts,
    name: &str,
    qtype: u16,
    opts: &Options,
) -> Result<Exchange, ClientError> {
    let n = Name::parse(name)?;
    let q = Message::query(new_id(), n, qtype, o.qclass, o.recurse);
    env.exchange(&q.encode()?, opts)
}

/// The verbose form of one answer.
fn verbose(out: &mut String, qname: &str, x: &Exchange) {
    out.push_str(&trying(qname.trim_end_matches('.')));
    let mut show = Show::all();
    show.additional = true;
    out.push_str(&sections(&view_of(&x.answer, false), &show, Style::Columns));
    out.push_str(&received(
        x.bytes.len(),
        &x.server.ip().to_string(),
        x.server.port(),
        x.elapsed.as_millis(),
    ));
}

/// Run `host` with `args` (the words after the program name).
#[allow(clippy::too_many_lines)]
pub fn run(env: &mut dyn Env, args: &[String]) -> Run {
    let o = match parse(args) {
        Ok(o) => o,
        Err(e) => return Run::usage(&e),
    };
    let mut r = Run::default();
    let servers = match &o.server {
        Some(s) => {
            let v = server_addrs(env, s, 53, o.v4, o.v6);
            let Some(first) = v.first() else {
                let _ = writeln!(r.err, ";; couldn't get address for '{s}': not found");
                r.status = 1;
                return r;
            };
            r.out
                .push_str(&server_preamble(s, &first.ip().to_string(), first.port()));
            v
        }
        None => configured(env, None, o.v4, o.v6),
    };
    let opts = options(&o, servers.clone());
    let addr = o.name.parse::<IpAddr>().ok();
    let qname = match addr {
        Some(a) if o.ip6int => reverse_int(a),
        Some(a) => reverse(a),
        None => o.name.clone(),
    };
    if o.list {
        return list(&o, &qname, &opts, r);
    }
    if o.soa {
        return soa(env, &o, &qname, &opts, r);
    }
    // An address is always asked for its PTR record, as BIND's host does.
    let types = match (addr, o.qtype) {
        (Some(_), _) => vec![rtype::PTR],
        (None, Some(t)) => vec![t],
        (None, None) => vec![rtype::A, rtype::AAAA, rtype::MX],
    };
    // The search list for a relative name.
    let search_list = env.search();
    let candidates = if addr.is_some() {
        vec![qname.clone()]
    } else {
        client::candidates(&qname, &search_list, o.ndots, true)
    };
    let mut answered: Vec<(Exchange, u16)> = Vec::new();
    let mut found_name = qname.clone();
    'names: for c in &candidates {
        answered.clear();
        for t in &types {
            let Ok(x) = ask(env, &o, c, *t, &opts) else {
                r.out.push_str(&timed_out());
                r.status = 1;
                return r;
            };
            let nx = x.answer.rcode() == rcode::NXDOMAIN;
            answered.push((x, *t));
            if nx {
                continue 'names;
            }
        }
        found_name.clone_from(c);
        break;
    }
    if let Some((bad, _)) = answered
        .iter()
        .find(|(x, _)| x.answer.rcode() != rcode::NOERROR)
    {
        if o.verbose {
            verbose(&mut r.out, &found_name, bad);
        }
        r.out
            .push_str(&not_found(o.name.trim_end_matches('.'), bad.answer.rcode()));
        r.status = 1;
        return r;
    }
    if o.verbose {
        for (x, _) in &answered {
            verbose(&mut r.out, &found_name, x);
            r.out.push('\n');
        }
        return r;
    }
    let mut seen: Vec<String> = Vec::new();
    for (x, t) in &answered {
        let mut any = false;
        for rec in &x.answer.answers {
            if rec.rtype != *t && rec.rtype != rtype::CNAME && *t != rtype::ANY {
                continue;
            }
            any = true;
            let l = line(&rec.name.bare(), rec.rtype, &data_of(rec));
            if !seen.contains(&l) {
                let _ = writeln!(r.out, "{l}");
                seen.push(l);
            }
        }
        if !any && o.qtype.is_some() {
            r.out
                .push_str(&no_record(found_name.trim_end_matches('.'), *t));
        }
    }
    r
}

/// `-l`: the zone's records by transfer.
fn list(o: &Opts, zone: &str, opts: &Options, mut r: Run) -> Run {
    let Ok(n) = Name::parse(zone) else {
        r.status = 1;
        return r;
    };
    let q = Message::query(new_id(), n, rtype::AXFR, o.qclass, false);
    let Ok(bytes) = q.encode() else {
        r.status = 1;
        return r;
    };
    let mut lines = String::new();
    let mut failed = None;
    let mut show = Show::all();
    show.comments = false;
    show.question = false;
    let got = client::transfer(&bytes, opts, &mut |m, _| {
        if m.rcode() != rcode::NOERROR {
            failed = Some(m.rcode());
            return;
        }
        if o.verbose {
            lines.push_str(&sections(&view_of(m, false), &show, Style::Columns));
        } else {
            for rec in &m.answers {
                if rec.rtype == rtype::SOA && !o.verbose {
                    continue;
                }
                let _ = writeln!(
                    lines,
                    "{}",
                    line(&rec.name.bare(), rec.rtype, &data_of(rec))
                );
            }
        }
    });
    match (got, failed) {
        (Ok(_), None) => r.out.push_str(&lines),
        (Ok(_), Some(code)) => {
            let _ = writeln!(r.out, "; Transfer failed.");
            r.out.push_str(&not_found(zone.trim_end_matches('.'), code));
            r.status = 1;
        }
        (Err(_), _) => {
            r.out.push_str(&timed_out());
            r.status = 1;
        }
    }
    r
}

/// `-C`: the SOA record from each of the zone's name servers.
fn soa(env: &mut dyn Env, o: &Opts, zone: &str, opts: &Options, mut r: Run) -> Run {
    let Ok(ns) = ask(env, o, zone, rtype::NS, opts) else {
        r.out.push_str(&timed_out());
        r.status = 1;
        return r;
    };
    if ns.answer.rcode() != rcode::NOERROR {
        r.out
            .push_str(&not_found(zone.trim_end_matches('.'), ns.answer.rcode()));
        r.status = 1;
        return r;
    }
    let mut names: Vec<Name> = ns
        .answer
        .answers
        .iter()
        .filter_map(|rec| match &rec.data {
            Rdata::Name(n) if rec.rtype == rtype::NS => Some(n.clone()),
            _ => None,
        })
        .collect();
    names.sort_by_key(ToString::to_string);
    for n in names {
        let addrs = server_addrs(env, &n.to_string(), 53, o.v4, o.v6);
        for a in addrs {
            let one = options(o, vec![a]);
            let mut nr = o.clone();
            nr.recurse = false;
            r.out.push_str(&nameserver(&a.ip().to_string()));
            match ask(env, &nr, zone, rtype::SOA, &one) {
                Ok(x) => {
                    for rec in x.answer.answers.iter().filter(|r| r.rtype == rtype::SOA) {
                        let _ = writeln!(
                            r.out,
                            "\t{}",
                            line(&rec.name.bare(), rec.rtype, &data_of(rec))
                        );
                    }
                }
                Err(_) => r.out.push_str(&timed_out()),
            }
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dns::fixture::{Server, sample};
    use crate::dns::run::args::words;
    use crate::dns::run::testenv::Fixed;

    #[test]
    fn host_lines() {
        let s = Server::start("127.0.0.1:0".parse().unwrap(), sample()).unwrap();
        let mut e = Fixed {
            servers: vec![s.addr],
            search: vec!["example.test".into()],
            files: Vec::new(),
        };
        let r = run(&mut e, &words("www.example.test"));
        assert_eq!(
            r.out,
            "www.example.test has address 192.0.2.10\nwww.example.test has IPv6 address 2001:db8::10\n"
        );
        let r = run(&mut e, &words("example.test"));
        assert!(
            r.out
                .contains("example.test mail is handled by 10 mail.example.test.\n")
        );
        let r = run(&mut e, &words("192.0.2.10"));
        assert_eq!(
            r.out,
            "10.2.0.192.in-addr.arpa domain name pointer www.example.test.\n"
        );
        let r = run(&mut e, &words("nosuch.example.test"));
        assert_eq!(r.status, 1);
        assert_eq!(r.out, "Host nosuch.example.test not found: 3(NXDOMAIN)\n");
        let r = run(&mut e, &words("-t a 192.0.2.10"));
        assert_eq!(
            r.out,
            "10.2.0.192.in-addr.arpa domain name pointer www.example.test.\n"
        );
        let r = run(&mut e, &words("-t mx www.example.test"));
        assert_eq!(r.out, "www.example.test has no MX record\n");
        let r = run(&mut e, &words("alias"));
        assert!(
            r.out
                .starts_with("alias.example.test is an alias for www.example.test.\n"),
            "{}",
            r.out
        );
        let r = run(&mut e, &words("-l example.test"));
        assert!(
            r.out.contains("www.example.test has address 192.0.2.10\n"),
            "{}",
            r.out
        );
        let r = run(&mut e, &words("-v -t txt example.test"));
        assert!(
            r.out
                .starts_with("Trying \"example.test\"\n;; ->>HEADER<<-"),
            "{}",
            r.out
        );
        assert!(r.out.contains("Received "), "{}", r.out);
    }
}
