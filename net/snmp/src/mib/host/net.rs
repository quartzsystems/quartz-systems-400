// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The network group: interfaces, addresses, neighbours, routes,
//! sockets and the protocol counters, as the MIBs number them.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

/// `IANAifType` values QS/400's interfaces have.
pub mod if_type {
    /// `other(1)`.
    pub const OTHER: u32 = 1;
    /// `ethernetCsmacd(6)`.
    pub const ETHERNET: u32 = 6;
    /// `softwareLoopback(24)`.
    pub const LOOPBACK: u32 = 24;
    /// `propVirtual(53)`.
    pub const PROP_VIRTUAL: u32 = 53;
    /// `tunnel(131)`.
    pub const TUNNEL: u32 = 131;
    /// `l2vlan(135)`.
    pub const L2VLAN: u32 = 135;
    /// `ieee8023adLag(161)`: an aggregate (bond).
    pub const LAG: u32 = 161;
    /// `bridge(209)`.
    pub const BRIDGE: u32 = 209;
}

/// `IANAipRouteProtocol` values.
pub mod route_proto {
    /// `other(1)`.
    pub const OTHER: u32 = 1;
    /// `local(2)`: made by the system (a connected network).
    pub const LOCAL: u32 = 2;
    /// `netmgmt(3)`: configured (`ADDTCPRTE`).
    pub const NETMGMT: u32 = 3;
    /// `icmp(4)`: learned from ICMP (redirects, router advertisements).
    pub const ICMP: u32 = 4;
    /// `dhcp(19)`.
    pub const DHCP: u32 = 19;
}

/// `ifOperStatus` (RFC 2863).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IfStatus {
    /// `up(1)`.
    Up = 1,
    /// `down(2)`.
    Down = 2,
    /// `testing(3)`.
    Testing = 3,
    /// `unknown(4)`.
    Unknown = 4,
    /// `dormant(5)`.
    Dormant = 5,
    /// `notPresent(6)`.
    NotPresent = 6,
    /// `lowerLayerDown(7)`.
    LowerLayerDown = 7,
}

/// An interface's counters. `None` where the system does not count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IfCounters {
    /// Bytes received.
    pub in_octets: u64,
    /// Unicast packets received. Linux does not count broadcasts apart,
    /// so this is every packet that was not multicast.
    pub in_ucast: u64,
    /// Multicast packets received.
    pub in_mcast: Option<u64>,
    /// Broadcast packets received.
    pub in_bcast: Option<u64>,
    /// Received packets dropped.
    pub in_discards: u64,
    /// Received packets in error.
    pub in_errors: u64,
    /// Received packets of no protocol the system has.
    pub in_unknown_protos: Option<u64>,
    /// Bytes sent.
    pub out_octets: u64,
    /// Unicast packets sent (every packet sent, as for `in_ucast`).
    pub out_ucast: u64,
    /// Multicast packets sent.
    pub out_mcast: Option<u64>,
    /// Broadcast packets sent.
    pub out_bcast: Option<u64>,
    /// Packets dropped before sending.
    pub out_discards: u64,
    /// Packets that failed to be sent.
    pub out_errors: u64,
}

/// One interface (`ifTable`, `ifXTable`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interface {
    /// `ifIndex`: the kernel's interface index.
    pub index: u32,
    /// `ifName`: the kernel's name (`eth0`).
    pub name: String,
    /// `ifDescr`: the line description over it (`ETHLINE`), `*LOOPBACK`
    /// for the loopback, or the kernel's name when no line names it.
    pub descr: String,
    /// `ifAlias`.
    pub alias: String,
    /// `ifType` ([`if_type`]).
    pub kind: u32,
    /// `ifMtu`.
    pub mtu: u32,
    /// The speed in bits a second, when known.
    pub speed: Option<u64>,
    /// `ifPhysAddress` (empty for none).
    pub mac: Vec<u8>,
    /// `ifAdminStatus` up.
    pub admin_up: bool,
    /// `ifOperStatus`.
    pub oper: IfStatus,
    /// `ifLastChange`: `sysUpTime` at the last change of state; 0 when
    /// before the agent started.
    pub last_change: u32,
    /// The counters.
    pub counters: Option<IfCounters>,
    /// `ifPromiscuousMode`.
    pub promiscuous: bool,
    /// `ifConnectorPresent`.
    pub connector: bool,
    /// The interfaces under this one (a bond's members, a VLAN's parent).
    pub lower: Vec<u32>,
}

/// `IpAddressOriginTC` (RFC 4293).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddrOrigin {
    /// `other(1)`.
    Other = 1,
    /// `manual(2)`: configured (`ADDTCPIFC`).
    Manual = 2,
    /// `dhcp(4)`.
    Dhcp = 4,
    /// `linklayer(5)`: from the link-layer address (SLAAC).
    LinkLayer = 5,
    /// `random(6)`: a temporary address.
    Random = 6,
}

/// `IpAddressStatusTC` (RFC 4293).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddrStatus {
    /// `preferred(1)`.
    Preferred = 1,
    /// `deprecated(2)`.
    Deprecated = 2,
    /// `invalid(3)`.
    Invalid = 3,
    /// `inaccessible(4)`.
    Inaccessible = 4,
    /// `unknown(5)`.
    Unknown = 5,
    /// `tentative(6)`.
    Tentative = 6,
    /// `duplicate(7)`.
    Duplicate = 7,
    /// `optimistic(8)`.
    Optimistic = 8,
}

/// One address of an interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IfAddr {
    /// The interface's index.
    pub index: u32,
    /// The address.
    pub addr: IpAddr,
    /// Its prefix length.
    pub prefix: u8,
    /// The broadcast address (IPv4).
    pub broadcast: Option<Ipv4Addr>,
    /// How it was made.
    pub origin: AddrOrigin,
    /// Its state.
    pub status: AddrStatus,
    /// `sysUpTime` when made, when known.
    pub created: Option<u32>,
    /// `sysUpTime` at its last change, when known.
    pub last_changed: Option<u32>,
}

/// `ipNetToPhysicalState` (RFC 4293), from the kernel's `NUD_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NeighborState {
    /// `reachable(1)`.
    Reachable = 1,
    /// `stale(2)`.
    Stale = 2,
    /// `delay(3)`.
    Delay = 3,
    /// `probe(4)`.
    Probe = 4,
    /// `invalid(5)`.
    Invalid = 5,
    /// `unknown(6)`.
    Unknown = 6,
    /// `incomplete(7)`.
    Incomplete = 7,
}

/// One neighbour (ARP or NDP) entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Neighbor {
    /// The interface's index.
    pub index: u32,
    /// The protocol address.
    pub addr: IpAddr,
    /// The link-layer address, once known.
    pub mac: Option<Vec<u8>>,
    /// Its state.
    pub state: NeighborState,
    /// Configured, not learned.
    pub permanent: bool,
}

/// `inetCidrRouteType` (RFC 4292).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteKind {
    /// `other(1)`.
    Other = 1,
    /// `reject(2)`: unreachable, answered with ICMP.
    Reject = 2,
    /// `local(3)`: a directly connected network.
    Local = 3,
    /// `remote(4)`: through a next hop.
    Remote = 4,
    /// `blackhole(5)`: dropped silently.
    Blackhole = 5,
}

/// One route.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// The destination network.
    pub dest: IpAddr,
    /// Its prefix length.
    pub prefix: u8,
    /// The next hop of a remote route.
    pub next_hop: Option<IpAddr>,
    /// The outgoing interface (0 for none).
    pub if_index: u32,
    /// Its type.
    pub kind: RouteKind,
    /// Who made it ([`route_proto`]).
    pub proto: u32,
    /// Its metric, when it has one.
    pub metric: Option<i32>,
}

/// `tcpConnectionState` (RFC 4022).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TcpState {
    /// `closed(1)`.
    Closed = 1,
    /// `listen(2)`.
    Listen = 2,
    /// `synSent(3)`.
    SynSent = 3,
    /// `synReceived(4)`.
    SynReceived = 4,
    /// `established(5)`.
    Established = 5,
    /// `finWait1(6)`.
    FinWait1 = 6,
    /// `finWait2(7)`.
    FinWait2 = 7,
    /// `closeWait(8)`.
    CloseWait = 8,
    /// `lastAck(9)`.
    LastAck = 9,
    /// `closing(10)`.
    Closing = 10,
    /// `timeWait(11)`.
    TimeWait = 11,
}

/// One TCP socket: a connection, or a listener (`Listen`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TcpConn {
    /// Local address and port.
    pub local: SocketAddr,
    /// Remote address and port (unspecified for a listener).
    pub remote: SocketAddr,
    /// State.
    pub state: TcpState,
    /// The owning process, when known.
    pub process: Option<u32>,
}

/// One UDP endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UdpEndpoint {
    /// Local address and port.
    pub local: SocketAddr,
    /// The remote end of a connected socket.
    pub remote: Option<SocketAddr>,
    /// The owning process, when known.
    pub process: Option<u32>,
}

/// The network as the kernel shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Network {
    /// Interfaces by index.
    pub interfaces: Vec<Interface>,
    /// Their addresses.
    pub addrs: Vec<IfAddr>,
    /// Neighbours.
    pub neighbors: Vec<Neighbor>,
    /// Routes of the main table.
    pub routes: Vec<Route>,
    /// TCP connections and listeners.
    pub tcp: Vec<TcpConn>,
    /// UDP endpoints.
    pub udp: Vec<UdpEndpoint>,
    /// The protocol counters under the kernel's names, which are the
    /// MIBs' without their prefixes: `Ip.InReceives`, `IpExt.InOctets`,
    /// `Icmp.InMsgs`, `IcmpMsg.InType8`, `Tcp.ActiveOpens`,
    /// `Udp.InDatagrams` (`/proc/net/snmp`, `netstat`) and `Ip6InReceives`,
    /// `Icmp6InMsgs`, `Udp6InDatagrams` (`/proc/net/snmp6`). A counter the
    /// kernel does not have is absent.
    pub stats: BTreeMap<String, i64>,
    /// Whether IPv6 forwards (`ipv6IpForwarding`).
    pub ipv6_forwarding: Option<bool>,
    /// The IPv6 hop limit (`ipv6IpDefaultHopLimit`).
    pub ipv6_hop_limit: Option<u32>,
}

impl Network {
    /// A counter by its kernel name.
    #[must_use]
    pub fn stat(&self, key: &str) -> Option<i64> {
        self.stats.get(key).copied()
    }
}
