// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `mibs/QS400-MIB.txt` against the QS400-MIB module: every
//! OBJECT-TYPE in the file is served with its OID, access and syntax,
//! and every object the module knows is in the file.

use std::collections::BTreeMap;

use snmp::Oid;
use snmp::mib::modules::qs400::{MESSAGE_TRAP, Qs400Mib};
use snmp::mib::{AGENT_OID, Access, Module, Syntax};

#[derive(Debug, Default, Clone)]
struct Def {
    macro_: String,
    parent: Vec<String>,
    syntax: String,
    access: String,
}

/// Every definition's macro, `::= { ... }` value, SYNTAX and MAX-ACCESS.
fn parse(text: &str) -> BTreeMap<String, Def> {
    const MACROS: &[&str] = &[
        "OBJECT-TYPE",
        "OBJECT IDENTIFIER",
        "MODULE-IDENTITY",
        "OBJECT-IDENTITY",
        "NOTIFICATION-TYPE",
        "OBJECT-GROUP",
        "NOTIFICATION-GROUP",
        "MODULE-COMPLIANCE",
    ];
    let mut defs = BTreeMap::new();
    let mut cur: Option<(String, Def)> = None;
    let mut value = String::new();
    for line in text.lines() {
        let line = line.split("--").next().unwrap_or("");
        let t = line.trim();
        if !line.starts_with(' ') {
            if let Some((name, rest)) = t.split_once(char::is_whitespace) {
                if let Some(m) = MACROS.iter().find(|m| rest.trim_start().starts_with(**m)) {
                    cur = Some((
                        name.to_string(),
                        Def {
                            macro_: (*m).to_string(),
                            ..Def::default()
                        },
                    ));
                }
            }
        }
        let Some((_, def)) = cur.as_mut() else {
            continue;
        };
        if let Some(s) = t.strip_prefix("SYNTAX") {
            def.syntax = s.trim().to_string();
        }
        if let Some(s) = t.strip_prefix("MAX-ACCESS") {
            def.access = s.trim().to_string();
        }
        if let Some(at) = line.find("::=") {
            value = line[at + 3..].to_string();
        } else if !value.is_empty() {
            value.push(' ');
            value.push_str(t);
        }
        if !value.is_empty() && value.contains('}') {
            let inner = value.trim().trim_start_matches('{').trim_end_matches('}');
            let (name, mut def) = cur.take().unwrap();
            def.parent = inner.split_whitespace().map(str::to_string).collect();
            defs.insert(name, def);
            value.clear();
        }
    }
    defs
}

fn resolve(defs: &BTreeMap<String, Def>, name: &str) -> Vec<u32> {
    if name == "enterprises" {
        return vec![1, 3, 6, 1, 4, 1];
    }
    let d = defs
        .get(name)
        .unwrap_or_else(|| panic!("{name} is not defined"));
    let mut v = resolve(defs, &d.parent[0]);
    v.extend(d.parent[1..].iter().map(|a| a.parse::<u32>().unwrap()));
    v
}

fn file() -> BTreeMap<String, Def> {
    let text = include_str!("../mibs/QS400-MIB.txt");
    parse(text)
}

#[test]
fn the_file_and_the_module_agree() {
    let defs = file();
    let mut in_file: BTreeMap<String, (Oid, &Def)> = BTreeMap::new();
    for (name, d) in &defs {
        let tabular = d.syntax.starts_with("SEQUENCE OF") || d.syntax.ends_with("Entry");
        if d.macro_ == "OBJECT-TYPE" && !tabular {
            in_file.insert(name.clone(), (Oid::from_slice(&resolve(&defs, name)), d));
        }
    }
    let objs = Qs400Mib.objects();
    assert_eq!(in_file.len(), objs.len(), "the same number of objects");
    for o in objs {
        let (oid, d) = in_file
            .get(o.name)
            .unwrap_or_else(|| panic!("{} is not in QS400-MIB.txt", o.name));
        assert_eq!(*oid, o.oid(), "{}'s OID", o.name);
        let access = match o.access {
            Access::NotAccessible => "not-accessible",
            Access::ForNotify => "accessible-for-notify",
            Access::ReadOnly => "read-only",
            Access::ReadWrite(_) => "read-write",
        };
        assert_eq!(d.access, access, "{}'s access", o.name);
        let syntax = d.syntax.split([' ', '(']).next().unwrap();
        let want = match syntax {
            "DisplayString" => Syntax::OctetString,
            "Gauge32" => Syntax::Gauge32,
            "Integer32" | "INTEGER" | "Qs400Protection" => Syntax::Integer,
            s => panic!("{}: syntax {s}", o.name),
        };
        assert_eq!(o.syntax, want, "{}'s syntax", o.name);
    }
}

#[test]
fn the_identities_the_code_uses() {
    let defs = file();
    assert_eq!(resolve(&defs, "qs400MIB"), snmp::oid::arcs::QS400);
    assert_eq!(resolve(&defs, "qs400Agent"), AGENT_OID);
    assert_eq!(resolve(&defs, "qs400MessageTrap"), MESSAGE_TRAP);
}
