// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! QS/400's own include members for the two service programs,
//! `QSYSINC/H(QTOMEAPI)` and `QSYSINC/H(QTOSSAPI)`, as shipped in
//! `lic/osobjects/shipped/qsysinc/H/`, and their prototypes read back
//! so the tests can hold every entry to them. IBM ships no RPG copy
//! member for either.

/// `QSYSINC/H(QTOMEAPI)`.
pub const QTOMEAPI_H: &str = include_str!("../../../lic/osobjects/shipped/qsysinc/H/QTOMEAPI.h");
/// `QSYSINC/H(QTOSSAPI)`.
pub const QTOSSAPI_H: &str = include_str!("../../../lic/osobjects/shipped/qsysinc/H/QTOSSAPI.h");

/// One prototype.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proto {
    /// The return type.
    pub ret: String,
    /// The name.
    pub name: String,
    /// Each parameter's type.
    pub params: Vec<String>,
}

/// The header's text without comments and preprocessor lines.
fn code(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        rest = rest[i..].find("*/").map_or("", |e| &rest[i + e + 2..]);
    }
    out.push_str(rest);
    let mut kept = String::new();
    let mut directive = false;
    for l in out.lines() {
        let t = l.trim();
        if directive || t.starts_with('#') {
            directive = t.ends_with('\\');
            continue;
        }
        kept.push_str(t);
        kept.push(' ');
    }
    kept
}

fn split_name(s: &str) -> (String, String) {
    let s = s.trim();
    let at = s
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map_or(0, |i| i + 1);
    (s[..at].trim().to_string(), s[at..].to_string())
}

/// A header's function prototypes, in order.
#[must_use]
pub fn protos(text: &str) -> Vec<Proto> {
    let mut out = Vec::new();
    for piece in code(text).split(';') {
        let p = piece
            .rfind(['{', '}'])
            .map_or(piece, |i| &piece[i + 1..])
            .trim();
        let (Some(open), Some(close)) = (p.find('('), p.rfind(')')) else {
            continue;
        };
        if p.starts_with("typedef") {
            continue;
        }
        let (ret, name) = split_name(&p[..open]);
        let params = p[open + 1..close]
            .split(',')
            .map(str::trim)
            .filter(|a| !a.is_empty() && *a != "void")
            .map(|a| split_name(a).0)
            .collect();
        out.push(Proto { ret, name, params });
    }
    out
}

/// The entry's argument types a prototype gives (after the three
/// words every procedure takes): `i64` for an integer, `u128` for a
/// pointer, and an `i64` pad where a pointer would start in the last
/// argument register.
#[must_use]
pub fn abi_types(p: &Proto) -> Vec<&'static str> {
    let mut used = 0;
    let mut out = Vec::new();
    for ty in &p.params {
        if ty.contains('*') {
            if used == 2 {
                out.push("i64");
                used = 3;
            }
            out.push("u128");
            used += 2;
        } else {
            out.push("i64");
            used += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_headers_parse() {
        let p = protos(QTOMEAPI_H);
        let get = p.iter().find(|p| p.name == "snmpGet").unwrap();
        assert_eq!(get.ret, "int");
        assert_eq!(
            get.params,
            [
                "snmppdu *",
                "char *",
                "unsigned long",
                "char *",
                "unsigned long"
            ]
        );
        assert_eq!(
            abi_types(get),
            ["u128", "i64", "u128", "i64", "u128", "i64"]
        );
        let d = protos(QTOSSAPI_H);
        assert_eq!(d.len(), 17);
        let ayt = d.iter().find(|p| p.name == "mkDPIayt").unwrap();
        assert!(ayt.params.is_empty());
        assert_eq!(ayt.ret, "unsigned char *");
    }

    /// Every function of IBM's headers is declared, and nothing else;
    /// the exports QS/400 leaves out are IBM's internal C++ ones, which
    /// no header declares.
    #[test]
    fn the_oracle_names() {
        let text = include_str!("../../../tools/conformance/oracle/snmp/api-names.txt");
        let mut exports: HashSet<(String, String)> = HashSet::new();
        for l in text.lines() {
            let c: Vec<&str> = l.split('|').collect();
            if c.len() > 4 && c[1] == "QSYS" && c[4] == "*PROCEXP" {
                exports.insert((c[2].to_string(), c[3].to_string()));
            }
        }
        for (srvpgm, hdr) in [("QTOMEAPI", QTOMEAPI_H), ("QTOSSAPI", QTOSSAPI_H)] {
            let ours: HashSet<String> = protos(hdr).into_iter().map(|p| p.name).collect();
            for (s, n) in &exports {
                if s != srvpgm {
                    continue;
                }
                let internal = n.contains("__");
                assert_eq!(ours.contains(n), !internal, "{s} {n}");
            }
            for n in &ours {
                assert!(
                    exports.contains(&(srvpgm.to_string(), n.clone())),
                    "{n} is not {srvpgm}'s"
                );
            }
        }
    }

    #[test]
    fn members_fit_and_are_quartz_written() {
        for h in [QTOMEAPI_H, QTOSSAPI_H] {
            assert!(h.starts_with("/* Copyright (C), 2026 Quartz Systems."));
            for (n, l) in h.lines().enumerate() {
                assert!(l.len() <= 80, "line {}: {} chars", n + 1, l.len());
                assert!(!l.contains("IBM Corp"), "line {}", n + 1);
            }
        }
    }
}
