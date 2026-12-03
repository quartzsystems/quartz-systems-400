// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Object identifiers: dotted text, order (lexicographic, as SNMP orders
//! them) and the names the command line accepts.

use std::fmt;
use std::str::FromStr;

use crate::Error;

/// An object identifier.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Oid(pub Vec<u32>);

impl Oid {
    /// From arcs.
    pub fn new(arcs: &[u32]) -> Oid {
        Oid(arcs.to_vec())
    }

    /// The arcs.
    pub fn arcs(&self) -> &[u32] {
        &self.0
    }

    /// This OID with more arcs.
    #[must_use]
    pub fn child(&self, more: &[u32]) -> Oid {
        let mut v = self.0.clone();
        v.extend_from_slice(more);
        Oid(v)
    }

    /// Whether `self` is under (or equal to) `prefix`.
    pub fn starts_with(&self, prefix: &[u32]) -> bool {
        self.0.starts_with(prefix)
    }

    /// The arcs after `prefix`, when under it.
    pub fn suffix(&self, prefix: &[u32]) -> Option<&[u32]> {
        self.0.strip_prefix(prefix)
    }

    /// Parses dotted text or a name from [`NAMES`] with an optional suffix
    /// (`sysDescr.0`, `ifTable`, `.1.3.6.1`).
    pub fn parse(s: &str) -> Result<Oid, Error> {
        let s = s.trim().trim_start_matches('.');
        let bad = || Error::Usage(format!("bad OID {s}"));
        let (head, tail) = s.split_once('.').unwrap_or((s, ""));
        let mut arcs = if head.chars().all(|c| c.is_ascii_digit()) {
            vec![head.parse().map_err(|_| bad())?]
        } else {
            NAMES
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(head))
                .map(|(_, a)| a.to_vec())
                .ok_or_else(bad)?
        };
        if !tail.is_empty() {
            for a in tail.split('.') {
                arcs.push(a.parse().map_err(|_| bad())?);
            }
        }
        if arcs.len() < 2 || arcs[0] > 2 || (arcs[0] < 2 && arcs[1] >= 40) {
            return Err(bad());
        }
        Ok(Oid(arcs))
    }
}

impl From<&[u32]> for Oid {
    fn from(a: &[u32]) -> Oid {
        Oid(a.to_vec())
    }
}

impl FromStr for Oid {
    type Err = Error;
    fn from_str(s: &str) -> Result<Oid, Error> {
        Oid::parse(s)
    }
}

impl fmt::Display for Oid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, a) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(".")?;
            }
            write!(f, "{a}")?;
        }
        Ok(())
    }
}

/// Names the command line takes for an OID's head.
pub const NAMES: &[(&str, &[u32])] = &[
    ("iso", &[1, 3]),
    ("internet", &[1, 3, 6, 1]),
    ("mib-2", &[1, 3, 6, 1, 2, 1]),
    ("system", &[1, 3, 6, 1, 2, 1, 1]),
    ("sysDescr", &[1, 3, 6, 1, 2, 1, 1, 1]),
    ("sysObjectID", &[1, 3, 6, 1, 2, 1, 1, 2]),
    ("sysUpTime", &[1, 3, 6, 1, 2, 1, 1, 3]),
    ("sysContact", &[1, 3, 6, 1, 2, 1, 1, 4]),
    ("sysName", &[1, 3, 6, 1, 2, 1, 1, 5]),
    ("sysLocation", &[1, 3, 6, 1, 2, 1, 1, 6]),
    ("sysServices", &[1, 3, 6, 1, 2, 1, 1, 7]),
    ("sysORTable", &[1, 3, 6, 1, 2, 1, 1, 9]),
    ("interfaces", &[1, 3, 6, 1, 2, 1, 2]),
    ("ifNumber", &[1, 3, 6, 1, 2, 1, 2, 1]),
    ("ifTable", &[1, 3, 6, 1, 2, 1, 2, 2]),
    ("ifEntry", &[1, 3, 6, 1, 2, 1, 2, 2, 1]),
    ("ifIndex", &[1, 3, 6, 1, 2, 1, 2, 2, 1, 1]),
    ("ifDescr", &[1, 3, 6, 1, 2, 1, 2, 2, 1, 2]),
    ("ifType", &[1, 3, 6, 1, 2, 1, 2, 2, 1, 3]),
    ("ifOperStatus", &[1, 3, 6, 1, 2, 1, 2, 2, 1, 8]),
    ("ifInOctets", &[1, 3, 6, 1, 2, 1, 2, 2, 1, 10]),
    ("ip", &[1, 3, 6, 1, 2, 1, 4]),
    ("tcp", &[1, 3, 6, 1, 2, 1, 6]),
    ("udp", &[1, 3, 6, 1, 2, 1, 7]),
    ("snmp", &[1, 3, 6, 1, 2, 1, 11]),
    ("host", &[1, 3, 6, 1, 2, 1, 25]),
    ("hrStorageTable", &[1, 3, 6, 1, 2, 1, 25, 2, 3]),
    ("hrSWRunTable", &[1, 3, 6, 1, 2, 1, 25, 4, 2]),
    ("hrSWInstalledTable", &[1, 3, 6, 1, 2, 1, 25, 6, 3]),
    ("ifXTable", &[1, 3, 6, 1, 2, 1, 31, 1, 1]),
    ("ifName", &[1, 3, 6, 1, 2, 1, 31, 1, 1, 1, 1]),
    ("ifHCInOctets", &[1, 3, 6, 1, 2, 1, 31, 1, 1, 1, 6]),
    ("enterprises", &[1, 3, 6, 1, 4, 1]),
    ("snmpV2", &[1, 3, 6, 1, 6]),
    ("snmpEngine", &[1, 3, 6, 1, 6, 3, 10, 2, 1]),
    ("snmpTrapOID", &[1, 3, 6, 1, 6, 3, 1, 1, 4, 1]),
    ("coldStart", &[1, 3, 6, 1, 6, 3, 1, 1, 5, 1]),
    ("warmStart", &[1, 3, 6, 1, 6, 3, 1, 1, 5, 2]),
    ("linkDown", &[1, 3, 6, 1, 6, 3, 1, 1, 5, 3]),
    ("linkUp", &[1, 3, 6, 1, 6, 3, 1, 1, 5, 4]),
    ("authenticationFailure", &[1, 3, 6, 1, 6, 3, 1, 1, 5, 5]),
    ("usmStats", &[1, 3, 6, 1, 6, 3, 15, 1, 1]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_print() {
        assert_eq!(Oid::parse(".1.3.6.1").unwrap().to_string(), "1.3.6.1");
        assert_eq!(
            Oid::parse("sysDescr.0").unwrap().to_string(),
            "1.3.6.1.2.1.1.1.0"
        );
        assert_eq!(Oid::parse("IFTABLE").unwrap().arcs()[7], 2);
        assert!(Oid::parse("1").is_err());
        assert!(Oid::parse("1.45").is_err());
        assert!(Oid::parse("nothing.1").is_err());
        assert!(Oid::parse("1.3.x").is_err());
    }

    #[test]
    fn order_is_lexicographic() {
        let a = Oid::parse("1.3.6.1.2").unwrap();
        let b = Oid::parse("1.3.6.1.2.0").unwrap();
        let c = Oid::parse("1.3.6.1.10").unwrap();
        assert!(a < b && b < c);
    }
}
