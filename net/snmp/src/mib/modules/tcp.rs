// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! TCP-MIB (RFC 4022): the scalars, the IPv4 `tcpConnTable`, and
//! `tcpConnectionTable` and `tcpListenerTable` for both families.

use std::collections::BTreeSet;
use std::net::SocketAddr;

use super::{c64i, kernel_scalars};
use crate::mib::host::{Snapshot, TcpConn, TcpState};
use crate::mib::index::Index;
use crate::mib::{Capability, Instances, Module, Obj, Syntax};
use crate::value::Value;

const TCP: &[u32] = &[1, 3, 6, 1, 2, 1, 6];
const CONN_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 6, 13, 1];
const CONNECTION_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 6, 19, 1];
const LISTENER_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 6, 20, 1];

/// `tcpMIB`.
pub const TCP_MIB: &[u32] = &[1, 3, 6, 1, 2, 1, 49];

use Syntax::{
    Counter32 as C32, Counter64 as C64, Gauge32 as G32, Integer as Int, OctetString as Str,
};

static OBJS: &[Obj] = &[
    Obj::ro("tcpRtoAlgorithm", TCP, 1, Int),
    Obj::ro("tcpRtoMin", TCP, 2, Int),
    Obj::ro("tcpRtoMax", TCP, 3, Int),
    Obj::ro("tcpMaxConn", TCP, 4, Int),
    Obj::ro("tcpActiveOpens", TCP, 5, C32),
    Obj::ro("tcpPassiveOpens", TCP, 6, C32),
    Obj::ro("tcpAttemptFails", TCP, 7, C32),
    Obj::ro("tcpEstabResets", TCP, 8, C32),
    Obj::ro("tcpCurrEstab", TCP, 9, G32),
    Obj::ro("tcpInSegs", TCP, 10, C32),
    Obj::ro("tcpOutSegs", TCP, 11, C32),
    Obj::ro("tcpRetransSegs", TCP, 12, C32),
    Obj::ro("tcpInErrs", TCP, 14, C32),
    Obj::ro("tcpOutRsts", TCP, 15, C32),
    Obj::ro("tcpHCInSegs", TCP, 17, C64),
    Obj::ro("tcpHCOutSegs", TCP, 18, C64),
    // read-write in RFC 4022 (deleteTCB): ENDTCPCNN ends a connection.
    Obj::ro("tcpConnState", CONN_ENTRY, 1, Int),
    Obj::ro("tcpConnLocalAddress", CONN_ENTRY, 2, Syntax::IpAddress),
    Obj::ro("tcpConnLocalPort", CONN_ENTRY, 3, Int),
    Obj::ro("tcpConnRemAddress", CONN_ENTRY, 4, Syntax::IpAddress),
    Obj::ro("tcpConnRemPort", CONN_ENTRY, 5, Int),
    Obj::index("tcpConnectionLocalAddressType", CONNECTION_ENTRY, 1, Int),
    Obj::index("tcpConnectionLocalAddress", CONNECTION_ENTRY, 2, Str),
    Obj::index("tcpConnectionLocalPort", CONNECTION_ENTRY, 3, G32),
    Obj::index("tcpConnectionRemAddressType", CONNECTION_ENTRY, 4, Int),
    Obj::index("tcpConnectionRemAddress", CONNECTION_ENTRY, 5, Str),
    Obj::index("tcpConnectionRemPort", CONNECTION_ENTRY, 6, G32),
    Obj::ro("tcpConnectionState", CONNECTION_ENTRY, 7, Int),
    Obj::ro("tcpConnectionProcess", CONNECTION_ENTRY, 8, G32),
    Obj::index("tcpListenerLocalAddressType", LISTENER_ENTRY, 1, Int),
    Obj::index("tcpListenerLocalAddress", LISTENER_ENTRY, 2, Str),
    Obj::index("tcpListenerLocalPort", LISTENER_ENTRY, 3, G32),
    Obj::ro("tcpListenerProcess", LISTENER_ENTRY, 4, G32),
];

/// TCP-MIB.
pub struct TcpMib;

impl Module for TcpMib {
    fn name(&self) -> &'static str {
        "TCP-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn capability(&self) -> Option<Capability> {
        Some(Capability {
            id: TCP_MIB,
            descr: "The TCP MIB (RFC 4022)",
        })
    }

    fn fill(&self, snap: &Snapshot, out: &mut Instances) {
        let Some(net) = &snap.network else { return };
        kernel_scalars(out, net, OBJS, TCP, "tcp", "Tcp");
        // Linux's segment counters are 64 bits.
        out.scalar_opt(TCP, 17, net.stat("Tcp.InSegs").map(c64i));
        out.scalar_opt(TCP, 18, net.stat("Tcp.OutSegs").map(c64i));
        let mut listeners = BTreeSet::new();
        for c in &net.tcp {
            if let (SocketAddr::V4(l), SocketAddr::V4(r)) = (c.local, c.remote) {
                let idx = Index::new()
                    .ipv4(*l.ip())
                    .int(u32::from(l.port()))
                    .ipv4(*r.ip())
                    .int(u32::from(r.port()));
                out.row(CONN_ENTRY, idx.arcs())
                    .col(1, Value::Integer(c.state as i32))
                    .col(2, Value::IpAddress(l.ip().octets()))
                    .col(3, Value::Integer(i32::from(l.port())))
                    .col(4, Value::IpAddress(r.ip().octets()))
                    .col(5, Value::Integer(i32::from(r.port())));
            }
            if c.state == TcpState::Listen {
                listener(out, c, &mut listeners);
            } else {
                connection(out, c);
            }
        }
    }
}

fn process(c: &TcpConn) -> Option<Value> {
    c.process.map(Value::Gauge32)
}

fn connection(out: &mut Instances, c: &TcpConn) {
    let idx = Index::new()
        .inet(Some(c.local.ip()))
        .int(u32::from(c.local.port()))
        .inet(Some(c.remote.ip()))
        .int(u32::from(c.remote.port()));
    out.row(CONNECTION_ENTRY, idx.arcs())
        .col(7, Value::Integer(c.state as i32))
        .opt(8, process(c));
}

/// RFC 4022: a listener on every local address has the type
/// `unknown(0)` and an empty address. Linux's IPv4 and IPv6 wildcard
/// listeners on one port make one row.
fn listener(out: &mut Instances, c: &TcpConn, seen: &mut BTreeSet<Vec<u32>>) {
    let ip = c.local.ip();
    let addr = if ip.is_unspecified() { None } else { Some(ip) };
    let idx = Index::new().inet(addr).int(u32::from(c.local.port()));
    if !seen.insert(idx.arcs().to_vec()) {
        return;
    }
    out.row(LISTENER_ENTRY, idx.arcs()).opt(4, process(c));
}
