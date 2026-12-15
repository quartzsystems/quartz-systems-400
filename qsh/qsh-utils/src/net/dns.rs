// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! What `nslookup`, `host` and `dig` share: asking the system's
//! resolver and turning its answer into the forms of the DNS engine
//! (`nettools::dns`), which prints for the utilities and the CL
//! commands alike.

use std::net::IpAddr;

use nettools::dns::dig::{Line, Show, Style, View, sections};
use nettools::dns::name::absolute;
use nettools::dns::nslookup::{Answer, Ask, Rec, Settings};
use nettools::dns::types::{rcode, rtype};
use qsh::sys::{DnsAnswer, DnsQuery, DnsRecord, SysError, UtilCtx};

/// Ask the system's resolver.
pub fn ask(
    cx: &UtilCtx<'_>,
    name: &str,
    ty: u16,
    server: Option<&str>,
    recurse: bool,
) -> Result<DnsAnswer, SysError> {
    cx.sys.resolver()?.query(&DnsQuery {
        name: name.to_string(),
        rtype: ty,
        server: server.map(ToString::to_string),
        recurse,
    })
}

/// The address in a string, if it is one.
pub fn ip(s: &str) -> Option<IpAddr> {
    s.parse().ok()
}

/// The type of a `-type=`/`-t` value, in any case.
pub fn parse_type(s: &str) -> Option<u16> {
    rtype::parse(s)
}

/// A record as the engine's session sees it.
pub fn rec(r: &DnsRecord) -> Rec {
    Rec {
        name: r.name.clone(),
        rtype: r.rtype,
        ttl: r.ttl,
        data: r.data.clone(),
    }
}

/// An answer as the engine's session sees it.
pub fn answer(a: &DnsAnswer) -> Answer {
    let all = |rs: &[DnsRecord]| rs.iter().map(rec).collect();
    Answer {
        server: a.server.clone(),
        port: a.port,
        rcode: u16::from(a.rcode),
        authoritative: a.authoritative,
        qname: a.qname.clone(),
        answers: all(&a.answers),
        authority: all(&a.authority),
        additional: all(&a.additional),
        debug: None,
    }
}

/// An answer as `dig` prints it: QUERY, id 1, `qr rd ra` and `aa`
/// when the server has authority.
pub fn view(a: &DnsAnswer, qname: &str, qtype: u16) -> View {
    let mut flags = vec!["qr".to_string()];
    if a.authoritative {
        flags.push("aa".to_string());
    }
    flags.push("rd".to_string());
    flags.push("ra".to_string());
    let lines = |rs: &[DnsRecord]| {
        rs.iter()
            .map(|r| Line {
                name: absolute(&r.name),
                ttl: r.ttl,
                class: "IN".to_string(),
                rtype: rtype::name(r.rtype),
                data: r.data.clone(),
            })
            .collect()
    };
    let q = if a.qname.is_empty() { qname } else { &a.qname };
    View {
        opcode: "QUERY".to_string(),
        status: rcode::name(u16::from(a.rcode)),
        id: 1,
        flags,
        counts: [1, a.answers.len(), a.authority.len(), a.additional.len()],
        opt: None,
        question: vec![(absolute(q), "IN".to_string(), rtype::name(qtype))],
        answer: lines(&a.answers),
        authority: lines(&a.authority),
        additional: lines(&a.additional),
    }
}

/// The header and sections of an answer in QSH's layout.
pub fn print(a: &DnsAnswer, qname: &str, qtype: u16, show: &Show) -> String {
    sections(&view(a, qname, qtype), show, Style::Fixed)
}

/// The engine's session asking through the system's resolver.
pub struct Resolver<'a, 'b> {
    /// The utility's context.
    pub cx: &'a UtilCtx<'b>,
}

impl Ask for Resolver<'_, '_> {
    fn ask(
        &mut self,
        name: &str,
        qtype: u16,
        server: Option<&str>,
        s: &Settings,
    ) -> Result<Answer, String> {
        ask(self.cx, name, qtype, server, s.recurse)
            .map(|a| answer(&a))
            .map_err(|e| format!("No name server could be reached: {}", e.errno.text()))
    }
}
