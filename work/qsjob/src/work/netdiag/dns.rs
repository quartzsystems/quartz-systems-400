// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The diagnostics' DNS lookup: `dig` from `nettools::dns`, as the `DIG`
//! command runs it, against `CHGTCPDMN`'s name servers and search list
//! (read again at each start, [`super::HostNames`]) or the server the
//! form names. The answer is dig's text; a failure is `DNS0024`, as the
//! command ends.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use netdiag::engines::Lookups;
use netdiag::jobs::Sink;
use netdiag::model::{Line, Lookup};
use nettools::dns::dig::when;
use nettools::dns::run::{Env, dig};

use super::HostNames;

/// Lookups over the configured name servers.
pub struct DnsLookups {
    /// The TCP/IP configuration last read.
    pub names: Arc<HostNames>,
}

/// What a lookup reaches: the configuration and the clock; no files.
struct LookupEnv {
    names: Arc<HostNames>,
}

impl Env for LookupEnv {
    fn servers(&self) -> Vec<SocketAddr> {
        let cfg = self.names.cfg();
        cfg.dns
            .iter()
            .map(|a| SocketAddr::new(*a, cfg.port))
            .collect()
    }

    fn search(&self) -> Vec<String> {
        let cfg = self.names.cfg();
        if cfg.dmn_sch_list.is_empty() && !cfg.dmn_name.is_empty() {
            return vec![cfg.dmn_name.clone()];
        }
        cfg.dmn_sch_list.clone()
    }

    fn now(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }

    fn when(&self) -> String {
        when(self.now(), 0)
    }

    fn read(&mut self, path: &str) -> Result<String, String> {
        Err(format!("{path}: not read by a lookup"))
    }
}

/// `dig`'s arguments for `l`: `-x` for an address's name.
pub fn args(l: &Lookup) -> Vec<String> {
    let mut a = if l.rtype == "PTR" && l.name.parse::<IpAddr>().is_ok() {
        vec!["-x".to_string(), l.name.clone()]
    } else {
        vec![l.name.clone(), l.rtype.clone()]
    };
    if !l.server.is_empty() {
        a.push(format!("@{}", l.server));
    }
    if l.tcp {
        a.push("+tcp".into());
    }
    a
}

/// The data of the answer section's records.
pub fn answers(out: &str) -> Vec<String> {
    out.lines()
        .skip_while(|l| !l.starts_with(";; ANSWER SECTION:"))
        .skip(1)
        .take_while(|l| !l.trim().is_empty())
        .filter_map(|l| l.split('\t').rfind(|f| !f.is_empty()))
        .map(|d| d.trim().to_string())
        .collect()
}

/// `*CHAR *VARY 2` message data.
fn vary(s: &str) -> Vec<u8> {
    let b = ccsid::to_ebcdic(s).unwrap_or_default();
    let mut v = u16::try_from(b.len()).unwrap_or(0).to_be_bytes().to_vec();
    v.extend_from_slice(&b);
    v
}

/// `DNS0024` for a run that ended with `status`, `why` its last line.
fn ended(status: i32, why: &str) -> Line {
    let mut data = vary("DIG");
    data.extend(vary(why));
    data.extend(status.to_be_bytes());
    let text = msgf::source::product_files()
        .into_iter()
        .find(|(_, _, f)| f.name == "QTOBMSGF")
        .and_then(|(_, _, f)| f.find("DNS0024").map(|d| d.format(&data)))
        .unwrap_or_default();
    Line::new("DNS0024", text)
}

impl Lookups for DnsLookups {
    fn lookup(&self, l: &Lookup, out: &Sink) -> Result<(), Line> {
        let mut env = LookupEnv {
            names: Arc::clone(&self.names),
        };
        let run = dig::run(&mut env, &args(l));
        for t in run.out.lines().chain(run.err.lines()) {
            out.text(t);
        }
        if run.status != 0 {
            let why = run
                .err
                .lines()
                .chain(run.out.lines())
                .rfind(|t| !t.trim().is_empty())
                .unwrap_or_default()
                .trim_start_matches(';')
                .trim()
                .to_string();
            return Err(ended(run.status, &why));
        }
        let found = answers(&run.out);
        if !found.is_empty() {
            out.fact("Resolved to", found.join(", "));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use netdiag::model::Lookup;

    #[test]
    fn dig_arguments() {
        let l = Lookup {
            name: "10.0.2.2".into(),
            rtype: "PTR".into(),
            server: "10.0.2.3".into(),
            tcp: true,
        };
        assert_eq!(super::args(&l), ["-x", "10.0.2.2", "@10.0.2.3", "+tcp"]);
        let l = Lookup {
            name: "example.com".into(),
            rtype: "MX".into(),
            ..Lookup::default()
        };
        assert_eq!(super::args(&l), ["example.com", "MX"]);
    }

    #[test]
    fn the_answer_section() {
        let out = ";; QUESTION SECTION:\n;a.example.\t\tIN\tA\n\n;; ANSWER SECTION:\na.example.\t\t300\tIN\tA\t10.0.0.1\na.example.\t\t300\tIN\tA\t10.0.0.2\n\n;; Query time: 1 msec\n";
        assert_eq!(super::answers(out), ["10.0.0.1", "10.0.0.2"]);
    }

    #[test]
    fn a_failure_is_dns0024() {
        let l = super::ended(9, "connection timed out; no servers could be reached");
        assert_eq!(l.id, "DNS0024");
        assert!(
            l.text.contains("DIG") && l.text.contains("timed out"),
            "{}",
            l.text
        );
    }
}
