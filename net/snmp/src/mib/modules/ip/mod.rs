// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! IP-MIB (RFC 4293, with RFC 1213's `ip` and `icmp` scalars): the
//! scalars here; addresses, neighbours and the statistics tables in the
//! files beside.

pub mod addr;
pub mod neigh;
pub mod stats;

use super::kernel_scalars;
use crate::mib::host::Snapshot;
use crate::mib::{Capability, Instances, Module, Obj, Syntax};
use crate::value::Value;

/// `ip` (`mib-2.4`).
pub const IP: &[u32] = &[1, 3, 6, 1, 2, 1, 4];
/// `icmp` (`mib-2.5`).
pub const ICMP: &[u32] = &[1, 3, 6, 1, 2, 1, 5];
/// `ipMIB`.
pub const IP_MIB: &[u32] = &[1, 3, 6, 1, 2, 1, 48];

use Syntax::{Counter32 as C32, Integer as Int};

static OBJS: &[Obj] = &[
    // read-write in RFC 4293: CHGTCPA IPDTGFWD sets it.
    Obj::ro("ipForwarding", IP, 1, Int),
    // read-write in RFC 4293: CHGTCPA IPTTL sets it.
    Obj::ro("ipDefaultTTL", IP, 2, Int),
    Obj::ro("ipInReceives", IP, 3, C32),
    Obj::ro("ipInHdrErrors", IP, 4, C32),
    Obj::ro("ipInAddrErrors", IP, 5, C32),
    Obj::ro("ipForwDatagrams", IP, 6, C32),
    Obj::ro("ipInUnknownProtos", IP, 7, C32),
    Obj::ro("ipInDiscards", IP, 8, C32),
    Obj::ro("ipInDelivers", IP, 9, C32),
    Obj::ro("ipOutRequests", IP, 10, C32),
    Obj::ro("ipOutDiscards", IP, 11, C32),
    Obj::ro("ipOutNoRoutes", IP, 12, C32),
    Obj::ro("ipReasmTimeout", IP, 13, Int),
    Obj::ro("ipReasmReqds", IP, 14, C32),
    Obj::ro("ipReasmOKs", IP, 15, C32),
    Obj::ro("ipReasmFails", IP, 16, C32),
    Obj::ro("ipFragOKs", IP, 17, C32),
    Obj::ro("ipFragFails", IP, 18, C32),
    Obj::ro("ipFragCreates", IP, 19, C32),
    // Linux does not count valid routes it discarded.
    Obj::absent("ipRoutingDiscards", IP, 23, C32),
    Obj::ro("ipv6IpForwarding", IP, 25, Int),
    Obj::ro("ipv6IpDefaultHopLimit", IP, 26, Int),
    Obj::absent("ipv4InterfaceTableLastChange", IP, 27, Syntax::TimeTicks),
    Obj::absent("ipv6InterfaceTableLastChange", IP, 29, Syntax::TimeTicks),
    Obj::absent("ipAddressSpinLock", IP, 33, Int),
    Obj::absent("ipv6RouterAdvertSpinLock", IP, 38, Int),
    Obj::ro("icmpInMsgs", ICMP, 1, C32),
    Obj::ro("icmpInErrors", ICMP, 2, C32),
    Obj::ro("icmpInDestUnreachs", ICMP, 3, C32),
    Obj::ro("icmpInTimeExcds", ICMP, 4, C32),
    Obj::ro("icmpInParmProbs", ICMP, 5, C32),
    Obj::ro("icmpInSrcQuenchs", ICMP, 6, C32),
    Obj::ro("icmpInRedirects", ICMP, 7, C32),
    Obj::ro("icmpInEchos", ICMP, 8, C32),
    Obj::ro("icmpInEchoReps", ICMP, 9, C32),
    Obj::ro("icmpInTimestamps", ICMP, 10, C32),
    Obj::ro("icmpInTimestampReps", ICMP, 11, C32),
    Obj::ro("icmpInAddrMasks", ICMP, 12, C32),
    Obj::ro("icmpInAddrMaskReps", ICMP, 13, C32),
    Obj::ro("icmpOutMsgs", ICMP, 14, C32),
    Obj::ro("icmpOutErrors", ICMP, 15, C32),
    Obj::ro("icmpOutDestUnreachs", ICMP, 16, C32),
    Obj::ro("icmpOutTimeExcds", ICMP, 17, C32),
    Obj::ro("icmpOutParmProbs", ICMP, 18, C32),
    Obj::ro("icmpOutSrcQuenchs", ICMP, 19, C32),
    Obj::ro("icmpOutRedirects", ICMP, 20, C32),
    Obj::ro("icmpOutEchos", ICMP, 21, C32),
    Obj::ro("icmpOutEchoReps", ICMP, 22, C32),
    Obj::ro("icmpOutTimestamps", ICMP, 23, C32),
    Obj::ro("icmpOutTimestampReps", ICMP, 24, C32),
    Obj::ro("icmpOutAddrMasks", ICMP, 25, C32),
    Obj::ro("icmpOutAddrMaskReps", ICMP, 26, C32),
];

/// The tables of IP-MIB QS/400 does not serve (`noSuchObject`).
pub static ABSENT: &[(&str, &[u32])] = &[
    ("ipv4InterfaceTable", &[1, 3, 6, 1, 2, 1, 4, 28]),
    ("ipv6InterfaceTable", &[1, 3, 6, 1, 2, 1, 4, 30]),
    ("ipIfStatsTable", &[1, 3, 6, 1, 2, 1, 4, 31, 3]),
    ("ipAddressPrefixTable", &[1, 3, 6, 1, 2, 1, 4, 32]),
    ("ipv6ScopeZoneIndexTable", &[1, 3, 6, 1, 2, 1, 4, 36]),
    ("ipDefaultRouterTable", &[1, 3, 6, 1, 2, 1, 4, 37]),
    ("ipv6RouterAdvertTable", &[1, 3, 6, 1, 2, 1, 4, 39]),
];

/// IP-MIB's `ip` and `icmp` scalars.
pub struct IpScalars;

impl Module for IpScalars {
    fn name(&self) -> &'static str {
        "IP-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn absent_subtrees(&self) -> &'static [(&'static str, &'static [u32])] {
        ABSENT
    }

    fn capability(&self) -> Option<Capability> {
        Some(Capability {
            id: IP_MIB,
            descr: "The IP and ICMP MIB (RFC 4293)",
        })
    }

    fn fill(&self, snap: &Snapshot, out: &mut Instances) {
        let Some(net) = &snap.network else { return };
        kernel_scalars(out, net, OBJS, IP, "ip", "Ip");
        kernel_scalars(out, net, OBJS, ICMP, "icmp", "Icmp");
        out.scalar_opt(
            IP,
            25,
            net.ipv6_forwarding
                .map(|f| Value::Integer(if f { 1 } else { 2 })),
        );
        out.scalar_opt(IP, 26, net.ipv6_hop_limit.map(super::i32v_u32));
    }
}
