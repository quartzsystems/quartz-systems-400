// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Dynamic updates (RFC 2136) as `nsupdate` takes them: a line at a
//! time (`server`, `local`, `zone`, `class`, `ttl`, `key`, `prereq`,
//! `update add|delete`, `show`, `send`, `answer`, `debug`, `quit`), the
//! update message built from them, the zone and its primary server
//! found by an `SOA` query when not given, signed with `TSIG` when a
//! key is set.

use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::client::{self, ClientError, Options};
use super::dig::{Show, Style, sections, view_of};
use super::name::Name;
use super::text::{parse_rdata, words};
use super::tsig::Key;
use super::types::{class, opcode, rcode, rtype};
use super::wire::{Header, Message, Question, Rdata, Record};

/// What a line did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    /// Read the next line.
    Next,
    /// `quit`, or the end of the input.
    Quit,
}

/// The session's settings and the update being built.
#[derive(Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct Session {
    /// The configured name servers (the `SOA` query goes to them).
    pub resolvers: Vec<IpAddr>,
    /// `server`: where the update goes.
    pub server: Option<SocketAddr>,
    /// `local`: the address to send from.
    pub local: Option<IpAddr>,
    /// `zone`.
    pub zone: Option<Name>,
    /// `class`.
    pub class: u16,
    /// `ttl`: the default TTL of an added record.
    pub ttl: Option<u32>,
    /// `key`, `-y`, `-k`.
    pub key: Option<Key>,
    /// `-v`: over TCP.
    pub tcp: bool,
    /// `debug`, `-d`.
    pub debug: bool,
    /// The time to wait for each answer.
    pub timeout: Duration,
    /// UDP tries.
    pub tries: u32,
    /// The whole time allowed for an update (0: none).
    pub limit: Duration,
    /// The default port.
    pub port: u16,
    prereqs: Vec<Record>,
    updates: Vec<Record>,
    last_answer: Option<Message>,
    /// A command failed (the status at the end).
    pub failed: bool,
}

impl Session {
    /// A session asking `resolvers` to find zones.
    #[must_use]
    pub fn new(resolvers: Vec<IpAddr>) -> Self {
        Self {
            resolvers,
            server: None,
            local: None,
            zone: None,
            class: class::IN,
            ttl: None,
            key: None,
            tcp: false,
            debug: false,
            timeout: Duration::from_secs(3),
            tries: 3,
            limit: Duration::from_secs(300),
            port: 53,
            prereqs: Vec::new(),
            updates: Vec::new(),
            last_answer: None,
            failed: false,
        }
    }

    fn options(&self, servers: Vec<SocketAddr>) -> Options {
        Options {
            servers,
            tcp: self.tcp,
            timeout: self.timeout,
            tries: self.tries.max(1),
            source: self.local,
            ..Options::default()
        }
    }

    fn message(&self, zone: &Name) -> Message {
        Message {
            header: Header {
                id: client::new_id(),
                opcode: opcode::UPDATE,
                ..Header::default()
            },
            questions: vec![Question {
                name: zone.clone(),
                qtype: rtype::SOA,
                qclass: self.class,
            }],
            answers: self.prereqs.clone(),
            authority: self.updates.clone(),
            additional: Vec::new(),
        }
    }

    /// One line; its output goes into `out`. A bad line is reported
    /// and leaves `failed` set.
    pub fn line(&mut self, line: &str, out: &mut String) -> Flow {
        let w = words(line);
        let Some(cmd) = w.first() else {
            if !self.updates.is_empty() || !self.prereqs.is_empty() {
                self.send(out);
            }
            return Flow::Next;
        };
        let cmd = cmd.to_ascii_lowercase();
        let rest = &w[1..];
        let r = match cmd.as_str() {
            "quit" => return Flow::Quit,
            "server" => self.set_server(rest),
            "local" => self.set_local(rest),
            "zone" => match rest.first().map(|z| Name::parse(z)) {
                Some(Ok(z)) => {
                    self.zone = Some(z);
                    Ok(())
                }
                _ => Err("could not read zone name".to_string()),
            },
            "class" => match rest.first().and_then(|c| class::parse(c)) {
                Some(c) => {
                    self.class = c;
                    Ok(())
                }
                None => Err("bad class name".to_string()),
            },
            "ttl" => match rest.first().and_then(|t| t.parse().ok()) {
                Some(t) => {
                    self.ttl = Some(t);
                    Ok(())
                }
                None => Err("ttl must be a number".to_string()),
            },
            "key" => self.set_key(rest),
            "gsstsig" | "oldgsstsig" | "realm" => {
                Err(format!("{cmd} is not supported on this system"))
            }
            "prereq" => self.prereq(rest),
            "update" => match rest.first().map(|s| s.to_ascii_lowercase()) {
                Some(op) if op == "add" => self.add(&rest[1..]),
                Some(op) if op == "delete" || op == "del" => self.delete(&rest[1..]),
                Some(op) => Err(format!("incorrect operation code: {op}")),
                None => Err("incorrect operation code".to_string()),
            },
            "add" => self.add(rest),
            "delete" | "del" => self.delete(rest),
            "show" => {
                out.push_str("Outgoing update query:\n");
                let zone = self.zone.clone().unwrap_or_default();
                out.push_str(&show(&self.message(&zone)));
                Ok(())
            }
            "send" => {
                self.send(out);
                Ok(())
            }
            "answer" => {
                if let Some(a) = &self.last_answer {
                    out.push_str("Answer:\n");
                    out.push_str(&show(a));
                }
                Ok(())
            }
            "debug" => {
                self.debug = true;
                Ok(())
            }
            _ => Err(format!("incorrect section name: {cmd}")),
        };
        if let Err(e) = r {
            out.push_str(&e);
            out.push('\n');
            self.failed = true;
        }
        Flow::Next
    }

    fn set_server(&mut self, rest: &[String]) -> Result<(), String> {
        let Some(s) = rest.first() else {
            return Err("could not read server name".to_string());
        };
        let port = match rest.get(1) {
            Some(p) => p.parse().map_err(|_| format!("bad port number '{p}'"))?,
            None => self.port,
        };
        let ip = match s.parse::<IpAddr>() {
            Ok(a) => a,
            Err(_) => self
                .address_of(s)
                .ok_or_else(|| format!("couldn't get address for '{s}': not found"))?,
        };
        self.server = Some(SocketAddr::new(ip, port));
        Ok(())
    }

    fn set_local(&mut self, rest: &[String]) -> Result<(), String> {
        match rest.first().map(|a| a.parse::<IpAddr>()) {
            Some(Ok(a)) => {
                self.local = Some(a);
                Ok(())
            }
            Some(Err(_)) => Err(format!("invalid address {}", rest[0])),
            None => Err("could not read local address".to_string()),
        }
    }

    fn set_key(&mut self, rest: &[String]) -> Result<(), String> {
        let (Some(name), Some(secret)) = (rest.first(), rest.get(1)) else {
            return Err("could not read key name".to_string());
        };
        let k = Key::from_spec(&format!("{name}:{secret}")).map_err(|e| e.to_string())?;
        self.key = Some(k);
        Ok(())
    }

    fn address_of(&self, name: &str) -> Option<IpAddr> {
        let o = self.options(client::addrs(&self.resolvers, 53));
        for t in [rtype::A, rtype::AAAA] {
            let x = client::search(name, t, class::IN, &[], 1, true, &o).ok()?;
            for r in &x.answer.answers {
                match r.data {
                    Rdata::A(a) => return Some(IpAddr::V4(a)),
                    Rdata::Aaaa(a) => return Some(IpAddr::V6(a)),
                    _ => {}
                }
            }
        }
        None
    }

    fn prereq(&mut self, rest: &[String]) -> Result<(), String> {
        let Some(kind) = rest.first().map(|k| k.to_ascii_lowercase()) else {
            return Err("could not read prerequisite type".to_string());
        };
        let name = rest
            .get(1)
            .and_then(|n| Name::parse(n).ok())
            .ok_or_else(|| "could not read owner name".to_string())?;
        let empty = Rdata::Unknown(Vec::new());
        let rec = |class, rtype, data| Record {
            name: name.clone(),
            rtype,
            class,
            ttl: 0,
            data,
        };
        let r = match kind.as_str() {
            "nxdomain" => rec(class::NONE, rtype::ANY, empty),
            "yxdomain" => rec(class::ANY, rtype::ANY, empty),
            "nxrrset" | "yxrrset" => {
                let (t, data_at) = Self::type_at(&rest[2..])?;
                let data = &rest[2 + data_at..];
                if kind == "nxrrset" {
                    if !data.is_empty() {
                        return Err("nxrrset takes no data".to_string());
                    }
                    rec(class::NONE, t, empty)
                } else if data.is_empty() {
                    rec(class::ANY, t, empty)
                } else {
                    rec(self.class, t, parse_rdata(t, data)?)
                }
            }
            _ => return Err(format!("incorrect operation code: {kind}")),
        };
        self.prereqs.push(r);
        Ok(())
    }

    /// The type at the start of `w` (after an optional class); the type
    /// and where the data starts.
    fn type_at(w: &[String]) -> Result<(u16, usize), String> {
        let mut i = 0;
        if w.first()
            .is_some_and(|c| class::parse(c).is_some() && rtype::parse(c).is_none())
        {
            i = 1;
        }
        let t = w
            .get(i)
            .and_then(|t| rtype::parse(t))
            .ok_or_else(|| "could not read record type".to_string())?;
        Ok((t, i + 1))
    }

    fn add(&mut self, rest: &[String]) -> Result<(), String> {
        let name = rest
            .first()
            .and_then(|n| Name::parse(n).ok())
            .ok_or_else(|| "could not read owner name".to_string())?;
        let mut i = 1;
        let ttl = match rest.get(1).and_then(|t| t.parse::<u32>().ok()) {
            Some(t) => {
                i = 2;
                t
            }
            None => self
                .ttl
                .ok_or_else(|| "ttl must be specified".to_string())?,
        };
        let (t, at) = Self::type_at(&rest[i..])?;
        let data = &rest[i + at..];
        if data.is_empty() {
            return Err("failed to read rdata".to_string());
        }
        let rd = parse_rdata(t, data)?;
        self.updates.push(Record {
            name,
            rtype: t,
            class: self.class,
            ttl,
            data: rd,
        });
        Ok(())
    }

    fn delete(&mut self, rest: &[String]) -> Result<(), String> {
        let name = rest
            .first()
            .and_then(|n| Name::parse(n).ok())
            .ok_or_else(|| "could not read owner name".to_string())?;
        let mut i = 1;
        if rest.get(1).is_some_and(|t| t.parse::<u32>().is_ok()) {
            i = 2;
        }
        let empty = Rdata::Unknown(Vec::new());
        if rest.len() <= i {
            self.updates.push(Record {
                name,
                rtype: rtype::ANY,
                class: class::ANY,
                ttl: 0,
                data: empty,
            });
            return Ok(());
        }
        let (t, at) = Self::type_at(&rest[i..])?;
        let data = &rest[i + at..];
        let r = if data.is_empty() {
            Record {
                name,
                rtype: t,
                class: class::ANY,
                ttl: 0,
                data: empty,
            }
        } else {
            Record {
                name,
                rtype: t,
                class: class::NONE,
                ttl: 0,
                data: parse_rdata(t, data)?,
            }
        };
        self.updates.push(r);
        Ok(())
    }

    /// The zone and the server: as set, or from an `SOA` query for the
    /// first name the update changes.
    fn target(&mut self, out: &mut String) -> Result<(Name, SocketAddr), String> {
        if let (Some(z), Some(s)) = (&self.zone, self.server) {
            return Ok((z.clone(), s));
        }
        let first = self
            .updates
            .first()
            .or(self.prereqs.first())
            .map(|r| r.name.clone())
            .ok_or_else(|| "no update to send".to_string())?;
        let servers = match self.server {
            Some(s) => vec![s],
            None => client::addrs(&self.resolvers, 53),
        };
        let o = self.options(servers);
        let q = Message::query(
            client::new_id(),
            first.clone(),
            rtype::SOA,
            self.class,
            true,
        );
        let x = client::exchange(&q.encode().map_err(|e| e.to_string())?, &o)
            .map_err(|e| comm_failed(&e))?;
        if self.debug {
            out.push_str("Reply from SOA query:\n");
            out.push_str(&show(&x.answer));
        }
        let soa = x
            .answer
            .answers
            .iter()
            .chain(&x.answer.authority)
            .find(|r| r.rtype == rtype::SOA)
            .cloned()
            .ok_or_else(|| "; Communication with server failed: no SOA found".to_string())?;
        let zone = self.zone.clone().unwrap_or(soa.name.clone());
        let server = if let Some(s) = self.server {
            s
        } else {
            let Rdata::Soa { mname, .. } = &soa.data else {
                return Err("no SOA found".to_string());
            };
            let ip = self
                .address_of(&mname.to_string())
                .ok_or_else(|| format!("couldn't get address for '{mname}': not found"))?;
            SocketAddr::new(ip, self.port)
        };
        Ok((zone, server))
    }

    /// `send`: the update to its server; the answer kept for `answer`.
    fn send(&mut self, out: &mut String) {
        let r = self.send_inner(out);
        self.prereqs.clear();
        self.updates.clear();
        if let Err(e) = r {
            out.push_str(&e);
            out.push('\n');
            self.failed = true;
        }
    }

    fn send_inner(&mut self, out: &mut String) -> Result<(), String> {
        let (zone, server) = self.target(out)?;
        let m = self.message(&zone);
        if self.debug {
            out.push_str("Outgoing update query:\n");
            out.push_str(&show(&m));
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let (bytes, mac) = match &self.key {
            Some(k) => {
                let (b, mac) = k.sign(&m, now, 300).map_err(|e| e.to_string())?;
                (b, Some(mac))
            }
            None => (m.encode().map_err(|e| e.to_string())?, None),
        };
        let o = self.options(vec![server]);
        let x = client::exchange(&bytes, &o).map_err(|e| comm_failed(&e))?;
        if let (Some(k), Some(mac)) = (&self.key, &mac)
            && x.answer.rcode() != rcode::NOTAUTH
        {
            k.verify(&x.bytes, mac)
                .map_err(|e| format!("; TSIG error with server: {e}"))?;
        }
        if self.debug {
            out.push_str("Reply from update query:\n");
            out.push_str(&show(&x.answer));
        }
        let rc = x.answer.rcode();
        self.last_answer = Some(x.answer);
        if rc != rcode::NOERROR {
            return Err(format!("update failed: {}", rcode::name(rc)));
        }
        Ok(())
    }
}

fn comm_failed(e: &ClientError) -> String {
    match e {
        ClientError::TimedOut => "; Communication with server failed: timed out".to_string(),
        e => format!("; Communication with server failed: {e}"),
    }
}

/// A message as `show` and `answer` print it.
#[must_use]
pub fn show(m: &Message) -> String {
    let v = view_of(m, false);
    sections(&v, &Show::all(), Style::Columns)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_build_the_update() {
        let mut s = Session::new(Vec::new());
        let mut out = String::new();
        s.line("zone example.test", &mut out);
        s.line("server 127.0.0.1 5353", &mut out);
        s.line("prereq nxdomain new.example.test", &mut out);
        s.line("update add new.example.test 300 A 192.0.2.99", &mut out);
        s.line(
            "update add new.example.test 300 IN TXT \"two words\"",
            &mut out,
        );
        s.line("update delete old.example.test A", &mut out);
        s.line("update delete gone.example.test", &mut out);
        assert!(out.is_empty(), "{out}");
        let m = s.message(&Name::parse("example.test").unwrap());
        assert_eq!(m.header.opcode, opcode::UPDATE);
        assert_eq!(m.answers.len(), 1);
        assert_eq!(m.answers[0].class, class::NONE);
        assert_eq!(m.authority.len(), 4);
        assert_eq!(
            m.authority[1].data,
            Rdata::Strings(vec![b"two words".to_vec()])
        );
        assert_eq!(
            (m.authority[2].class, m.authority[2].rtype),
            (class::ANY, rtype::A)
        );
        assert_eq!(
            (m.authority[3].class, m.authority[3].rtype),
            (class::ANY, rtype::ANY)
        );
        s.line("show", &mut out);
        assert!(out.starts_with("Outgoing update query:\n;; ->>HEADER<<- opcode: UPDATE"));
        assert!(out.contains(";; UPDATE SECTION:\nnew.example.test.\t300\tIN\tA\t192.0.2.99\n"));
        out.clear();
        s.line("bogus", &mut out);
        assert_eq!(out, "incorrect section name: bogus\n");
        assert!(s.failed);
        assert_eq!(s.line("quit", &mut out), Flow::Quit);
    }
}
