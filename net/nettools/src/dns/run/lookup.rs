// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `nslookup` as BIND 9.16 runs it: one name (`nslookup name
//! [server]`) or a session read line by line (`set type=`, `server`,
//! `lserver`, `set debug` ...), over the session in
//! [`crate::dns::nslookup`] in BIND's wording.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use super::{Env, Run, configured};
use crate::dns::client::{self, ClientError, Options, new_id};
use crate::dns::dig::{Style, data_of};
use crate::dns::name::Name;
use crate::dns::nslookup::{
    Answer, Ask, Flow, Rec, Settings, command, debug_text, lookup, use_server,
};
use crate::dns::types::rtype;
use crate::dns::wire::{Message, Record};

/// The session asking through the client.
struct Asker<'a> {
    env: &'a mut dyn Env,
}

fn rec(r: &Record) -> Rec {
    Rec {
        name: r.name.bare(),
        rtype: r.rtype,
        ttl: r.ttl,
        data: data_of(r),
    }
}

impl Ask for Asker<'_> {
    fn ask(
        &mut self,
        name: &str,
        qtype: u16,
        server: Option<&str>,
        s: &Settings,
    ) -> Result<Answer, String> {
        let port = (s.port != 53).then_some(s.port);
        let servers: Vec<SocketAddr> = match server.and_then(|a| a.parse::<IpAddr>().ok()) {
            Some(a) => vec![SocketAddr::new(a, s.port)],
            None => configured(&*self.env, port, false, false),
        };
        let opts = Options {
            servers,
            tcp: s.vc,
            timeout: Duration::from_secs(u64::from(s.timeout)),
            tries: s.retry,
            next_on_failure: true,
            ..Options::default()
        };
        let mut search_list = self.env.search();
        if let Some(d) = &s.domain {
            search_list = vec![d.clone()];
        }
        let names = if s.search {
            client::candidates(
                name,
                &search_list,
                usize::try_from(s.ndots).unwrap_or(1),
                true,
            )
        } else {
            vec![name.trim_end_matches('.').to_string()]
        };
        let mut last = None;
        for c in names {
            let n = Name::parse(&c).map_err(|e| format!("*** Invalid name {c}: {e}"))?;
            let q = Message::query(new_id(), n, qtype, s.class, s.recurse);
            let bytes = q.encode().map_err(|e| e.to_string())?;
            match self.env.exchange(&bytes, &opts) {
                Ok(x) => {
                    let m = &x.answer;
                    let qname = m
                        .questions
                        .first()
                        .map_or_else(|| c.clone(), |q| q.name.bare());
                    let mut a = Answer {
                        server: x.server.ip().to_string(),
                        port: x.server.port(),
                        rcode: m.rcode(),
                        authoritative: m.header.aa,
                        qname: qname.clone(),
                        answers: m.answers.iter().map(rec).collect(),
                        authority: m.authority.iter().map(rec).collect(),
                        additional: m
                            .additional
                            .iter()
                            .filter(|r| r.rtype != rtype::OPT)
                            .map(rec)
                            .collect(),
                        debug: None,
                    };
                    if s.debug {
                        a.debug = Some(debug_text(&qname, qtype, s.class, &a));
                    }
                    let nx = a.rcode == crate::dns::types::rcode::NXDOMAIN;
                    last = Some(a);
                    if !nx {
                        break;
                    }
                }
                Err(ClientError::Wire(e)) => return Err(format!(";; Got bad packet: {e}")),
                Err(_) => {
                    return Err(";; connection timed out; no servers could be reached".into());
                }
            }
        }
        last.ok_or_else(|| ";; connection timed out; no servers could be reached".into())
    }
}

/// The configured server's address (`set all`, a session's start).
fn default_server(ask: &mut dyn Ask) -> String {
    let st = Settings::new(Style::Columns);
    ask.ask(".", rtype::NS, None, &st)
        .map(|a| a.server)
        .unwrap_or_default()
}

/// `nslookup name [server]`: one lookup; status 1 when it found
/// nothing.
pub fn run(env: &mut dyn Env, name: &str, server: Option<&str>) -> Run {
    let mut r = Run::default();
    let mut st = Settings::new(Style::Columns);
    let mut asker = Asker { env };
    if let Some(s) = server
        && let Err(e) = use_server(&mut asker, &mut st, s)
    {
        r.out.push_str(&e);
        r.out.push('\n');
        r.status = 1;
        return r;
    }
    match lookup(&mut asker, &mut r.out, &st, name) {
        Ok(status) => r.status = status,
        Err(e) => {
            r.out.push_str(&e);
            r.out.push('\n');
            r.status = 1;
        }
    }
    r
}

/// An interactive session.
#[derive(Clone, Debug)]
pub struct Session {
    /// The settings so far.
    pub settings: Settings,
}

impl Session {
    /// A session on the configured servers, or on `server`.
    pub fn new(env: &mut dyn Env, server: Option<&str>) -> (Self, String) {
        let mut st = Settings::new(Style::Columns);
        let mut out = String::new();
        if let Some(s) = server {
            let mut asker = Asker { env };
            if let Err(e) = use_server(&mut asker, &mut st, s) {
                out.push_str(&e);
                out.push('\n');
            }
        }
        (Self { settings: st }, out)
    }

    /// One line typed; what it printed and whether the session goes on.
    pub fn line(&mut self, env: &mut dyn Env, line: &str) -> (String, Flow) {
        let mut out = String::new();
        let mut err = String::new();
        let mut asker = Asker { env };
        let flow = command(
            &mut asker,
            &mut out,
            &mut err,
            &mut self.settings,
            line,
            &default_server,
        );
        out.push_str(&err);
        (out, flow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dns::fixture::{Server, sample};
    use crate::dns::run::testenv::Fixed;

    #[test]
    fn one_name_and_a_session() {
        let s = Server::start("127.0.0.1:0".parse().unwrap(), sample()).unwrap();
        let mut e = Fixed {
            servers: vec![s.addr],
            search: vec!["example.test".into()],
            files: Vec::new(),
        };
        let r = run(&mut e, "www", None);
        assert_eq!(r.status, 0);
        let srv = s.addr.ip();
        let port = s.addr.port();
        assert_eq!(
            r.out,
            format!(
                "Server:\t\t{srv}\nAddress:\t{srv}#{port}\n\nName:\twww.example.test\nAddress: 192.0.2.10\nName:\twww.example.test\nAddress: 2001:db8::10\n\n"
            )
        );
        let r = run(&mut e, "nosuch.example.test", None);
        assert_eq!(r.status, 1);
        assert!(
            r.out
                .ends_with("** server can't find nosuch.example.test: NXDOMAIN\n\n")
        );
        let (mut sess, first) = Session::new(&mut e, None);
        assert_eq!(first, "");
        let (out, _) = sess.line(&mut e, "set type=mx");
        assert_eq!(out, "");
        let (out, _) = sess.line(&mut e, "example.test");
        assert!(
            out.contains("example.test\tmail exchanger = 10 mail.example.test.\n"),
            "{out}"
        );
        let (out, _) = sess.line(&mut e, "ls example.test");
        assert_eq!(out, "The 'ls' command is not implemented.\n");
        let (_, flow) = sess.line(&mut e, "exit");
        assert_eq!(flow, Flow::Exit);
    }
}
