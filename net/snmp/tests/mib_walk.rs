// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Whole-tree walks over `MemHost::sample()`: strict order, no
//! duplicates, every value of its object's syntax; one golden walk a
//! module under `tests/golden/mib/` (`QS400_UPDATE_GOLDEN=1` rewrites
//! them).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use snmp::mib::host::MemHost;
use snmp::mib::modules::{self, snmp::AgentStats};
use snmp::mib::{Module, Tree};
use snmp::{Oid, Value};

fn stats() -> Arc<AgentStats> {
    Arc::new(AgentStats::stopped(4242))
}

fn every_module() -> Vec<Box<dyn Module>> {
    let mut v = modules::agent(&stats(), modules::capabilities());
    v.extend(modules::subagent());
    v
}

fn tree_of(mods: Vec<Box<dyn Module>>) -> Tree {
    let mut t = Tree::new();
    for m in mods {
        t.add(m).unwrap();
    }
    t.refresh(&MemHost::sample());
    t
}

fn show(v: &Value) -> String {
    match v {
        Value::Integer(i) => format!("INTEGER: {i}"),
        Value::OctetString(b) => {
            if b.iter().all(|c| (0x20..0x7f).contains(c)) {
                format!("STRING: \"{}\"", String::from_utf8_lossy(b))
            } else {
                let hex: Vec<String> = b.iter().map(|c| format!("{c:02X}")).collect();
                format!("Hex-STRING: {}", hex.join(" "))
            }
        }
        Value::ObjectId(o) => format!("OID: {o}"),
        Value::IpAddress(a) => format!("IpAddress: {}.{}.{}.{}", a[0], a[1], a[2], a[3]),
        Value::Counter32(c) => format!("Counter32: {c}"),
        Value::Gauge32(g) => format!("Gauge32: {g}"),
        Value::TimeTicks(t) => format!("Timeticks: {t}"),
        Value::Counter64(c) => format!("Counter64: {c}"),
        other => format!("{other:?}"),
    }
}

/// Walk with `next` from `1.3`, checking order and syntax.
fn walk(t: &Tree) -> Vec<(Oid, Value)> {
    let mut at: Oid = "1.3".parse().unwrap();
    let mut out = Vec::new();
    loop {
        let vb = t.next(&at).unwrap();
        if vb.value == Value::EndOfMibView {
            assert_eq!(vb.oid, at);
            return out;
        }
        assert!(vb.oid > at, "{} after {at}", vb.oid);
        let obj = t
            .object(&vb.oid)
            .unwrap_or_else(|| panic!("{} has no object", vb.oid));
        assert!(obj.readable(), "{} ({}) is not readable", vb.oid, obj.name);
        assert!(
            obj.syntax.matches(&vb.value),
            "{} ({}) is {:?}, not {:?}",
            vb.oid,
            obj.name,
            vb.value,
            obj.syntax
        );
        assert_eq!(t.get(&vb.oid).unwrap(), vb.value, "get {}", vb.oid);
        at = vb.oid.clone();
        out.push((vb.oid, vb.value));
    }
}

#[test]
fn the_whole_tree_walks_in_order() {
    let t = tree_of(every_module());
    let all = walk(&t);
    assert_eq!(all.len(), t.len(), "a walk sees every instance once");
    assert!(all.len() > 400);
}

#[test]
fn goldens_per_module() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/mib");
    let update = std::env::var_os("QS400_UPDATE_GOLDEN").is_some();
    let mut by_mib: BTreeMap<&str, String> = BTreeMap::new();
    for m in every_module() {
        let name = m.name();
        let t = tree_of(vec![m]);
        let text = by_mib.entry(name).or_default();
        for (oid, v) in walk(&t) {
            let obj = t.object(&oid).unwrap();
            let _ = writeln!(text, "{oid} {} = {}", obj.name, show(&v));
        }
    }
    let mut stale = Vec::new();
    for (mib, text) in &by_mib {
        let path = dir.join(format!("{mib}.txt"));
        if update {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&path, text).unwrap();
            continue;
        }
        let want = std::fs::read_to_string(&path)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        if &want != text {
            stale.push(mib.to_string());
        }
    }
    assert!(
        stale.is_empty(),
        "goldens differ: {stale:?} (QS400_UPDATE_GOLDEN=1 rewrites them)"
    );
}
