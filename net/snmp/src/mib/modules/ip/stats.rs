// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! IP-MIB's per-version statistics (RFC 4293): `ipSystemStatsTable`,
//! `icmpStatsTable` and `icmpMsgStatsTable`, one row for IPv4 and one
//! for IPv6, from the kernel's counters.

use super::super::{c32i, c64i};
use crate::mib::host::{Network, Snapshot};
use crate::mib::index::Index;
use crate::mib::{Instances, Module, Obj, Syntax};
use crate::value::Value;

const SYS_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 4, 31, 1, 1];
const ICMP_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 5, 29, 1];
const MSG_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 5, 30, 1];

/// The milliseconds between refreshes (docs/SNMP.md §5: at most once a
/// second).
pub const REFRESH_MS: u32 = 1000;

use Syntax::{Counter32 as C32, Counter64 as C64};

/// An `ipSystemStats` column: its arc, syntax and the kernel's IPv4 and
/// IPv6 counters behind it.
struct Col {
    arc: u32,
    v4: Option<&'static str>,
    v6: Option<&'static str>,
}

const fn col(arc: u32, v4: &'static str, v6: &'static str) -> Col {
    Col {
        arc,
        v4: Some(v4),
        v6: Some(v6),
    }
}

/// Each pair is the `Counter32` then its `Counter64` (`HC`) column.
static COLS: &[Col] = &[
    col(3, "Ip.InReceives", "Ip6InReceives"),
    col(5, "IpExt.InOctets", "Ip6InOctets"),
    col(7, "Ip.InHdrErrors", "Ip6InHdrErrors"),
    col(8, "IpExt.InNoRoutes", "Ip6InNoRoutes"),
    col(9, "Ip.InAddrErrors", "Ip6InAddrErrors"),
    col(10, "Ip.InUnknownProtos", "Ip6InUnknownProtos"),
    col(11, "IpExt.InTruncatedPkts", "Ip6InTruncatedPkts"),
    // Linux counts forwarded datagrams once.
    col(12, "Ip.ForwDatagrams", "Ip6OutForwDatagrams"),
    col(14, "Ip.ReasmReqds", "Ip6ReasmReqds"),
    col(15, "Ip.ReasmOKs", "Ip6ReasmOKs"),
    col(16, "Ip.ReasmFails", "Ip6ReasmFails"),
    col(17, "Ip.InDiscards", "Ip6InDiscards"),
    col(18, "Ip.InDelivers", "Ip6InDelivers"),
    col(20, "Ip.OutRequests", "Ip6OutRequests"),
    col(22, "Ip.OutNoRoutes", "Ip6OutNoRoutes"),
    col(23, "Ip.ForwDatagrams", "Ip6OutForwDatagrams"),
    col(25, "Ip.OutDiscards", "Ip6OutDiscards"),
    col(27, "Ip.FragOKs", "Ip6FragOKs"),
    col(28, "Ip.FragFails", "Ip6FragFails"),
    col(29, "Ip.FragCreates", "Ip6FragCreates"),
    col(30, "Ip.OutTransmits", "Ip6OutTransmits"),
    col(32, "IpExt.OutOctets", "Ip6OutOctets"),
    col(34, "IpExt.InMcastPkts", "Ip6InMcastPkts"),
    col(36, "IpExt.InMcastOctets", "Ip6InMcastOctets"),
    col(38, "IpExt.OutMcastPkts", "Ip6OutMcastPkts"),
    col(40, "IpExt.OutMcastOctets", "Ip6OutMcastOctets"),
    Col {
        arc: 42,
        v4: Some("IpExt.InBcastPkts"),
        v6: None,
    },
    Col {
        arc: 44,
        v4: Some("IpExt.OutBcastPkts"),
        v6: None,
    },
];

/// Which columns have an `HC` twin at `arc + 1`.
const HC: &[u32] = &[3, 5, 12, 18, 20, 23, 30, 32, 34, 36, 38, 40, 42, 44];

static OBJS: &[Obj] = &[
    Obj::index("ipSystemStatsIPVersion", SYS_ENTRY, 1, Syntax::Integer),
    Obj::ro("ipSystemStatsInReceives", SYS_ENTRY, 3, C32),
    Obj::ro("ipSystemStatsHCInReceives", SYS_ENTRY, 4, C64),
    Obj::ro("ipSystemStatsInOctets", SYS_ENTRY, 5, C32),
    Obj::ro("ipSystemStatsHCInOctets", SYS_ENTRY, 6, C64),
    Obj::ro("ipSystemStatsInHdrErrors", SYS_ENTRY, 7, C32),
    Obj::ro("ipSystemStatsInNoRoutes", SYS_ENTRY, 8, C32),
    Obj::ro("ipSystemStatsInAddrErrors", SYS_ENTRY, 9, C32),
    Obj::ro("ipSystemStatsInUnknownProtos", SYS_ENTRY, 10, C32),
    Obj::ro("ipSystemStatsInTruncatedPkts", SYS_ENTRY, 11, C32),
    Obj::ro("ipSystemStatsInForwDatagrams", SYS_ENTRY, 12, C32),
    Obj::ro("ipSystemStatsHCInForwDatagrams", SYS_ENTRY, 13, C64),
    Obj::ro("ipSystemStatsReasmReqds", SYS_ENTRY, 14, C32),
    Obj::ro("ipSystemStatsReasmOKs", SYS_ENTRY, 15, C32),
    Obj::ro("ipSystemStatsReasmFails", SYS_ENTRY, 16, C32),
    Obj::ro("ipSystemStatsInDiscards", SYS_ENTRY, 17, C32),
    Obj::ro("ipSystemStatsInDelivers", SYS_ENTRY, 18, C32),
    Obj::ro("ipSystemStatsHCInDelivers", SYS_ENTRY, 19, C64),
    Obj::ro("ipSystemStatsOutRequests", SYS_ENTRY, 20, C32),
    Obj::ro("ipSystemStatsHCOutRequests", SYS_ENTRY, 21, C64),
    Obj::ro("ipSystemStatsOutNoRoutes", SYS_ENTRY, 22, C32),
    Obj::ro("ipSystemStatsOutForwDatagrams", SYS_ENTRY, 23, C32),
    Obj::ro("ipSystemStatsHCOutForwDatagrams", SYS_ENTRY, 24, C64),
    Obj::ro("ipSystemStatsOutDiscards", SYS_ENTRY, 25, C32),
    // Linux does not count datagrams that needed fragmenting apart.
    Obj::absent("ipSystemStatsOutFragReqds", SYS_ENTRY, 26, C32),
    Obj::ro("ipSystemStatsOutFragOKs", SYS_ENTRY, 27, C32),
    Obj::ro("ipSystemStatsOutFragFails", SYS_ENTRY, 28, C32),
    Obj::ro("ipSystemStatsOutFragCreates", SYS_ENTRY, 29, C32),
    Obj::ro("ipSystemStatsOutTransmits", SYS_ENTRY, 30, C32),
    Obj::ro("ipSystemStatsHCOutTransmits", SYS_ENTRY, 31, C64),
    Obj::ro("ipSystemStatsOutOctets", SYS_ENTRY, 32, C32),
    Obj::ro("ipSystemStatsHCOutOctets", SYS_ENTRY, 33, C64),
    Obj::ro("ipSystemStatsInMcastPkts", SYS_ENTRY, 34, C32),
    Obj::ro("ipSystemStatsHCInMcastPkts", SYS_ENTRY, 35, C64),
    Obj::ro("ipSystemStatsInMcastOctets", SYS_ENTRY, 36, C32),
    Obj::ro("ipSystemStatsHCInMcastOctets", SYS_ENTRY, 37, C64),
    Obj::ro("ipSystemStatsOutMcastPkts", SYS_ENTRY, 38, C32),
    Obj::ro("ipSystemStatsHCOutMcastPkts", SYS_ENTRY, 39, C64),
    Obj::ro("ipSystemStatsOutMcastOctets", SYS_ENTRY, 40, C32),
    Obj::ro("ipSystemStatsHCOutMcastOctets", SYS_ENTRY, 41, C64),
    Obj::ro("ipSystemStatsInBcastPkts", SYS_ENTRY, 42, C32),
    Obj::ro("ipSystemStatsHCInBcastPkts", SYS_ENTRY, 43, C64),
    Obj::ro("ipSystemStatsOutBcastPkts", SYS_ENTRY, 44, C32),
    Obj::ro("ipSystemStatsHCOutBcastPkts", SYS_ENTRY, 45, C64),
    Obj::ro(
        "ipSystemStatsDiscontinuityTime",
        SYS_ENTRY,
        46,
        Syntax::TimeTicks,
    ),
    Obj::ro("ipSystemStatsRefreshRate", SYS_ENTRY, 47, Syntax::Gauge32),
    Obj::index("icmpStatsIPVersion", ICMP_ENTRY, 1, Syntax::Integer),
    Obj::ro("icmpStatsInMsgs", ICMP_ENTRY, 2, C32),
    Obj::ro("icmpStatsInErrors", ICMP_ENTRY, 3, C32),
    Obj::ro("icmpStatsOutMsgs", ICMP_ENTRY, 4, C32),
    Obj::ro("icmpStatsOutErrors", ICMP_ENTRY, 5, C32),
    Obj::index("icmpMsgStatsIPVersion", MSG_ENTRY, 1, Syntax::Integer),
    Obj::index("icmpMsgStatsType", MSG_ENTRY, 2, Syntax::Integer),
    Obj::ro("icmpMsgStatsInPkts", MSG_ENTRY, 3, C32),
    Obj::ro("icmpMsgStatsOutPkts", MSG_ENTRY, 4, C32),
];

/// The three statistics tables.
pub struct IpStats;

impl Module for IpStats {
    fn name(&self) -> &'static str {
        "IP-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn fill(&self, snap: &Snapshot, out: &mut Instances) {
        let Some(net) = &snap.network else { return };
        for v6 in [false, true] {
            let version = if v6 { 2 } else { 1 };
            system_row(out, net, version, v6);
            icmp_rows(out, net, version, v6);
        }
    }
}

fn system_row(out: &mut Instances, net: &Network, version: u32, v6: bool) {
    let first = if v6 { "Ip6InReceives" } else { "Ip.InReceives" };
    if net.stat(first).is_none() {
        return;
    }
    let idx = Index::new().int(version);
    let mut r = out.row(SYS_ENTRY, idx.arcs());
    for c in COLS {
        let key = if v6 { c.v6 } else { c.v4 };
        let Some(v) = key.and_then(|k| net.stat(k)) else {
            continue;
        };
        r.col(c.arc, c32i(v));
        if HC.contains(&c.arc) {
            r.col(c.arc + 1, c64i(v));
        }
    }
    r.col(46, Value::TimeTicks(0))
        .col(47, Value::Gauge32(REFRESH_MS));
}

fn icmp_rows(out: &mut Instances, net: &Network, version: u32, v6: bool) {
    let (p, msg) = if v6 {
        ("Icmp6", "Icmp6")
    } else {
        ("Icmp.", "IcmpMsg.")
    };
    if net.stat(&format!("{p}InMsgs")).is_some() {
        let idx = Index::new().int(version);
        let mut r = out.row(ICMP_ENTRY, idx.arcs());
        for (arc, name) in [
            (2, "InMsgs"),
            (3, "InErrors"),
            (4, "OutMsgs"),
            (5, "OutErrors"),
        ] {
            r.opt(arc, net.stat(&format!("{p}{name}")).map(c32i));
        }
    }
    // The kernel lists a message type once it has been counted; the
    // other direction of a listed type is 0.
    let mut types: Vec<u32> = net
        .stats
        .keys()
        .filter_map(|k| {
            let rest = k.strip_prefix(msg)?;
            let n = rest
                .strip_prefix("InType")
                .or_else(|| rest.strip_prefix("OutType"))?;
            n.parse().ok()
        })
        .collect();
    types.sort_unstable();
    types.dedup();
    for t in types {
        let idx = Index::new().int(version).int(t);
        let get = |dir: &str| c32i(net.stat(&format!("{msg}{dir}Type{t}")).unwrap_or(0));
        out.row(MSG_ENTRY, idx.arcs())
            .col(3, get("In"))
            .col(4, get("Out"));
    }
}
