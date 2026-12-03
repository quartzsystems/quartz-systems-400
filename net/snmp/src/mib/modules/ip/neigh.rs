// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! IP-MIB's neighbours: RFC 1213's `ipNetToMediaTable` (ARP) and RFC
//! 4293's `ipNetToPhysicalTable` (ARP and NDP).

use std::net::IpAddr;

use crate::mib::host::{Neighbor, NeighborState, Snapshot};
use crate::mib::index::Index;
use crate::mib::{Instances, Module, Obj, Syntax};
use crate::value::Value;

const MEDIA_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 4, 22, 1];
const PHYS_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 4, 35, 1];

use Syntax::{Integer as Int, OctetString as Str};

// The writable columns of both tables are read-only: the cache is the
// kernel's.
static OBJS: &[Obj] = &[
    Obj::ro("ipNetToMediaIfIndex", MEDIA_ENTRY, 1, Int),
    Obj::ro("ipNetToMediaPhysAddress", MEDIA_ENTRY, 2, Str),
    Obj::ro("ipNetToMediaNetAddress", MEDIA_ENTRY, 3, Syntax::IpAddress),
    Obj::ro("ipNetToMediaType", MEDIA_ENTRY, 4, Int),
    Obj::index("ipNetToPhysicalIfIndex", PHYS_ENTRY, 1, Int),
    Obj::index("ipNetToPhysicalNetAddressType", PHYS_ENTRY, 2, Int),
    Obj::index("ipNetToPhysicalNetAddress", PHYS_ENTRY, 3, Str),
    Obj::ro("ipNetToPhysicalPhysAddress", PHYS_ENTRY, 4, Str),
    // The kernel does not say when an entry was last updated.
    Obj::absent(
        "ipNetToPhysicalLastUpdated",
        PHYS_ENTRY,
        5,
        Syntax::TimeTicks,
    ),
    Obj::ro("ipNetToPhysicalType", PHYS_ENTRY, 6, Int),
    Obj::ro("ipNetToPhysicalState", PHYS_ENTRY, 7, Int),
    Obj::ro("ipNetToPhysicalRowStatus", PHYS_ENTRY, 8, Int),
];

/// The two neighbour tables.
pub struct IpNeighbors;

impl Module for IpNeighbors {
    fn name(&self) -> &'static str {
        "IP-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn fill(&self, snap: &Snapshot, out: &mut Instances) {
        let Some(net) = &snap.network else { return };
        for n in &net.neighbors {
            let ty = kind(n);
            let mac = n.mac.clone().map(Value::OctetString);
            let ifx = Value::Integer(i32::try_from(n.index).unwrap_or(i32::MAX));
            if let IpAddr::V4(v4) = n.addr {
                let idx = Index::new().int(n.index).ipv4(v4);
                out.row(MEDIA_ENTRY, idx.arcs())
                    .col(1, ifx.clone())
                    .opt(2, mac.clone())
                    .col(3, Value::IpAddress(v4.octets()))
                    .col(4, Value::Integer(ty));
            }
            let idx = Index::new().int(n.index).inet(Some(n.addr));
            out.row(PHYS_ENTRY, idx.arcs())
                .opt(4, mac)
                .col(6, Value::Integer(ty))
                .col(7, Value::Integer(n.state as i32))
                .col(8, Value::Integer(1));
        }
    }
}

/// `static(4)`, `invalid(2)` or `dynamic(3)`: the values both tables'
/// type columns share.
fn kind(n: &Neighbor) -> i32 {
    if n.permanent {
        4
    } else if matches!(n.state, NeighborState::Invalid | NeighborState::Incomplete) {
        2
    } else {
        3
    }
}
