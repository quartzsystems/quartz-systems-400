// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Names to addresses and back for the SQL services: `DNS_LOOKUP`
//! asks for a name's `A` and `AAAA` records through the search list,
//! `DNS_LOOKUP_IP` for an address's `PTR` record.

use std::net::IpAddr;

use super::client::{self, ClientError, Options};
use super::name;
use super::types::{class, rcode, rtype};
use super::wire::Rdata;

/// A name's addresses and the flags of the answers that gave them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Addresses {
    /// IPv4 first, then IPv6, each in the order answered.
    pub addrs: Vec<IpAddr>,
    /// Every answer was authoritative.
    pub authoritative: bool,
    /// Every answer had the authentic data flag.
    pub authenticated: bool,
}

/// The addresses of `name` through `search` (names with fewer than one
/// dot are tried with each domain first). A name that does not exist
/// has none.
pub fn addresses(name: &str, search: &[String], o: &Options) -> Result<Addresses, ClientError> {
    let mut out = Addresses {
        authoritative: true,
        authenticated: true,
        ..Addresses::default()
    };
    let mut answered = false;
    for qtype in [rtype::A, rtype::AAAA] {
        let x = client::search(name, qtype, class::IN, search, 1, true, o)?;
        let m = &x.answer;
        if m.rcode() != rcode::NOERROR {
            continue;
        }
        let found: Vec<IpAddr> = m
            .answers
            .iter()
            .filter_map(|r| match r.data {
                Rdata::A(a) => Some(IpAddr::V4(a)),
                Rdata::Aaaa(a) => Some(IpAddr::V6(a)),
                _ => None,
            })
            .collect();
        if found.is_empty() {
            continue;
        }
        answered = true;
        out.authoritative &= m.header.aa;
        out.authenticated &= m.header.ad;
        for a in found {
            if !out.addrs.contains(&a) {
                out.addrs.push(a);
            }
        }
    }
    if !answered {
        out.authoritative = false;
        out.authenticated = false;
    }
    Ok(out)
}

/// The host name of `addr` from its `PTR` record, without the final
/// dot; `None` when it has none.
pub fn name_of(addr: IpAddr, o: &Options) -> Result<Option<String>, ClientError> {
    let x = client::search(
        &format!("{}.", name::reverse(addr)),
        rtype::PTR,
        class::IN,
        &[],
        1,
        true,
        o,
    )?;
    Ok(x.answer.answers.iter().find_map(|r| match &r.data {
        Rdata::Name(n) if r.rtype == rtype::PTR => Some(n.bare()),
        _ => None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dns::fixture::{Server, sample};

    fn opts(s: &Server) -> Options {
        Options {
            servers: vec![s.addr],
            timeout: std::time::Duration::from_secs(2),
            tries: 1,
            ..Options::default()
        }
    }

    #[test]
    fn names_and_addresses() {
        let s = Server::start("127.0.0.1:0".parse().unwrap(), sample()).unwrap();
        let o = opts(&s);
        let a = addresses("www", &["example.test".into()], &o).unwrap();
        assert!(!a.addrs.is_empty(), "{a:?}");
        assert!(a.authoritative);
        let none = addresses("nowhere.example.test", &[], &o).unwrap();
        assert!(none.addrs.is_empty());
        assert!(!none.authoritative);
        let back = name_of(a.addrs[0], &o).unwrap();
        assert!(back.is_some(), "{back:?}");
    }
}
