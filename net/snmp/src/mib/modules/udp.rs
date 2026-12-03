// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! UDP-MIB (RFC 4113): the scalars, the IPv4 `udpTable` and
//! `udpEndpointTable` for both families.

use std::collections::BTreeMap;
use std::net::SocketAddr;

use super::{c64i, kernel_scalars};
use crate::mib::host::Snapshot;
use crate::mib::index::Index;
use crate::mib::{Capability, Instances, Module, Obj, Syntax};
use crate::value::Value;

const UDP: &[u32] = &[1, 3, 6, 1, 2, 1, 7];
const UDP_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 7, 5, 1];
const ENDPOINT_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 7, 7, 1];

/// `udpMIB`.
pub const UDP_MIB: &[u32] = &[1, 3, 6, 1, 2, 1, 50];

use Syntax::{
    Counter32 as C32, Counter64 as C64, Gauge32 as G32, Integer as Int, OctetString as Str,
};

static OBJS: &[Obj] = &[
    Obj::ro("udpInDatagrams", UDP, 1, C32),
    Obj::ro("udpNoPorts", UDP, 2, C32),
    Obj::ro("udpInErrors", UDP, 3, C32),
    Obj::ro("udpOutDatagrams", UDP, 4, C32),
    Obj::ro("udpHCInDatagrams", UDP, 8, C64),
    Obj::ro("udpHCOutDatagrams", UDP, 9, C64),
    Obj::ro("udpLocalAddress", UDP_ENTRY, 1, Syntax::IpAddress),
    Obj::ro("udpLocalPort", UDP_ENTRY, 2, Int),
    Obj::index("udpEndpointLocalAddressType", ENDPOINT_ENTRY, 1, Int),
    Obj::index("udpEndpointLocalAddress", ENDPOINT_ENTRY, 2, Str),
    Obj::index("udpEndpointLocalPort", ENDPOINT_ENTRY, 3, G32),
    Obj::index("udpEndpointRemoteAddressType", ENDPOINT_ENTRY, 4, Int),
    Obj::index("udpEndpointRemoteAddress", ENDPOINT_ENTRY, 5, Str),
    Obj::index("udpEndpointRemotePort", ENDPOINT_ENTRY, 6, G32),
    Obj::index("udpEndpointInstance", ENDPOINT_ENTRY, 7, G32),
    Obj::ro("udpEndpointProcess", ENDPOINT_ENTRY, 8, G32),
];

/// UDP-MIB.
pub struct UdpMib;

impl Module for UdpMib {
    fn name(&self) -> &'static str {
        "UDP-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn capability(&self) -> Option<Capability> {
        Some(Capability {
            id: UDP_MIB,
            descr: "The UDP MIB (RFC 4113)",
        })
    }

    fn fill(&self, snap: &Snapshot, out: &mut Instances) {
        let Some(net) = &snap.network else { return };
        kernel_scalars(out, net, OBJS, UDP, "udp", "Udp");
        // Linux's datagram counters are 64 bits.
        out.scalar_opt(UDP, 8, net.stat("Udp.InDatagrams").map(c64i));
        out.scalar_opt(UDP, 9, net.stat("Udp.OutDatagrams").map(c64i));
        let mut instances: BTreeMap<Vec<u32>, u32> = BTreeMap::new();
        for e in &net.udp {
            if let SocketAddr::V4(l) = e.local {
                let idx = Index::new().ipv4(*l.ip()).int(u32::from(l.port()));
                out.row(UDP_ENTRY, idx.arcs())
                    .col(1, Value::IpAddress(l.ip().octets()))
                    .col(2, Value::Integer(i32::from(l.port())));
            }
            // RFC 4113: unknown(0) and an empty address for every local
            // address, and for every remote one when not connected.
            let lip = e.local.ip();
            let local = if lip.is_unspecified() {
                None
            } else {
                Some(lip)
            };
            let key = Index::new()
                .inet(local)
                .int(u32::from(e.local.port()))
                .inet(e.remote.map(|r| r.ip()))
                .int(u32::from(e.remote.map_or(0, |r| r.port())));
            // The instance tells apart endpoints the rest names alike.
            let n = instances.entry(key.arcs().to_vec()).or_insert(0);
            *n += 1;
            let idx = key.int(*n);
            out.row(ENDPOINT_ENTRY, idx.arcs())
                .opt(8, e.process.map(Value::Gauge32));
        }
    }
}
