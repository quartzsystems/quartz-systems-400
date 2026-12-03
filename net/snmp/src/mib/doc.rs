// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! docs/SNMP.md §10's object tables, made from the modules
//! (`tests/mib_doc.rs` fails when the doc is stale).

use std::fmt::Write as _;
use std::sync::Arc;

use super::modules::{self, snmp::AgentStats};
use super::{Access, Module, Obj, State, Write};
use crate::oid::Oid;

/// IBM's MIB modules in `QSYS/QANMMIB` that QS/400 does not serve at
/// all: every object answers `noSuchObject`.
pub const NOT_SERVED: &[(&str, &str, &str)] = &[
    (
        "SUBAGENT-MIB",
        "1.3.6.1.4.1.2.2.12",
        "DPI subagents: QS/400 has none (QTOSSAPI is refused)",
    ),
    ("NV6000-MIB", "1.3.6.1.4.1.2.6.4", "NetView/6000's subagent"),
    (
        "IBM-6611-APPN-MIB",
        "1.3.6.1.4.1.2.6.2.13",
        "APPN: QS/400 has none",
    ),
];

fn state(o: &Obj) -> &'static str {
    match (o.state, o.access) {
        (State::Absent, _) => "noSuchObject",
        (_, Access::NotAccessible) => "index",
        (_, Access::ForNotify) => "notifications only",
        (_, Access::ReadOnly) => "served",
        (_, Access::ReadWrite(Write::Text(_))) => "settable (text)",
        (_, Access::ReadWrite(Write::TestAndIncr)) => "settable (TestAndIncr)",
    }
}

/// The tables, one a MIB, in the order the modules are listed.
#[must_use]
pub fn tables() -> String {
    let stats = Arc::new(AgentStats::stopped(0));
    let agent = modules::agent(&stats, Vec::new());
    let sub = modules::subagent();
    let mut order: Vec<(&'static str, &'static str, Vec<&dyn Module>)> = Vec::new();
    for (job, set) in [("`QTMSNMP`", &agent), ("`QSNMPSA`", &sub)] {
        for m in set {
            match order.iter_mut().find(|(n, _, _)| *n == m.name()) {
                Some(e) => e.2.push(m.as_ref()),
                None => order.push((m.name(), job, vec![m.as_ref()])),
            }
        }
    }
    let mut s = String::new();
    for (name, job, mods) in order {
        let _ = writeln!(s, "#### {name} (served by {job})\n");
        s.push_str("| Object | OID | Syntax | State |\n|---|---|---|---|\n");
        let mut absent = Vec::new();
        for m in mods {
            for o in m.objects() {
                let _ = writeln!(
                    s,
                    "| `{}` | {} | {} | {} |",
                    o.name,
                    o.oid(),
                    o.syntax.name(),
                    state(o)
                );
            }
            absent.extend(m.absent_subtrees());
        }
        if !absent.is_empty() {
            s.push_str("\nNot served, `noSuchObject`: ");
            let list: Vec<String> = absent
                .iter()
                .map(|(n, a)| format!("`{n}` ({})", Oid::from_slice(a)))
                .collect();
            s.push_str(&list.join(", "));
            s.push_str(".\n");
        }
        s.push('\n');
    }
    s.push_str("#### Not served\n\n| MIB | Root | Why |\n|---|---|---|\n");
    for (n, root, why) in NOT_SERVED {
        let _ = writeln!(s, "| {n} | {root} | {why} |");
    }
    s
}
