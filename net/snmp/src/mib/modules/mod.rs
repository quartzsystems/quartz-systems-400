// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The MIB modules (docs/SNMP.md §5), one file each, and the two sets
//! QS/400's jobs build their trees from.

pub mod client;
pub mod entity;
pub mod forward;
pub mod hr;
pub mod ifmib;
pub mod ip;
pub mod qs400;
pub mod rws;
pub mod snmp;
pub mod system;
pub mod tcp;
pub mod udp;

use std::sync::Arc;

use snmp::AgentStats;

use crate::mib::host::Network;
use crate::mib::{Capability, Instances, Module, Obj, Syntax};
use crate::value::Value;

/// The modules the agent `QTMSNMP` serves itself, over its
/// [`AgentStats`]. `or` is the `sysORTable` it advertises (see
/// [`capabilities`]).
#[must_use]
pub fn agent(stats: &Arc<AgentStats>, or: Vec<Capability>) -> Vec<Box<dyn Module>> {
    vec![
        Box::new(system::SystemGroup::new(Arc::clone(stats), or)),
        Box::new(snmp::SnmpGroup::new(Arc::clone(stats))),
        Box::new(ifmib::IfMib),
        Box::new(ip::IpScalars),
        Box::new(ip::addr::IpAddresses),
        Box::new(ip::neigh::IpNeighbors),
        Box::new(ip::stats::IpStats),
        Box::new(forward::Routes),
        Box::new(tcp::TcpMib),
        Box::new(udp::UdpMib),
    ]
}

/// The modules the subagent `QSNMPSA` serves.
#[must_use]
pub fn subagent() -> Vec<Box<dyn Module>> {
    vec![
        Box::new(hr::HrSystem),
        Box::new(hr::device::HrDevices),
        Box::new(hr::software::HrSoftware),
        Box::new(entity::EntityMib),
        Box::new(rws::RwsMib),
        Box::new(client::ClientMib),
        Box::new(qs400::Qs400Mib),
    ]
}

/// The subtrees the agent forwards to the subagent (each a
/// [`crate::mib::Remote`] in the agent's tree): every object of
/// [`subagent`]'s modules is under one.
pub const SUBAGENT_ROOTS: &[&[u32]] = &[
    hr::HOST,
    entity::ENTITY_MIB,
    &[1, 3, 6, 1, 4, 1, 2, 6, 11, 1],
    &[1, 3, 6, 1, 4, 1, 2, 6, 50],
    crate::oid::arcs::QS400,
];

/// The `sysORTable` rows of every module of both sets.
#[must_use]
pub fn capabilities() -> Vec<Capability> {
    let stats = Arc::new(AgentStats::stopped(0));
    agent(&stats, Vec::new())
        .iter()
        .chain(subagent().iter())
        .filter_map(|m| m.capability())
        .collect()
}

/// A 64-bit count as a `Counter32` (its low 32 bits: it wraps).
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn c32(v: u64) -> Value {
    Value::Counter32(v as u32)
}

/// A count the kernel keeps as a signed number, as a `Counter32`.
#[allow(clippy::cast_sign_loss)]
pub(crate) fn c32i(v: i64) -> Value {
    c32(v as u64)
}

/// A count as a `Counter64`.
#[allow(clippy::cast_sign_loss)]
pub(crate) fn c64i(v: i64) -> Value {
    Value::Counter64(v as u64)
}

/// A `Gauge32`, held at its top.
pub(crate) fn g32(v: u64) -> Value {
    Value::Gauge32(u32::try_from(v).unwrap_or(u32::MAX))
}

/// An `Integer32`, held at its top.
pub(crate) fn i32v(v: u64) -> Value {
    Value::Integer(i32::try_from(v).unwrap_or(i32::MAX))
}

/// An `Integer32` from a `u32`, held at its top.
pub(crate) fn i32v_u32(v: u32) -> Value {
    i32v(u64::from(v))
}

/// The scalars of `objs` under `base` whose names are the kernel's
/// counters: `ipInReceives` is `Ip.InReceives` (`mib` `ip`, `kernel`
/// `Ip`). A counter the kernel does not have makes no instance.
pub(crate) fn kernel_scalars(
    out: &mut Instances,
    net: &Network,
    objs: &[Obj],
    base: &[u32],
    mib: &str,
    kernel: &str,
) {
    for o in objs.iter().filter(|o| o.base == base && o.readable()) {
        let Some(rest) = o.name.strip_prefix(mib) else {
            continue;
        };
        let Some(v) = net.stat(&format!("{kernel}.{rest}")) else {
            continue;
        };
        let v = match o.syntax {
            Syntax::Counter32 => c32i(v),
            Syntax::Counter64 => c64i(v),
            Syntax::Gauge32 => g32(u64::try_from(v).unwrap_or(0)),
            Syntax::Integer => Value::Integer(i32::try_from(v).unwrap_or(i32::MAX)),
            _ => continue,
        };
        out.scalar(base, o.arc, v);
    }
}

/// `TruthValue` (RFC 2579): `true(1)`, `false(2)`.
pub(crate) fn truth(b: bool) -> Value {
    Value::Integer(if b { 1 } else { 2 })
}
