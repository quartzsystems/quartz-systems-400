// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! IP-MIB's addresses: RFC 1213's `ipAddrTable` (IPv4) and RFC 4293's
//! `ipAddressTable` (both families).

use std::net::{IpAddr, Ipv4Addr};

use crate::mib::host::{AddrOrigin, IfAddr, Snapshot};
use crate::mib::index::Index;
use crate::mib::{Instances, Module, Obj, Syntax};
use crate::oid::Oid;
use crate::value::Value;

const ADDR_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 4, 20, 1];
const ADDRESS_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 4, 34, 1];

use Syntax::{Integer as Int, IpAddress as Ip};

static OBJS: &[Obj] = &[
    Obj::ro("ipAdEntAddr", ADDR_ENTRY, 1, Ip),
    Obj::ro("ipAdEntIfIndex", ADDR_ENTRY, 2, Int),
    Obj::ro("ipAdEntNetMask", ADDR_ENTRY, 3, Ip),
    Obj::ro("ipAdEntBcastAddr", ADDR_ENTRY, 4, Int),
    Obj::ro("ipAdEntReasmMaxSize", ADDR_ENTRY, 5, Int),
    Obj::index("ipAddressAddrType", ADDRESS_ENTRY, 1, Int),
    Obj::index("ipAddressAddr", ADDRESS_ENTRY, 2, Syntax::OctetString),
    // The columns below are read-create in RFC 4293: ADDTCPIFC makes
    // addresses.
    Obj::ro("ipAddressIfIndex", ADDRESS_ENTRY, 3, Int),
    Obj::ro("ipAddressType", ADDRESS_ENTRY, 4, Int),
    Obj::ro("ipAddressPrefix", ADDRESS_ENTRY, 5, Syntax::ObjectId),
    Obj::ro("ipAddressOrigin", ADDRESS_ENTRY, 6, Int),
    Obj::ro("ipAddressStatus", ADDRESS_ENTRY, 7, Int),
    Obj::ro("ipAddressCreated", ADDRESS_ENTRY, 8, Syntax::TimeTicks),
    Obj::ro("ipAddressLastChanged", ADDRESS_ENTRY, 9, Syntax::TimeTicks),
    Obj::ro("ipAddressRowStatus", ADDRESS_ENTRY, 10, Int),
    Obj::ro("ipAddressStorageType", ADDRESS_ENTRY, 11, Int),
];

/// The two address tables.
pub struct IpAddresses;

impl Module for IpAddresses {
    fn name(&self) -> &'static str {
        "IP-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn fill(&self, snap: &Snapshot, out: &mut Instances) {
        let Some(net) = &snap.network else { return };
        for a in &net.addrs {
            if let IpAddr::V4(v4) = a.addr {
                addr_row(out, a, v4);
            }
            address_row(out, a);
        }
    }
}

/// The IPv4 mask of a prefix length.
#[must_use]
pub fn mask(prefix: u8) -> Ipv4Addr {
    let bits = if prefix == 0 {
        0
    } else {
        u32::MAX << (32 - u32::from(prefix.min(32)))
    };
    Ipv4Addr::from(bits)
}

fn int(v: u32) -> Value {
    Value::Integer(i32::try_from(v).unwrap_or(i32::MAX))
}

fn addr_row(out: &mut Instances, a: &IfAddr, v4: Ipv4Addr) {
    let idx = Index::new().ipv4(v4);
    out.row(ADDR_ENTRY, idx.arcs())
        .col(1, Value::IpAddress(v4.octets()))
        .col(2, int(a.index))
        .col(3, Value::IpAddress(mask(a.prefix).octets()))
        // RFC 1213: the low bit of the broadcast address.
        .opt(
            4,
            a.broadcast
                .map(|b| Value::Integer(i32::from(b.octets()[3] & 1))),
        )
        // The largest datagram Linux reassembles.
        .col(5, Value::Integer(65535));
}

fn address_row(out: &mut Instances, a: &IfAddr) {
    let idx = Index::new().inet_zoned(a.addr, Some(a.index));
    // ADDTCPIFC's addresses are kept with the configuration.
    let storage = if a.origin == AddrOrigin::Manual { 3 } else { 2 };
    out.row(ADDRESS_ENTRY, idx.arcs())
        .col(3, int(a.index))
        .col(4, Value::Integer(1))
        // No ipAddressPrefixTable: RFC 4293 allows { 0 0 }.
        .col(5, Value::ObjectId(Oid::from_slice(&[0, 0])))
        .col(6, Value::Integer(a.origin as i32))
        .col(7, Value::Integer(a.status as i32))
        .opt(8, a.created.map(Value::TimeTicks))
        .opt(9, a.last_changed.map(Value::TimeTicks))
        .col(10, Value::Integer(1))
        .col(11, Value::Integer(storage));
}

#[cfg(test)]
mod tests {
    use super::mask;

    #[test]
    fn masks() {
        assert_eq!(mask(0).to_string(), "0.0.0.0");
        assert_eq!(mask(24).to_string(), "255.255.255.0");
        assert_eq!(mask(32).to_string(), "255.255.255.255");
        assert_eq!(mask(9).to_string(), "255.128.0.0");
    }
}
