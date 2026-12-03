// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SNMPv2-MIB's `snmp` group and `snmpSetSerialNo` (RFC 3418, RFC 1213
//! for the counters RFC 3418 made obsolete): counters the agent moves,
//! read live, and the agent's clock behind `sysUpTime`.

use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::time::Instant;

use crate::mib::host::Snapshot;
use crate::mib::{Instances, Module, Obj, Syntax, Write};
use crate::value::Value;

/// `mib-2.11`.
const SNMP: &[u32] = &[1, 3, 6, 1, 2, 1, 11];
/// `snmpSet` (`snmpMIBObjects.6`).
const SET: &[u32] = &[1, 3, 6, 1, 6, 3, 1, 1, 6];

/// The `snmp` group's counters, by arc.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)] // each is its MIB object without the `snmp` prefix
pub enum Counter {
    InPkts = 1,
    OutPkts = 2,
    InBadVersions = 3,
    InBadCommunityNames = 4,
    InBadCommunityUses = 5,
    InAsnParseErrs = 6,
    InTooBigs = 8,
    InNoSuchNames = 9,
    InBadValues = 10,
    InReadOnlys = 11,
    InGenErrs = 12,
    InTotalReqVars = 13,
    InTotalSetVars = 14,
    InGetRequests = 15,
    InGetNexts = 16,
    InSetRequests = 17,
    InGetResponses = 18,
    InTraps = 19,
    OutTooBigs = 20,
    OutNoSuchNames = 21,
    OutBadValues = 22,
    OutGenErrs = 24,
    OutGetRequests = 25,
    OutGetNexts = 26,
    OutSetRequests = 27,
    OutGetResponses = 28,
    OutTraps = 29,
    SilentDrops = 31,
    ProxyDrops = 32,
}

const COUNTERS: [Counter; 29] = [
    Counter::InPkts,
    Counter::OutPkts,
    Counter::InBadVersions,
    Counter::InBadCommunityNames,
    Counter::InBadCommunityUses,
    Counter::InAsnParseErrs,
    Counter::InTooBigs,
    Counter::InNoSuchNames,
    Counter::InBadValues,
    Counter::InReadOnlys,
    Counter::InGenErrs,
    Counter::InTotalReqVars,
    Counter::InTotalSetVars,
    Counter::InGetRequests,
    Counter::InGetNexts,
    Counter::InSetRequests,
    Counter::InGetResponses,
    Counter::InTraps,
    Counter::OutTooBigs,
    Counter::OutNoSuchNames,
    Counter::OutBadValues,
    Counter::OutGenErrs,
    Counter::OutGetRequests,
    Counter::OutGetNexts,
    Counter::OutSetRequests,
    Counter::OutGetResponses,
    Counter::OutTraps,
    Counter::SilentDrops,
    Counter::ProxyDrops,
];

/// The agent's counters and clock, shared between the agent (which
/// moves them) and the tree (which reads them).
#[derive(Debug)]
pub struct AgentStats {
    start: Option<Instant>,
    fixed_ticks: u32,
    counts: [AtomicU32; 33],
    serial: AtomicI32,
}

impl Default for AgentStats {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentStats {
    /// Counters at 0 and a clock from now.
    #[must_use]
    pub fn new() -> Self {
        Self {
            start: Some(Instant::now()),
            fixed_ticks: 0,
            counts: std::array::from_fn(|_| AtomicU32::new(0)),
            serial: AtomicI32::new(0),
        }
    }

    /// A clock stopped at `ticks` (tests).
    #[must_use]
    pub fn stopped(ticks: u32) -> Self {
        Self {
            start: None,
            fixed_ticks: ticks,
            ..Self::new()
        }
    }

    /// `sysUpTime`: hundredths of a second since the agent started,
    /// wrapping as `TimeTicks` does.
    #[must_use]
    pub fn uptime(&self) -> u32 {
        match self.start {
            #[allow(clippy::cast_possible_truncation)] // TimeTicks wrap
            Some(s) => (s.elapsed().as_millis() / 10) as u32,
            None => self.fixed_ticks,
        }
    }

    /// Count one.
    pub fn bump(&self, c: Counter) {
        self.add(c, 1);
    }

    /// Count `n`.
    pub fn add(&self, c: Counter, n: u32) {
        self.counts[c as usize].fetch_add(n, Ordering::Relaxed);
    }

    /// A counter's value.
    #[must_use]
    pub fn get(&self, c: Counter) -> u32 {
        self.counts[c as usize].load(Ordering::Relaxed)
    }

    /// `snmpSetSerialNo`.
    #[must_use]
    pub fn serial(&self) -> i32 {
        self.serial.load(Ordering::Relaxed)
    }

    /// Move `snmpSetSerialNo` on after a set of it (`TestAndIncr`: it
    /// wraps from 2147483647 to 0).
    pub fn next_serial(&self) {
        let _ = self
            .serial
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
                Some(if v == i32::MAX { 0 } else { v + 1 })
            });
    }
}

static OBJS: &[Obj] = &[
    Obj::ro("snmpInPkts", SNMP, 1, Syntax::Counter32),
    Obj::ro("snmpOutPkts", SNMP, 2, Syntax::Counter32),
    Obj::ro("snmpInBadVersions", SNMP, 3, Syntax::Counter32),
    Obj::ro("snmpInBadCommunityNames", SNMP, 4, Syntax::Counter32),
    Obj::ro("snmpInBadCommunityUses", SNMP, 5, Syntax::Counter32),
    Obj::ro("snmpInASNParseErrs", SNMP, 6, Syntax::Counter32),
    Obj::ro("snmpInTooBigs", SNMP, 8, Syntax::Counter32),
    Obj::ro("snmpInNoSuchNames", SNMP, 9, Syntax::Counter32),
    Obj::ro("snmpInBadValues", SNMP, 10, Syntax::Counter32),
    Obj::ro("snmpInReadOnlys", SNMP, 11, Syntax::Counter32),
    Obj::ro("snmpInGenErrs", SNMP, 12, Syntax::Counter32),
    Obj::ro("snmpInTotalReqVars", SNMP, 13, Syntax::Counter32),
    Obj::ro("snmpInTotalSetVars", SNMP, 14, Syntax::Counter32),
    Obj::ro("snmpInGetRequests", SNMP, 15, Syntax::Counter32),
    Obj::ro("snmpInGetNexts", SNMP, 16, Syntax::Counter32),
    Obj::ro("snmpInSetRequests", SNMP, 17, Syntax::Counter32),
    Obj::ro("snmpInGetResponses", SNMP, 18, Syntax::Counter32),
    Obj::ro("snmpInTraps", SNMP, 19, Syntax::Counter32),
    Obj::ro("snmpOutTooBigs", SNMP, 20, Syntax::Counter32),
    Obj::ro("snmpOutNoSuchNames", SNMP, 21, Syntax::Counter32),
    Obj::ro("snmpOutBadValues", SNMP, 22, Syntax::Counter32),
    Obj::ro("snmpOutGenErrs", SNMP, 24, Syntax::Counter32),
    Obj::ro("snmpOutGetRequests", SNMP, 25, Syntax::Counter32),
    Obj::ro("snmpOutGetNexts", SNMP, 26, Syntax::Counter32),
    Obj::ro("snmpOutSetRequests", SNMP, 27, Syntax::Counter32),
    Obj::ro("snmpOutGetResponses", SNMP, 28, Syntax::Counter32),
    Obj::ro("snmpOutTraps", SNMP, 29, Syntax::Counter32),
    // read-write in RFC 3418; CHGSNMPA SNDAUTTRP sets it.
    Obj::ro("snmpEnableAuthenTraps", SNMP, 30, Syntax::Integer),
    Obj::ro("snmpSilentDrops", SNMP, 31, Syntax::Counter32),
    Obj::ro("snmpProxyDrops", SNMP, 32, Syntax::Counter32),
    Obj::rw(
        "snmpSetSerialNo",
        SET,
        1,
        Syntax::Integer,
        Write::TestAndIncr,
    ),
];

/// The live key of `snmpSetSerialNo`.
const SERIAL: u32 = 100;

/// The `snmp` group over the agent's [`AgentStats`].
pub struct SnmpGroup {
    stats: std::sync::Arc<AgentStats>,
}

impl SnmpGroup {
    /// The group over `stats`.
    #[must_use]
    pub fn new(stats: std::sync::Arc<AgentStats>) -> Self {
        Self { stats }
    }
}

impl Module for SnmpGroup {
    fn name(&self) -> &'static str {
        "SNMPv2-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn fill(&self, snap: &Snapshot, out: &mut Instances) {
        for c in COUNTERS {
            out.live(SNMP, c as u32, c as u32);
        }
        if let Some(s) = &snap.system {
            out.scalar(SNMP, 30, Value::Integer(if s.auth_traps { 1 } else { 2 }));
        }
        out.live(SET, 1, SERIAL);
    }

    fn live(&self, key: u32) -> Value {
        if key == SERIAL {
            return Value::Integer(self.stats.serial());
        }
        COUNTERS
            .iter()
            .find(|c| **c as u32 == key)
            .map_or(Value::NoSuchInstance, |c| {
                Value::Counter32(self.stats.get(*c))
            })
    }
}
