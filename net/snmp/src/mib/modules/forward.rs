// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Routes: IP-FORWARD-MIB's `inetCidrRouteTable` (RFC 4292) and RFC
//! 1213's `ipRouteTable` (IPv4, one route a destination).

use std::net::{IpAddr, Ipv4Addr};

use super::ip::addr::mask;
use crate::mib::host::{Network, Route, RouteKind, Snapshot, route_proto};
use crate::mib::index::Index;
use crate::mib::{Capability, Instances, Module, Obj, Syntax};
use crate::oid::Oid;
use crate::value::Value;

const FORWARD: &[u32] = &[1, 3, 6, 1, 2, 1, 4, 24];
const CIDR_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 4, 24, 7, 1];
const ROUTE_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 4, 21, 1];

use Syntax::{Gauge32 as G32, Integer as Int, IpAddress as Ip, ObjectId as Id, OctetString as Str};

static OBJS: &[Obj] = &[
    Obj::ro("inetCidrRouteNumber", FORWARD, 6, G32),
    // Linux does not count valid routes it discarded.
    Obj::absent("inetCidrRouteDiscards", FORWARD, 8, Syntax::Counter32),
    Obj::index("inetCidrRouteDestType", CIDR_ENTRY, 1, Int),
    Obj::index("inetCidrRouteDest", CIDR_ENTRY, 2, Str),
    Obj::index("inetCidrRoutePfxLen", CIDR_ENTRY, 3, G32),
    Obj::index("inetCidrRoutePolicy", CIDR_ENTRY, 4, Id),
    Obj::index("inetCidrRouteNextHopType", CIDR_ENTRY, 5, Int),
    Obj::index("inetCidrRouteNextHop", CIDR_ENTRY, 6, Str),
    // The columns below are read-create in RFC 4292: ADDTCPRTE makes
    // routes.
    Obj::ro("inetCidrRouteIfIndex", CIDR_ENTRY, 7, Int),
    Obj::ro("inetCidrRouteType", CIDR_ENTRY, 8, Int),
    Obj::ro("inetCidrRouteProto", CIDR_ENTRY, 9, Int),
    // The kernel does not keep a route's age.
    Obj::absent("inetCidrRouteAge", CIDR_ENTRY, 10, G32),
    Obj::ro("inetCidrRouteNextHopAS", CIDR_ENTRY, 11, G32),
    Obj::ro("inetCidrRouteMetric1", CIDR_ENTRY, 12, Int),
    Obj::ro("inetCidrRouteMetric2", CIDR_ENTRY, 13, Int),
    Obj::ro("inetCidrRouteMetric3", CIDR_ENTRY, 14, Int),
    Obj::ro("inetCidrRouteMetric4", CIDR_ENTRY, 15, Int),
    Obj::ro("inetCidrRouteMetric5", CIDR_ENTRY, 16, Int),
    Obj::ro("inetCidrRouteStatus", CIDR_ENTRY, 17, Int),
    // RFC 1213: read-write, read-only here.
    Obj::ro("ipRouteDest", ROUTE_ENTRY, 1, Ip),
    Obj::ro("ipRouteIfIndex", ROUTE_ENTRY, 2, Int),
    Obj::ro("ipRouteMetric1", ROUTE_ENTRY, 3, Int),
    Obj::ro("ipRouteMetric2", ROUTE_ENTRY, 4, Int),
    Obj::ro("ipRouteMetric3", ROUTE_ENTRY, 5, Int),
    Obj::ro("ipRouteMetric4", ROUTE_ENTRY, 6, Int),
    Obj::ro("ipRouteNextHop", ROUTE_ENTRY, 7, Ip),
    Obj::ro("ipRouteType", ROUTE_ENTRY, 8, Int),
    Obj::ro("ipRouteProto", ROUTE_ENTRY, 9, Int),
    Obj::absent("ipRouteAge", ROUTE_ENTRY, 10, Int),
    Obj::ro("ipRouteMask", ROUTE_ENTRY, 11, Ip),
    Obj::ro("ipRouteMetric5", ROUTE_ENTRY, 12, Int),
    Obj::ro("ipRouteInfo", ROUTE_ENTRY, 13, Id),
];

static ABSENT: &[(&str, &[u32])] = &[
    ("ipForwardTable (obsolete)", &[1, 3, 6, 1, 2, 1, 4, 24, 2]),
    (
        "ipCidrRouteNumber (deprecated)",
        &[1, 3, 6, 1, 2, 1, 4, 24, 3],
    ),
    (
        "ipCidrRouteTable (deprecated)",
        &[1, 3, 6, 1, 2, 1, 4, 24, 4],
    ),
];

/// `ipForward`'s identity in IP-FORWARD-MIB.
pub const IP_FORWARD: &[u32] = FORWARD;

/// Both route tables.
pub struct Routes;

impl Module for Routes {
    fn name(&self) -> &'static str {
        "IP-FORWARD-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn absent_subtrees(&self) -> &'static [(&'static str, &'static [u32])] {
        ABSENT
    }

    fn capability(&self) -> Option<Capability> {
        Some(Capability {
            id: IP_FORWARD,
            descr: "The IP forwarding table MIB (RFC 4292)",
        })
    }

    fn fill(&self, snap: &Snapshot, out: &mut Instances) {
        let Some(net) = &snap.network else { return };
        out.scalar(FORWARD, 6, super::g32(net.routes.len() as u64));
        for r in &net.routes {
            cidr_row(out, r);
        }
        route_1213(out, net);
    }
}

fn metric(r: &Route) -> i32 {
    r.metric.unwrap_or(-1)
}

fn cidr_row(out: &mut Instances, r: &Route) {
    // RFC 4292: a route that is not remote has no next hop (unknown(0),
    // an empty address).
    let hop = if r.kind == RouteKind::Remote {
        r.next_hop
    } else {
        None
    };
    let idx = Index::new()
        .inet(Some(r.dest))
        .int(u32::from(r.prefix))
        .oid(&Oid::from_slice(&[0, 0]), false)
        .inet(hop);
    out.row(CIDR_ENTRY, idx.arcs())
        .col(7, super::i32v_u32(r.if_index))
        .col(8, Value::Integer(r.kind as i32))
        .col(9, super::i32v_u32(r.proto))
        .col(11, Value::Gauge32(0))
        .col(12, Value::Integer(metric(r)))
        .col(13, Value::Integer(-1))
        .col(14, Value::Integer(-1))
        .col(15, Value::Integer(-1))
        .col(16, Value::Integer(-1))
        .col(17, Value::Integer(1));
}

/// RFC 1213's table: IPv4 routes, one a destination (the lowest
/// metric; the first of equals).
fn route_1213(out: &mut Instances, net: &Network) {
    let mut v4: Vec<(&Route, Ipv4Addr)> = net
        .routes
        .iter()
        .filter_map(|r| match r.dest {
            IpAddr::V4(d) => Some((r, d)),
            IpAddr::V6(_) => None,
        })
        .collect();
    v4.sort_by_key(|(r, d)| (*d, metric(r)));
    v4.dedup_by_key(|(_, d)| *d);
    for (r, d) in v4 {
        // RFC 1213: a direct route's next hop is the agent's own address
        // on the interface.
        let hop = match (r.kind, r.next_hop) {
            (RouteKind::Remote, Some(IpAddr::V4(h))) => Some(h),
            (RouteKind::Local, _) => net.addrs.iter().find_map(|a| match a.addr {
                IpAddr::V4(x) if a.index == r.if_index => Some(x),
                _ => None,
            }),
            _ => None,
        };
        let ty = match r.kind {
            RouteKind::Local => 3,
            RouteKind::Remote => 4,
            _ => 1,
        };
        // RFC 1213's protocols stop at 14; DHCP is other(1).
        let proto = if r.proto > 14 {
            route_proto::OTHER
        } else {
            r.proto
        };
        let idx = Index::new().ipv4(d);
        out.row(ROUTE_ENTRY, idx.arcs())
            .col(1, Value::IpAddress(d.octets()))
            .col(2, super::i32v_u32(r.if_index))
            .col(3, Value::Integer(metric(r)))
            .col(4, Value::Integer(-1))
            .col(5, Value::Integer(-1))
            .col(6, Value::Integer(-1))
            .opt(7, hop.map(|h| Value::IpAddress(h.octets())))
            .col(8, Value::Integer(ty))
            .col(9, super::i32v_u32(proto))
            .col(11, Value::IpAddress(mask(r.prefix).octets()))
            .col(12, Value::Integer(-1))
            .col(13, Value::ObjectId(Oid::from_slice(&[0, 0])));
    }
}
