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
        if let Some(obj) = t.object(&vb.oid) {
            assert!(obj.readable(), "{} ({}) is not readable", vb.oid, obj.name);
            assert!(
                obj.syntax.matches(&vb.value),
                "{} ({}) is {:?}, not {:?}",
                vb.oid,
                obj.name,
                vb.value,
                obj.syntax
            );
        } else {
            assert!(
                t.remote_roots().any(|r| vb.oid.starts_with(r)),
                "{} has no object",
                vb.oid
            );
        }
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
    assert!(all.len() > 600);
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

/// A subagent's tree behind the agent's, as `QSNMPSA` and `QTMSNMP`.
struct Sub(Arc<Tree>);

impl snmp::mib::Remote for Sub {
    fn get(&self, oid: &Oid) -> Result<Value, snmp::mib::RemoteError> {
        self.0.get(oid)
    }

    fn next(&self, oid: &Oid) -> Result<Option<snmp::value::VarBind>, snmp::mib::RemoteError> {
        let vb = self.0.next(oid)?;
        Ok((vb.value != Value::EndOfMibView).then_some(vb))
    }
}

// Each remote answers only below its root.
struct Under(Sub, Oid);
impl snmp::mib::Remote for Under {
    fn get(&self, oid: &Oid) -> Result<Value, snmp::mib::RemoteError> {
        self.0.get(oid)
    }
    fn next(&self, oid: &Oid) -> Result<Option<snmp::value::VarBind>, snmp::mib::RemoteError> {
        let from = if *oid < self.1 {
            self.1.clone()
        } else {
            oid.clone()
        };
        Ok(self.0.next(&from)?.filter(|vb| vb.oid.starts_with(&self.1)))
    }
}

#[test]
fn the_split_trees_answer_as_one() {
    let sub = Arc::new(tree_of(modules::subagent()));
    for m in modules::subagent() {
        for o in m.objects() {
            let oid = o.oid();
            assert!(
                modules::SUBAGENT_ROOTS
                    .iter()
                    .any(|r| oid.starts_with(&Oid::from_slice(r))),
                "{} is under no subagent root",
                o.name
            );
        }
    }
    let mut agent = Tree::new();
    for m in modules::agent(&stats(), modules::capabilities()) {
        agent.add(m).unwrap();
    }
    for r in modules::SUBAGENT_ROOTS {
        // One remote per subtree, each over the one subagent tree.
        let sub = Sub(Arc::clone(&sub));
        let root = Oid::from_slice(r);
        agent
            .add_remote(root.clone(), Box::new(Under(sub, root)))
            .unwrap();
    }
    agent.refresh(&MemHost::sample());
    let joined = walk(&agent);
    let whole = walk(&tree_of(every_module()));
    assert_eq!(joined, whole);
    let hr: Oid = "1.3.6.1.2.1.25.1.1.0".parse().unwrap();
    assert_eq!(agent.get(&hr).unwrap(), Value::TimeTicks(8_640_000));
}

struct Keep(Vec<(String, Value)>);

impl snmp::mib::SetSink for Keep {
    fn commit(&mut self, changes: &[snmp::mib::Change<'_>]) -> Result<(), snmp::mib::SetError> {
        self.0.extend(
            changes
                .iter()
                .map(|c| (c.name.to_string(), c.value.clone())),
        );
        Ok(())
    }
}

#[test]
fn sys_contact_and_location_are_settable() {
    use snmp::mib::ErrorStatus;
    use snmp::value::VarBind;
    let mut t = tree_of(every_module());
    let o = |s: &str| -> Oid { s.parse().unwrap() };
    let mut keep = Keep(Vec::new());
    let set = [
        VarBind::new(o("1.3.6.1.2.1.1.4.0"), Value::text("Night shift")),
        VarBind::new(o("1.3.6.1.2.1.1.6.0"), Value::text("Rack 9")),
        VarBind::new(o("1.3.6.1.6.3.1.1.6.1.0"), Value::Integer(0)),
    ];
    t.set(&set, &mut keep).unwrap();
    assert_eq!(keep.0.len(), 3);
    assert_eq!(keep.0[2].0, "snmpSetSerialNo");
    assert_eq!(
        t.get(&o("1.3.6.1.2.1.1.6.0")).unwrap(),
        Value::text("Rack 9")
    );
    let deny = |s: &str, v: Value| t.set_check(&[VarBind::new(o(s), v)]).unwrap_err().status;
    assert_eq!(
        deny("1.3.6.1.2.1.1.5.0", Value::text("x")),
        ErrorStatus::NotWritable
    );
    assert_eq!(
        deny("1.3.6.1.2.1.1.1.0", Value::text("x")),
        ErrorStatus::NotWritable
    );
    assert_eq!(
        deny("1.3.6.1.2.1.2.2.1.7.2", Value::Integer(2)),
        ErrorStatus::NotWritable
    );
    assert_eq!(
        deny("1.3.6.1.2.1.1.4.0", Value::text(&"x".repeat(256))),
        ErrorStatus::WrongLength
    );
}
