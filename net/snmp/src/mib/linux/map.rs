// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The kernel's network objects (`netlink`'s) as the MIBs count them.
//! Pure: every function takes what was read.

use std::collections::HashMap;
use std::hash::BuildHasher;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use netlink::procnet::ProcSock;
use netlink::route::consts::{
    IFA_F_DADFAILED, IFA_F_DEPRECATED, IFA_F_OPTIMISTIC, IFA_F_PERMANENT, IFA_F_SECONDARY,
    IFA_F_TENTATIVE, IFF_RUNNING, IFF_UP, NUD_DELAY, NUD_FAILED, NUD_INCOMPLETE, NUD_PERMANENT,
    NUD_PROBE, NUD_REACHABLE, NUD_STALE, RT_TABLE_MAIN, RTN_BLACKHOLE, RTN_UNICAST,
    RTN_UNREACHABLE, RTPROT_BOOT, RTPROT_KERNEL, RTPROT_RA, RTPROT_STATIC,
};
use netlink::route::{Address, Link, OperState};

use super::proc::DevCounters;
use crate::mib::host::{
    AddrOrigin, AddrStatus, IfAddr, IfCounters, IfStatus, Interface, Neighbor, NeighborState,
    Route, RouteKind, TcpConn, TcpState, UdpEndpoint, if_type, route_proto,
};
use crate::mib::index::is_link_local;

/// `ARPHRD_ETHER`.
const ARPHRD_ETHER: u16 = 1;
/// `ARPHRD_LOOPBACK`.
const ARPHRD_LOOPBACK: u16 = 772;
/// `RTN_PROHIBIT`.
const RTN_PROHIBIT: u8 = 8;
/// `RTPROT_REDIRECT`.
const RTPROT_REDIRECT: u8 = 1;
/// `RTPROT_DHCP`.
const RTPROT_DHCP: u8 = 16;
/// TCP/IP configuration's own routes (`tcpcfg`'s `RTPROT_QS400`).
pub const RTPROT_QS400: u8 = 81;

/// What `/sys/class/net/<name>` adds to a link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkFacts {
    /// `speed` in Mb/s, when the driver knows it.
    pub speed_mbps: Option<u64>,
    /// Whether `device` exists: a physical port with a connector.
    pub physical: bool,
    /// `statistics/rx_nohandler`: packets of no protocol the kernel has.
    pub rx_nohandler: Option<u64>,
}

/// `ifDescr`: the line description over the link (`describe` answers
/// it, as communications configuration names lines), `*LOOPBACK` for
/// the loopback (as `CFGTCP` shows it), else the kernel's name.
#[must_use]
pub fn descr(link: &Link, line_name: Option<String>) -> String {
    if link.is_loopback() {
        return "*LOOPBACK".into();
    }
    line_name.unwrap_or_else(|| link.name.clone())
}

/// `ifType` ([`if_type`]).
#[must_use]
pub fn kind(link: &Link) -> u32 {
    match (link.link_type, link.kind.as_deref()) {
        (ARPHRD_LOOPBACK, _) => if_type::LOOPBACK,
        (_, Some("bond")) => if_type::LAG,
        (_, Some("vlan")) => if_type::L2VLAN,
        (_, Some("bridge")) => if_type::BRIDGE,
        (_, Some("tun" | "gre" | "ipip" | "sit" | "wireguard" | "vxlan")) => if_type::TUNNEL,
        (_, Some("dummy" | "veth" | "macvlan")) => if_type::PROP_VIRTUAL,
        (ARPHRD_ETHER, _) => if_type::ETHERNET,
        _ => if_type::OTHER,
    }
}

/// `ifOperStatus`. Linux reports the loopback and some virtual links
/// `unknown` while they carry traffic; up and running is `up` then.
#[must_use]
pub fn oper(link: &Link) -> IfStatus {
    match link.oper {
        Some(OperState::Up) => IfStatus::Up,
        Some(OperState::Down) => IfStatus::Down,
        Some(OperState::LowerLayerDown) => IfStatus::LowerLayerDown,
        Some(OperState::Testing) => IfStatus::Testing,
        Some(OperState::Dormant) => IfStatus::Dormant,
        Some(OperState::NotPresent) => IfStatus::NotPresent,
        Some(OperState::Unknown) | None => {
            if link.flags & (IFF_UP | IFF_RUNNING) == IFF_UP | IFF_RUNNING {
                IfStatus::Up
            } else if link.flags & IFF_UP == 0 {
                IfStatus::Down
            } else {
                IfStatus::Unknown
            }
        }
    }
}

/// One interface from its link, the other links (a bond's members name
/// it their master), `/proc/net/dev` and `/sys`.
#[must_use]
pub fn interface(
    link: &Link,
    all: &[Link],
    dev: Option<&DevCounters>,
    facts: &LinkFacts,
    descr: String,
) -> Interface {
    let mut lower: Vec<u32> = all
        .iter()
        .filter(|l| l.master == Some(link.index))
        .map(|l| l.index)
        .collect();
    if let Some(p) = link.parent {
        lower.push(p);
    }
    lower.sort_unstable();
    Interface {
        index: link.index,
        name: link.name.clone(),
        descr,
        alias: link.alias.clone().unwrap_or_default(),
        kind: kind(link),
        mtu: link.mtu,
        speed: facts.speed_mbps.map(|m| m * 1_000_000),
        mac: link.mac.clone(),
        admin_up: link.is_up(),
        oper: oper(link),
        last_change: 0,
        counters: dev.map(|d| counters(d, facts.rx_nohandler)),
        promiscuous: link.flags & netlink::route::consts::IFF_PROMISC != 0,
        connector: facts.physical,
        lower,
    }
}

/// An interface's counters from `/proc/net/dev`. Linux counts
/// multicasts received apart, nothing else.
#[must_use]
pub fn counters(d: &DevCounters, rx_nohandler: Option<u64>) -> IfCounters {
    IfCounters {
        in_octets: d.rx_bytes,
        in_ucast: d.rx_packets.saturating_sub(d.rx_multicast),
        in_mcast: Some(d.rx_multicast),
        in_bcast: None,
        in_discards: d.rx_drop,
        in_errors: d.rx_errs,
        in_unknown_protos: rx_nohandler,
        out_octets: d.tx_bytes,
        out_ucast: d.tx_packets,
        out_mcast: None,
        out_bcast: None,
        out_discards: d.tx_drop,
        out_errors: d.tx_errs,
    }
}

/// An interface address.
#[must_use]
pub fn address(a: &Address) -> IfAddr {
    let v6 = matches!(a.addr, IpAddr::V6(_));
    let origin = match a.addr {
        IpAddr::V6(x) if is_link_local(x) => AddrOrigin::LinkLayer,
        // IFA_F_TEMPORARY is IFA_F_SECONDARY's bit for IPv6.
        IpAddr::V6(_) if a.flags & IFA_F_SECONDARY != 0 => AddrOrigin::Random,
        _ if a.flags & IFA_F_PERMANENT != 0 => AddrOrigin::Manual,
        _ if v6 => AddrOrigin::LinkLayer,
        _ => AddrOrigin::Dhcp,
    };
    let status = if a.flags & IFA_F_DADFAILED != 0 {
        AddrStatus::Duplicate
    } else if a.flags & IFA_F_TENTATIVE != 0 {
        AddrStatus::Tentative
    } else if a.flags & IFA_F_OPTIMISTIC != 0 {
        AddrStatus::Optimistic
    } else if a.flags & IFA_F_DEPRECATED != 0 {
        AddrStatus::Deprecated
    } else {
        AddrStatus::Preferred
    };
    IfAddr {
        index: a.index,
        addr: a.addr,
        prefix: a.prefix,
        broadcast: a.broadcast,
        origin,
        status,
        created: None,
        last_changed: None,
    }
}

/// A route of the main table; `None` for others and for the kinds the
/// route tables do not show (local, broadcast, multicast).
#[must_use]
pub fn route(r: &netlink::route::Route) -> Option<Route> {
    if r.table != RT_TABLE_MAIN {
        return None;
    }
    let kind = match (r.kind, r.gateway) {
        (RTN_UNICAST, Some(_)) => RouteKind::Remote,
        (RTN_UNICAST, None) => RouteKind::Local,
        (RTN_BLACKHOLE, _) => RouteKind::Blackhole,
        (RTN_UNREACHABLE | RTN_PROHIBIT, _) => RouteKind::Reject,
        _ => return None,
    };
    let proto = match r.protocol {
        RTPROT_KERNEL => route_proto::LOCAL,
        RTPROT_BOOT | RTPROT_STATIC | RTPROT_QS400 => route_proto::NETMGMT,
        RTPROT_REDIRECT | RTPROT_RA => route_proto::ICMP,
        RTPROT_DHCP => route_proto::DHCP,
        _ => route_proto::OTHER,
    };
    let dest = r.dst.unwrap_or(match r.family {
        netlink::Family::V4 => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        netlink::Family::V6 => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    });
    Some(Route {
        dest,
        prefix: r.dst_len,
        next_hop: r.gateway,
        if_index: r.oif.unwrap_or(0),
        kind,
        proto,
        metric: r.metric.and_then(|m| i32::try_from(m).ok()),
    })
}

/// A neighbour cache entry.
#[must_use]
pub fn neighbor(n: &netlink::route::Neighbor) -> Neighbor {
    let s = n.state;
    let state = if s & NUD_REACHABLE != 0 {
        NeighborState::Reachable
    } else if s & NUD_STALE != 0 {
        NeighborState::Stale
    } else if s & NUD_DELAY != 0 {
        NeighborState::Delay
    } else if s & NUD_PROBE != 0 {
        NeighborState::Probe
    } else if s & NUD_FAILED != 0 {
        NeighborState::Invalid
    } else if s & NUD_INCOMPLETE != 0 {
        NeighborState::Incomplete
    } else {
        // Permanent and no-ARP entries: the kernel does not probe them.
        NeighborState::Unknown
    };
    Neighbor {
        index: n.index,
        addr: n.addr,
        mac: n.lladdr.clone(),
        state,
        permanent: s & NUD_PERMANENT != 0,
    }
}

/// Linux's `TCP_*` state as TCP-MIB numbers it.
#[must_use]
pub fn tcp_state(s: u8) -> TcpState {
    match s {
        1 => TcpState::Established,
        2 => TcpState::SynSent,
        3 | 12 => TcpState::SynReceived,
        4 => TcpState::FinWait1,
        5 => TcpState::FinWait2,
        6 => TcpState::TimeWait,
        8 => TcpState::CloseWait,
        9 => TcpState::LastAck,
        10 => TcpState::Listen,
        11 => TcpState::Closing,
        _ => TcpState::Closed,
    }
}

/// An IPv4-mapped IPv6 address as the IPv4 address it is.
#[must_use]
pub fn unmap(a: SocketAddr) -> SocketAddr {
    match a {
        SocketAddr::V6(v) => match v.ip().to_ipv4_mapped() {
            Some(x) => SocketAddr::new(IpAddr::V4(x), v.port()),
            None => a,
        },
        SocketAddr::V4(_) => a,
    }
}

/// A TCP socket; `owners` maps socket inodes to processes.
#[must_use]
pub fn tcp<S: BuildHasher>(s: &ProcSock, owners: &HashMap<u64, u32, S>) -> TcpConn {
    TcpConn {
        local: unmap(s.local),
        remote: unmap(s.remote),
        state: tcp_state(s.state),
        process: owners.get(&s.inode).copied(),
    }
}

/// A UDP socket: connected when the remote end is set.
#[must_use]
pub fn udp<S: BuildHasher>(s: &ProcSock, owners: &HashMap<u64, u32, S>) -> UdpEndpoint {
    let remote = unmap(s.remote);
    UdpEndpoint {
        local: unmap(s.local),
        remote: (!remote.ip().is_unspecified() || remote.port() != 0).then_some(remote),
        process: owners.get(&s.inode).copied(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use netlink::Family;
    use netlink::route::consts::{IFF_LOOPBACK, RT_TABLE_LOCAL, RTN_LOCAL};

    fn link(index: u32, name: &str) -> Link {
        Link {
            index,
            name: name.into(),
            link_type: ARPHRD_ETHER,
            flags: IFF_UP | IFF_RUNNING,
            mtu: 1500,
            mac: vec![2, 0, 0, 0, 0, 1],
            perm_mac: Vec::new(),
            master: None,
            parent: None,
            oper: Some(OperState::Up),
            carrier: Some(true),
            kind: None,
            slave_kind: None,
            vlan_id: None,
            bond_mode: None,
            alias: None,
            stats: None,
        }
    }

    #[test]
    fn links() {
        let mut lo = link(1, "lo");
        lo.link_type = ARPHRD_LOOPBACK;
        lo.flags |= IFF_LOOPBACK;
        lo.oper = Some(OperState::Unknown);
        let mut bond = link(3, "bond0");
        bond.kind = Some("bond".into());
        let mut eth = link(2, "eth0");
        eth.master = Some(3);
        let all = vec![lo.clone(), eth.clone(), bond.clone()];
        assert_eq!(descr(&lo, Some("X".into())), "*LOOPBACK");
        assert_eq!(descr(&eth, Some("ETHLINE".into())), "ETHLINE");
        assert_eq!(descr(&eth, None), "eth0");
        assert_eq!(oper(&lo), IfStatus::Up);
        let facts = LinkFacts {
            speed_mbps: Some(1000),
            physical: true,
            rx_nohandler: Some(4),
        };
        let dev = DevCounters {
            name: "bond0".into(),
            rx_packets: 100,
            rx_multicast: 10,
            ..DevCounters::default()
        };
        let i = interface(&bond, &all, Some(&dev), &facts, "BONDLINE".into());
        assert_eq!(i.kind, if_type::LAG);
        assert_eq!(i.lower, vec![2]);
        assert_eq!(i.speed, Some(1_000_000_000));
        let c = i.counters.unwrap();
        assert_eq!(
            (c.in_ucast, c.in_mcast, c.in_unknown_protos),
            (90, Some(10), Some(4))
        );
        assert_eq!(kind(&lo), if_type::LOOPBACK);
        assert_eq!(kind(&eth), if_type::ETHERNET);
    }

    #[test]
    fn routes_and_addresses() {
        let mut r = netlink::route::Route::new(Family::V4, None, 0, RTPROT_QS400);
        r.gateway = Some("10.0.2.2".parse().unwrap());
        r.oif = Some(2);
        let m = route(&r).unwrap();
        assert_eq!(m.dest.to_string(), "0.0.0.0");
        assert_eq!((m.kind, m.proto), (RouteKind::Remote, route_proto::NETMGMT));
        let mut k = netlink::route::Route::new(
            Family::V4,
            Some("10.0.2.0".parse().unwrap()),
            24,
            RTPROT_KERNEL,
        );
        k.oif = Some(2);
        assert_eq!(route(&k).unwrap().kind, RouteKind::Local);
        k.table = RT_TABLE_LOCAL;
        k.kind = RTN_LOCAL;
        assert!(route(&k).is_none());

        let mut a = Address::new(2, "10.0.2.15".parse().unwrap(), 24);
        a.flags = IFA_F_PERMANENT;
        assert_eq!(address(&a).origin, AddrOrigin::Manual);
        a.flags = 0;
        assert_eq!(address(&a).origin, AddrOrigin::Dhcp);
        let mut ll = Address::new(2, "fe80::1".parse().unwrap(), 64);
        ll.flags = IFA_F_PERMANENT | IFA_F_TENTATIVE;
        let ll = address(&ll);
        assert_eq!(
            (ll.origin, ll.status),
            (AddrOrigin::LinkLayer, AddrStatus::Tentative)
        );
    }

    #[test]
    fn sockets() {
        let owners = HashMap::from([(77u64, 410u32)]);
        let s = ProcSock {
            local: "[::ffff:10.0.2.15]:23".parse().unwrap(),
            remote: "[::ffff:10.0.2.2]:5000".parse().unwrap(),
            state: 1,
            tx_queue: 0,
            rx_queue: 0,
            uid: 0,
            inode: 77,
        };
        let t = tcp(&s, &owners);
        assert_eq!(t.local.to_string(), "10.0.2.15:23");
        assert_eq!((t.state, t.process), (TcpState::Established, Some(410)));
        let u = ProcSock {
            local: "0.0.0.0:161".parse().unwrap(),
            remote: "0.0.0.0:0".parse().unwrap(),
            state: 7,
            inode: 1,
            ..s
        };
        assert_eq!(udp(&u, &owners).remote, None);
        assert_eq!(tcp_state(12), TcpState::SynReceived);
        assert_eq!(tcp_state(10), TcpState::Listen);
    }
}
