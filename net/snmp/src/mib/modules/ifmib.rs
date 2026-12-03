// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! IF-MIB (RFC 2863): `interfaces` (`ifNumber`, `ifTable`), `ifXTable`
//! with the 64-bit counters, `ifStackTable` and the last-change scalars.

use super::{c32, truth};
use crate::mib::host::{Interface, Snapshot};
use crate::mib::index::Index;
use crate::mib::{Capability, Instances, Module, Obj, Syntax};
use crate::value::Value;

const IFACES: &[u32] = &[1, 3, 6, 1, 2, 1, 2];
const IF_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 2, 2, 1];
const IF_MIB_OBJECTS: &[u32] = &[1, 3, 6, 1, 2, 1, 31, 1];
const IFX_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 31, 1, 1, 1];
const STACK_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 31, 1, 2, 1];
const RCV_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 31, 1, 4, 1];

/// `ifMIB`.
pub const IF_MIB: &[u32] = &[1, 3, 6, 1, 2, 1, 31];

use Syntax::{
    Counter32 as C32, Counter64 as C64, Gauge32 as G32, Integer as Int, OctetString as Str,
};

static OBJS: &[Obj] = &[
    Obj::ro("ifNumber", IFACES, 1, Int),
    Obj::ro("ifIndex", IF_ENTRY, 1, Int),
    Obj::ro("ifDescr", IF_ENTRY, 2, Str),
    Obj::ro("ifType", IF_ENTRY, 3, Int),
    Obj::ro("ifMtu", IF_ENTRY, 4, Int),
    Obj::ro("ifSpeed", IF_ENTRY, 5, G32),
    Obj::ro("ifPhysAddress", IF_ENTRY, 6, Str),
    // read-write in RFC 2863: a line is varied with VRYCFG.
    Obj::ro("ifAdminStatus", IF_ENTRY, 7, Int),
    Obj::ro("ifOperStatus", IF_ENTRY, 8, Int),
    Obj::ro("ifLastChange", IF_ENTRY, 9, Syntax::TimeTicks),
    Obj::ro("ifInOctets", IF_ENTRY, 10, C32),
    Obj::ro("ifInUcastPkts", IF_ENTRY, 11, C32),
    // Deprecated; Linux does not count broadcasts apart.
    Obj::absent("ifInNUcastPkts", IF_ENTRY, 12, C32),
    Obj::ro("ifInDiscards", IF_ENTRY, 13, C32),
    Obj::ro("ifInErrors", IF_ENTRY, 14, C32),
    Obj::ro("ifInUnknownProtos", IF_ENTRY, 15, C32),
    Obj::ro("ifOutOctets", IF_ENTRY, 16, C32),
    Obj::ro("ifOutUcastPkts", IF_ENTRY, 17, C32),
    Obj::absent("ifOutNUcastPkts", IF_ENTRY, 18, C32),
    Obj::ro("ifOutDiscards", IF_ENTRY, 19, C32),
    Obj::ro("ifOutErrors", IF_ENTRY, 20, C32),
    Obj::absent("ifOutQLen", IF_ENTRY, 21, G32),
    Obj::absent("ifSpecific", IF_ENTRY, 22, Syntax::ObjectId),
    Obj::ro("ifName", IFX_ENTRY, 1, Str),
    Obj::ro("ifInMulticastPkts", IFX_ENTRY, 2, C32),
    Obj::ro("ifInBroadcastPkts", IFX_ENTRY, 3, C32),
    Obj::ro("ifOutMulticastPkts", IFX_ENTRY, 4, C32),
    Obj::ro("ifOutBroadcastPkts", IFX_ENTRY, 5, C32),
    Obj::ro("ifHCInOctets", IFX_ENTRY, 6, C64),
    Obj::ro("ifHCInUcastPkts", IFX_ENTRY, 7, C64),
    Obj::ro("ifHCInMulticastPkts", IFX_ENTRY, 8, C64),
    Obj::ro("ifHCInBroadcastPkts", IFX_ENTRY, 9, C64),
    Obj::ro("ifHCOutOctets", IFX_ENTRY, 10, C64),
    Obj::ro("ifHCOutUcastPkts", IFX_ENTRY, 11, C64),
    Obj::ro("ifHCOutMulticastPkts", IFX_ENTRY, 12, C64),
    Obj::ro("ifHCOutBroadcastPkts", IFX_ENTRY, 13, C64),
    Obj::ro("ifLinkUpDownTrapEnable", IFX_ENTRY, 14, Int),
    Obj::ro("ifHighSpeed", IFX_ENTRY, 15, G32),
    Obj::ro("ifPromiscuousMode", IFX_ENTRY, 16, Int),
    Obj::ro("ifConnectorPresent", IFX_ENTRY, 17, Int),
    Obj::ro("ifAlias", IFX_ENTRY, 18, Str),
    Obj::ro(
        "ifCounterDiscontinuityTime",
        IFX_ENTRY,
        19,
        Syntax::TimeTicks,
    ),
    Obj::index("ifStackHigherLayer", STACK_ENTRY, 1, Int),
    Obj::index("ifStackLowerLayer", STACK_ENTRY, 2, Int),
    Obj::ro("ifStackStatus", STACK_ENTRY, 3, Int),
    Obj::absent("ifRcvAddressStatus", RCV_ENTRY, 2, Int),
    Obj::absent("ifRcvAddressType", RCV_ENTRY, 3, Int),
    Obj::ro("ifTableLastChange", IF_MIB_OBJECTS, 5, Syntax::TimeTicks),
    Obj::ro("ifStackLastChange", IF_MIB_OBJECTS, 6, Syntax::TimeTicks),
];

/// IF-MIB over the network group.
pub struct IfMib;

impl Module for IfMib {
    fn name(&self) -> &'static str {
        "IF-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn capability(&self) -> Option<Capability> {
        Some(Capability {
            id: IF_MIB,
            descr: "The interfaces MIB (RFC 2863)",
        })
    }

    fn fill(&self, snap: &Snapshot, out: &mut Instances) {
        let Some(net) = &snap.network else { return };
        out.scalar(
            IFACES,
            1,
            Value::Integer(i32::try_from(net.interfaces.len()).unwrap_or(i32::MAX)),
        );
        // The interface list is read whole at each refresh: no change
        // since the agent started is known.
        out.scalar(IF_MIB_OBJECTS, 5, Value::TimeTicks(0));
        out.scalar(IF_MIB_OBJECTS, 6, Value::TimeTicks(0));
        for i in &net.interfaces {
            if_row(out, i);
            ifx_row(out, i);
        }
        stack(out, &net.interfaces);
    }
}

fn int(v: u32) -> Value {
    Value::Integer(i32::try_from(v).unwrap_or(i32::MAX))
}

fn if_row(out: &mut Instances, i: &Interface) {
    let idx = Index::new().int(i.index);
    let mut r = out.row(IF_ENTRY, idx.arcs());
    r.col(1, int(i.index))
        .col(2, Value::text(&i.descr))
        .col(3, int(i.kind))
        .col(4, int(i.mtu))
        // Mandatory (RFC 2863): 0 when the driver does not know it.
        .col(
            5,
            Value::Gauge32(u32::try_from(i.speed.unwrap_or(0)).unwrap_or(u32::MAX)),
        )
        .col(6, Value::OctetString(i.mac.clone()))
        .col(7, Value::Integer(if i.admin_up { 1 } else { 2 }))
        .col(8, Value::Integer(i.oper as i32))
        .col(9, Value::TimeTicks(i.last_change));
    if let Some(c) = &i.counters {
        r.col(10, c32(c.in_octets))
            .col(11, c32(c.in_ucast))
            .col(13, c32(c.in_discards))
            .col(14, c32(c.in_errors))
            .opt(15, c.in_unknown_protos.map(c32))
            .col(16, c32(c.out_octets))
            .col(17, c32(c.out_ucast))
            .col(19, c32(c.out_discards))
            .col(20, c32(c.out_errors));
    }
}

fn ifx_row(out: &mut Instances, i: &Interface) {
    let idx = Index::new().int(i.index);
    let mut r = out.row(IFX_ENTRY, idx.arcs());
    r.col(1, Value::text(&i.name));
    if let Some(c) = &i.counters {
        r.opt(2, c.in_mcast.map(c32))
            .opt(3, c.in_bcast.map(c32))
            .opt(4, c.out_mcast.map(c32))
            .opt(5, c.out_bcast.map(c32))
            .col(6, Value::Counter64(c.in_octets))
            .col(7, Value::Counter64(c.in_ucast))
            .opt(8, c.in_mcast.map(Value::Counter64))
            .opt(9, c.in_bcast.map(Value::Counter64))
            .col(10, Value::Counter64(c.out_octets))
            .col(11, Value::Counter64(c.out_ucast))
            .opt(12, c.out_mcast.map(Value::Counter64))
            .opt(13, c.out_bcast.map(Value::Counter64));
    }
    // The agent sends linkUp and linkDown for every interface.
    r.col(14, Value::Integer(1))
        .col(
            15,
            Value::Gauge32(u32::try_from(i.speed.unwrap_or(0) / 1_000_000).unwrap_or(u32::MAX)),
        )
        .col(16, truth(i.promiscuous))
        .col(17, truth(i.connector))
        .col(18, Value::text(&i.alias))
        .col(19, Value::TimeTicks(0));
}

/// `ifStackTable` (RFC 2863 §6): a row for each layering, and 0 above a
/// top interface and below a bottom one.
fn stack(out: &mut Instances, ifs: &[Interface]) {
    let mut pairs: Vec<(u32, u32)> = Vec::new();
    for i in ifs {
        if i.lower.is_empty() {
            pairs.push((i.index, 0));
        }
        pairs.extend(i.lower.iter().map(|&l| (i.index, l)));
        if !ifs.iter().any(|u| u.lower.contains(&i.index)) {
            pairs.push((0, i.index));
        }
    }
    for (hi, lo) in pairs {
        let idx = Index::new().int(hi).int(lo);
        out.row(STACK_ENTRY, idx.arcs()).col(3, Value::Integer(1));
    }
}
