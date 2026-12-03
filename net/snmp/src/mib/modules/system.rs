// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SNMPv2-MIB's `system` group and `sysORTable` (RFC 3418).

use std::sync::Arc;

use super::snmp::AgentStats;
use crate::mib::host::Snapshot;
use crate::mib::index::Index;
use crate::mib::{Capability, Instances, Module, Obj, Syntax, Write};
use crate::oid::Oid;
use crate::value::Value;

const SYSTEM: &[u32] = &[1, 3, 6, 1, 2, 1, 1];
const OR_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 1, 9, 1];

/// `snmpMIB` (RFC 3418).
pub const SNMP_MIB: &[u32] = &[1, 3, 6, 1, 6, 3, 1];

/// The longest `sysContact` and `sysLocation`: `CHGSNMPA`'s 255.
pub const TEXT_MAX: usize = 255;

static OBJS: &[Obj] = &[
    Obj::ro("sysDescr", SYSTEM, 1, Syntax::OctetString),
    Obj::ro("sysObjectID", SYSTEM, 2, Syntax::ObjectId),
    Obj::ro("sysUpTime", SYSTEM, 3, Syntax::TimeTicks),
    Obj::rw(
        "sysContact",
        SYSTEM,
        4,
        Syntax::OctetString,
        Write::Text(TEXT_MAX),
    ),
    // read-write in RFC 3418: the TCP/IP host name is CHGTCPDMN's.
    Obj::ro("sysName", SYSTEM, 5, Syntax::OctetString),
    Obj::rw(
        "sysLocation",
        SYSTEM,
        6,
        Syntax::OctetString,
        Write::Text(TEXT_MAX),
    ),
    Obj::ro("sysServices", SYSTEM, 7, Syntax::Integer),
    Obj::ro("sysORLastChange", SYSTEM, 8, Syntax::TimeTicks),
    Obj::index("sysORIndex", OR_ENTRY, 1, Syntax::Integer),
    Obj::ro("sysORID", OR_ENTRY, 2, Syntax::ObjectId),
    Obj::ro("sysORDescr", OR_ENTRY, 3, Syntax::OctetString),
    Obj::ro("sysORUpTime", OR_ENTRY, 4, Syntax::TimeTicks),
];

const UPTIME: u32 = 1;

/// The system group. `sysORTable` lists the capabilities given at
/// construction, all present since the agent started
/// (`sysORLastChange` and every `sysORUpTime` 0).
pub struct SystemGroup {
    stats: Arc<AgentStats>,
    or: Vec<Capability>,
}

impl SystemGroup {
    /// The group over the agent's clock, listing `or`.
    #[must_use]
    pub fn new(stats: Arc<AgentStats>, or: Vec<Capability>) -> Self {
        Self { stats, or }
    }
}

impl Module for SystemGroup {
    fn name(&self) -> &'static str {
        "SNMPv2-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn capability(&self) -> Option<Capability> {
        Some(Capability {
            id: SNMP_MIB,
            descr: "The SNMPv2 entities' MIB (RFC 3418)",
        })
    }

    fn fill(&self, snap: &Snapshot, out: &mut Instances) {
        out.live(SYSTEM, 3, UPTIME);
        out.scalar(SYSTEM, 8, Value::TimeTicks(0));
        for (i, c) in (1u32..).zip(&self.or) {
            let idx = Index::new().int(i);
            out.row(OR_ENTRY, idx.arcs())
                .col(2, Value::ObjectId(Oid::from_slice(c.id)))
                .col(3, Value::text(c.descr))
                .col(4, Value::TimeTicks(0));
        }
        let Some(s) = &snap.system else { return };
        out.scalar(SYSTEM, 1, Value::text(&s.descr));
        out.scalar(SYSTEM, 2, Value::ObjectId(s.object_id.clone()));
        out.scalar(SYSTEM, 4, Value::text(&s.contact));
        out.scalar(SYSTEM, 5, Value::text(&s.name));
        out.scalar(SYSTEM, 6, Value::text(&s.location));
        out.scalar(SYSTEM, 7, Value::Integer(s.services));
    }

    fn live(&self, key: u32) -> Value {
        match key {
            UPTIME => Value::TimeTicks(self.stats.uptime()),
            _ => Value::NoSuchInstance,
        }
    }
}
