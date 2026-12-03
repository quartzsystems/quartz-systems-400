// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A host in memory: the tests' fixture, a small QS/400 system with one
//! Ethernet line, two disk units mirrored, a few jobs and products.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use super::{
    AddrOrigin, AddrStatus, Asp, AspKind, Device, DeviceDetail, DeviceKind, DeviceStatus,
    DiskMedia, DiskStatus, DiskUnit, Entity, EntityClass, Host, IfAddr, IfCounters, IfStatus,
    Installed, Interface, IplMode, Neighbor, NeighborState, Network, PrinterStatus, Protection,
    Qs400, Resources, Route, RouteKind, Snapshot, StorageArea, StorageKind, SwKind, SwRun,
    SwStatus, System, TcpConn, TcpState, UdpEndpoint, date_and_time, if_type, route_proto,
};
use crate::mib::AGENT_OID;
use crate::oid::Oid;

/// A host whose every group is a value.
#[derive(Clone, Debug, Default)]
pub struct MemHost {
    /// What it answers.
    pub snap: Snapshot,
}

impl Host for MemHost {
    fn system(&self) -> Option<System> {
        self.snap.system.clone()
    }

    fn network(&self) -> Option<Network> {
        self.snap.network.clone()
    }

    fn resources(&self) -> Option<super::Resources> {
        self.snap.resources.clone()
    }

    fn entities(&self) -> Option<Vec<Entity>> {
        self.snap.entities.clone()
    }

    fn qs400(&self) -> Option<Qs400> {
        self.snap.qs400.clone()
    }

    fn snapshot(&self) -> Snapshot {
        self.snap.clone()
    }
}

impl MemHost {
    /// The sample system.
    #[must_use]
    pub fn sample() -> Self {
        Self {
            snap: Snapshot {
                system: Some(system()),
                network: Some(network()),
                resources: Some(resources()),
                entities: Some(entities()),
                qs400: Some(qs400()),
            },
        }
    }
}

fn system() -> System {
    System {
        descr: "QS/400 V1R2M0 Quartz Systems".into(),
        object_id: Oid::from_slice(AGENT_OID),
        contact: "Operations, extension 4400".into(),
        name: "qs400.example.com".into(),
        location: "Machine room, rack 2".into(),
        services: 72,
        auth_traps: true,
    }
}

fn ip(s: &str) -> IpAddr {
    s.parse().expect("a sample address")
}

fn sock(s: &str) -> SocketAddr {
    s.parse().expect("a sample socket address")
}

fn network() -> Network {
    let lo = Interface {
        index: 1,
        name: "lo".into(),
        descr: "*LOOPBACK".into(),
        alias: String::new(),
        kind: if_type::LOOPBACK,
        mtu: 65536,
        speed: Some(10_000_000),
        mac: Vec::new(),
        admin_up: true,
        oper: IfStatus::Up,
        last_change: 0,
        counters: Some(IfCounters {
            in_octets: 1_234_567,
            in_ucast: 8_910,
            out_octets: 1_234_567,
            out_ucast: 8_910,
            ..IfCounters::default()
        }),
        promiscuous: false,
        connector: false,
        lower: Vec::new(),
    };
    let eth = Interface {
        index: 2,
        name: "eth0".into(),
        descr: "ETHLINE".into(),
        alias: "Main line".into(),
        kind: if_type::ETHERNET,
        mtu: 1500,
        speed: Some(10_000_000_000),
        mac: vec![0x52, 0x54, 0x00, 0x12, 0x34, 0x56],
        admin_up: true,
        oper: IfStatus::Up,
        last_change: 1_250,
        counters: Some(IfCounters {
            in_octets: 6_000_000_000,
            in_ucast: 4_100_000,
            in_mcast: Some(3_200),
            in_bcast: None,
            in_discards: 12,
            in_errors: 0,
            in_unknown_protos: Some(5),
            out_octets: 9_876_543_210,
            out_ucast: 5_200_000,
            out_mcast: None,
            out_bcast: None,
            out_discards: 0,
            out_errors: 1,
        }),
        promiscuous: false,
        connector: true,
        lower: Vec::new(),
    };
    let addr = |index, a: &str, prefix, origin, bcast: Option<&str>| IfAddr {
        index,
        addr: ip(a),
        prefix,
        broadcast: bcast.map(|b| b.parse().expect("a sample broadcast")),
        origin,
        status: AddrStatus::Preferred,
        created: None,
        last_changed: None,
    };
    let addrs = vec![
        addr(1, "127.0.0.1", 8, AddrOrigin::Manual, None),
        addr(1, "::1", 128, AddrOrigin::Manual, None),
        addr(2, "10.0.2.15", 24, AddrOrigin::Manual, Some("10.0.2.255")),
        addr(2, "fd00::15", 64, AddrOrigin::Manual, None),
        addr(
            2,
            "fe80::5054:ff:fe12:3456",
            64,
            AddrOrigin::LinkLayer,
            None,
        ),
    ];
    let neighbors = vec![
        Neighbor {
            index: 2,
            addr: ip("10.0.2.2"),
            mac: Some(vec![0x52, 0x55, 0x0a, 0x00, 0x02, 0x02]),
            state: NeighborState::Reachable,
            permanent: false,
        },
        Neighbor {
            index: 2,
            addr: ip("10.0.2.3"),
            mac: None,
            state: NeighborState::Incomplete,
            permanent: false,
        },
        Neighbor {
            index: 2,
            addr: ip("fe80::2"),
            mac: Some(vec![0x52, 0x56, 0x00, 0x00, 0x00, 0x02]),
            state: NeighborState::Stale,
            permanent: false,
        },
    ];
    let route = |dest: &str, prefix, hop: Option<&str>, if_index, kind, proto, metric| Route {
        dest: ip(dest),
        prefix,
        next_hop: hop.map(ip),
        if_index,
        kind,
        proto,
        metric,
    };
    let routes = vec![
        route(
            "0.0.0.0",
            0,
            Some("10.0.2.2"),
            2,
            RouteKind::Remote,
            route_proto::NETMGMT,
            Some(0),
        ),
        route(
            "10.0.2.0",
            24,
            None,
            2,
            RouteKind::Local,
            route_proto::LOCAL,
            Some(0),
        ),
        route(
            "192.168.50.0",
            24,
            Some("10.0.2.254"),
            2,
            RouteKind::Remote,
            route_proto::NETMGMT,
            Some(5),
        ),
        route(
            "::",
            0,
            Some("fe80::2"),
            2,
            RouteKind::Remote,
            route_proto::ICMP,
            Some(1024),
        ),
        route(
            "fd00::",
            64,
            None,
            2,
            RouteKind::Local,
            route_proto::LOCAL,
            Some(256),
        ),
    ];
    let tcp = vec![
        TcpConn {
            local: sock("0.0.0.0:23"),
            remote: sock("0.0.0.0:0"),
            state: TcpState::Listen,
            process: Some(301),
        },
        TcpConn {
            local: sock("[::]:2001"),
            remote: sock("[::]:0"),
            state: TcpState::Listen,
            process: Some(305),
        },
        TcpConn {
            local: sock("10.0.2.15:23"),
            remote: sock("10.0.2.2:50123"),
            state: TcpState::Established,
            process: Some(301),
        },
        TcpConn {
            local: sock("[fd00::15]:2001"),
            remote: sock("[fd00::99]:41000"),
            state: TcpState::TimeWait,
            process: None,
        },
    ];
    let udp = vec![
        UdpEndpoint {
            local: sock("0.0.0.0:161"),
            remote: None,
            process: Some(410),
        },
        UdpEndpoint {
            local: sock("[::]:161"),
            remote: None,
            process: Some(410),
        },
        UdpEndpoint {
            local: SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 2, 15)), 40000),
            remote: Some(sock("10.0.2.3:123")),
            process: None,
        },
    ];
    let stats = [
        ("Ip.Forwarding", 2),
        ("Ip.DefaultTTL", 64),
        ("Ip.InReceives", 4_100_212),
        ("Ip.InHdrErrors", 0),
        ("Ip.InAddrErrors", 3),
        ("Ip.ForwDatagrams", 0),
        ("Ip.InUnknownProtos", 0),
        ("Ip.InDiscards", 0),
        ("Ip.InDelivers", 4_100_100),
        ("Ip.OutRequests", 5_200_321),
        ("Ip.OutDiscards", 2),
        ("Ip.OutNoRoutes", 7),
        ("Ip.ReasmTimeout", 30),
        ("Ip.ReasmReqds", 0),
        ("Ip.ReasmOKs", 0),
        ("Ip.ReasmFails", 0),
        ("Ip.FragOKs", 0),
        ("Ip.FragFails", 0),
        ("Ip.FragCreates", 0),
        ("IpExt.InNoRoutes", 1),
        ("IpExt.InTruncatedPkts", 0),
        ("IpExt.InMcastPkts", 400),
        ("IpExt.OutMcastPkts", 20),
        ("IpExt.InBcastPkts", 900),
        ("IpExt.OutBcastPkts", 3),
        ("IpExt.InOctets", 6_000_000_000),
        ("IpExt.OutOctets", 9_876_000_000),
        ("IpExt.InMcastOctets", 32_000),
        ("IpExt.OutMcastOctets", 1_600),
        ("Icmp.InMsgs", 40),
        ("Icmp.InErrors", 1),
        ("Icmp.InDestUnreachs", 10),
        ("Icmp.InEchos", 25),
        ("Icmp.InEchoReps", 5),
        ("Icmp.OutMsgs", 35),
        ("Icmp.OutErrors", 0),
        ("Icmp.OutDestUnreachs", 5),
        ("Icmp.OutEchos", 5),
        ("Icmp.OutEchoReps", 25),
        ("IcmpMsg.InType0", 5),
        ("IcmpMsg.InType3", 10),
        ("IcmpMsg.InType8", 25),
        ("IcmpMsg.OutType0", 25),
        ("IcmpMsg.OutType3", 5),
        ("IcmpMsg.OutType8", 5),
        ("Tcp.RtoAlgorithm", 1),
        ("Tcp.RtoMin", 200),
        ("Tcp.RtoMax", 120_000),
        ("Tcp.MaxConn", -1),
        ("Tcp.ActiveOpens", 120),
        ("Tcp.PassiveOpens", 340),
        ("Tcp.AttemptFails", 4),
        ("Tcp.EstabResets", 9),
        ("Tcp.CurrEstab", 1),
        ("Tcp.InSegs", 5_000_000_000),
        ("Tcp.OutSegs", 4_000_000),
        ("Tcp.RetransSegs", 120),
        ("Tcp.InErrs", 0),
        ("Tcp.OutRsts", 15),
        ("Udp.InDatagrams", 20_000),
        ("Udp.NoPorts", 12),
        ("Udp.InErrors", 0),
        ("Udp.OutDatagrams", 19_000),
        ("Ip6InReceives", 3_000),
        ("Ip6InHdrErrors", 0),
        ("Ip6InNoRoutes", 0),
        ("Ip6InAddrErrors", 0),
        ("Ip6InUnknownProtos", 0),
        ("Ip6InTruncatedPkts", 0),
        ("Ip6InDiscards", 0),
        ("Ip6InDelivers", 2_990),
        ("Ip6OutForwDatagrams", 0),
        ("Ip6OutRequests", 2_800),
        ("Ip6OutDiscards", 0),
        ("Ip6OutNoRoutes", 0),
        ("Ip6ReasmReqds", 0),
        ("Ip6ReasmOKs", 0),
        ("Ip6ReasmFails", 0),
        ("Ip6FragOKs", 0),
        ("Ip6FragFails", 0),
        ("Ip6FragCreates", 0),
        ("Ip6InMcastPkts", 150),
        ("Ip6OutMcastPkts", 40),
        ("Ip6InOctets", 400_000),
        ("Ip6OutOctets", 380_000),
        ("Ip6InMcastOctets", 12_000),
        ("Ip6OutMcastOctets", 3_000),
        ("Icmp6InMsgs", 60),
        ("Icmp6InErrors", 0),
        ("Icmp6OutMsgs", 55),
        ("Icmp6OutErrors", 0),
        ("Icmp6InType135", 20),
        ("Icmp6InType136", 18),
        ("Icmp6OutType135", 19),
        ("Icmp6OutType136", 20),
        ("Udp6InDatagrams", 30),
        ("Udp6NoPorts", 0),
        ("Udp6InErrors", 0),
        ("Udp6OutDatagrams", 30),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    Network {
        interfaces: vec![lo, eth],
        addrs,
        neighbors,
        routes,
        tcp,
        udp,
        stats,
        ipv6_forwarding: Some(false),
        ipv6_hop_limit: Some(64),
    }
}

fn resources() -> Resources {
    const GIB: u64 = 1 << 30;
    let storage = vec![
        StorageArea {
            index: 1,
            kind: StorageKind::Ram,
            descr: "Main storage".into(),
            unit: 4096,
            size: 8 * GIB,
            used: 5 * GIB,
            failures: None,
        },
        StorageArea {
            index: 2,
            kind: StorageKind::FixedDisk,
            descr: "ASP 1".into(),
            unit: 4096,
            size: 280 * GIB,
            used: 110 * GIB,
            failures: Some(0),
        },
        StorageArea {
            index: 3,
            kind: StorageKind::FixedDisk,
            descr: "/".into(),
            unit: 4096,
            size: 64 * GIB,
            used: 9 * GIB,
            failures: None,
        },
    ];
    let dev = |index, kind, descr: &str, status, detail| Device {
        index,
        kind,
        descr: descr.into(),
        status,
        errors: Some(0),
        detail,
    };
    let devices = vec![
        dev(
            1,
            DeviceKind::Processor,
            "PROC0 Processor",
            DeviceStatus::Running,
            DeviceDetail::Processor { load: Some(7) },
        ),
        dev(
            2,
            DeviceKind::Processor,
            "PROC1 Processor",
            DeviceStatus::Running,
            DeviceDetail::Processor { load: Some(3) },
        ),
        dev(
            3,
            DeviceKind::Network,
            "CMN01 Ethernet port",
            DeviceStatus::Running,
            DeviceDetail::Network { if_index: 2 },
        ),
        dev(
            4,
            DeviceKind::DiskStorage,
            "DD001 Disk unit",
            DeviceStatus::Running,
            DeviceDetail::Disk {
                read_only: false,
                media: DiskMedia::HardDisk,
                removable: false,
                capacity_kb: 146_800_640,
            },
        ),
        dev(
            5,
            DeviceKind::DiskStorage,
            "DD002 Disk unit",
            DeviceStatus::Warning,
            DeviceDetail::Disk {
                read_only: false,
                media: DiskMedia::HardDisk,
                removable: false,
                capacity_kb: 146_800_640,
            },
        ),
        dev(
            6,
            DeviceKind::Printer,
            "PRT01 Network printer",
            DeviceStatus::Running,
            DeviceDetail::Printer {
                status: PrinterStatus::Idle,
                errors: vec![0],
            },
        ),
        dev(
            7,
            DeviceKind::Tape,
            "TAP01 Tape drive",
            DeviceStatus::Down,
            DeviceDetail::None,
        ),
    ];
    let job = |index, name: &str, path: &str, kind, status, cpu, mem| SwRun {
        index,
        name: name.into(),
        path: path.into(),
        parameters: String::new(),
        kind,
        status,
        cpu_centis: cpu,
        mem_kb: mem,
    };
    let jobs = vec![
        job(
            1,
            "000001/QSYS/SCPF",
            "QSYS/QWCSCPF",
            SwKind::OperatingSystem,
            SwStatus::NotRunnable,
            1_520,
            40_960,
        ),
        job(
            2,
            "000002/QSYS/QSYSARB",
            "QSYS/QWCARB",
            SwKind::OperatingSystem,
            SwStatus::NotRunnable,
            830,
            12_288,
        ),
        job(
            301,
            "000301/QTCP/QTVTELNET",
            "QSYS/QTVTELNET",
            SwKind::Application,
            SwStatus::NotRunnable,
            44,
            8_192,
        ),
        job(
            410,
            "000410/QTCP/QTMSNMP",
            "QSYS/QTOSMAIN",
            SwKind::Application,
            SwStatus::Running,
            12,
            6_144,
        ),
        job(
            512,
            "000512/QSECOFR/QPADEV0001",
            "QSYS/QCMD",
            SwKind::Application,
            SwStatus::Runnable,
            3,
            4_096,
        ),
    ];
    let date = Some(date_and_time((2026, 12, 3), (10, 30, 0, 0), 0));
    let inst = |index, name: &str, product: &str, ptf: Option<&str>, kind| Installed {
        index,
        name: name.into(),
        kind,
        date: date.clone(),
        product: product.into(),
        release: "V1R2M0".into(),
        ptf: ptf.map(str::to_string),
    };
    let installed = vec![
        inst(
            1,
            "QS00SS1 V1R2M0 *BASE QS/400",
            "QS00SS1",
            None,
            SwKind::OperatingSystem,
        ),
        inst(
            2,
            "QS00WDS V1R2M0 *BASE Development tools",
            "QS00WDS",
            None,
            SwKind::Application,
        ),
        inst(
            3,
            "QS00005 PTF for QS00SS1 V1R2M0",
            "QS00SS1",
            Some("QS00005"),
            SwKind::OperatingSystem,
        ),
        inst(
            4,
            "QS00006 PTF for QS00SS1 V1R2M0",
            "QS00SS1",
            Some("QS00006"),
            SwKind::OperatingSystem,
        ),
    ];
    Resources {
        uptime: 8_640_000,
        date: Some(date_and_time((2026, 12, 3), (14, 5, 9, 0), 0)),
        load_device: Some(4),
        load_parameters: Some("A N".into()),
        users: 1,
        processes: 5,
        max_processes: 0,
        memory_kb: 8 * 1024 * 1024,
        storage,
        devices,
        jobs,
        installed_change: 0,
        installed_read: 100,
        installed,
    }
}

fn entities() -> Vec<Entity> {
    let ent = |index,
               descr: &str,
               contained_in,
               class,
               rel_pos,
               name: &str,
               model: &str,
               serial: &str,
               fru| Entity {
        index,
        descr: descr.into(),
        contained_in,
        class,
        rel_pos,
        name: name.into(),
        hw_rev: String::new(),
        fw_rev: String::new(),
        sw_rev: String::new(),
        serial: serial.into(),
        mfg: String::new(),
        model: model.into(),
        fru,
    };
    vec![
        ent(
            1,
            "System unit",
            0,
            EntityClass::Chassis,
            -1,
            "CEC01",
            "9406-QS4",
            "10ABCDE",
            false,
        ),
        ent(
            2,
            "Processor",
            1,
            EntityClass::Cpu,
            1,
            "PROC0",
            "",
            "",
            false,
        ),
        ent(
            3,
            "Processor",
            1,
            EntityClass::Cpu,
            2,
            "PROC1",
            "",
            "",
            false,
        ),
        ent(
            4,
            "Storage adapter",
            1,
            EntityClass::Module,
            3,
            "DC01",
            "virtio-scsi",
            "",
            true,
        ),
        ent(
            5,
            "Disk unit",
            4,
            EntityClass::StorageDrive,
            1,
            "DD001",
            "6B22-050",
            "21-0001",
            true,
        ),
        ent(
            6,
            "Disk unit",
            4,
            EntityClass::StorageDrive,
            2,
            "DD002",
            "6B22-050",
            "21-0002",
            true,
        ),
        ent(
            7,
            "Ethernet port",
            1,
            EntityClass::Port,
            4,
            "CMN01",
            "virtio-net",
            "",
            true,
        ),
    ]
}

fn qs400() -> Qs400 {
    let unit = |index, resource: &str, serial: &str, status| DiskUnit {
        index,
        number: 1,
        asp: 1,
        resource: resource.into(),
        kind: "6B22-050".into(),
        serial: serial.into(),
        capacity_mb: 143_360,
        used_mb: 56_320,
        protection: Protection::Mirrored,
        status,
    };
    Qs400 {
        release: "V1R2M0".into(),
        ptf_level: Some("QS00006".into()),
        ipl_source: 'A',
        ipl_mode: IplMode::Normal,
        last_src: Some("A900 2000".into()),
        serial: "10ABCDE".into(),
        model: "QS4".into(),
        sysname: "QS400SYS".into(),
        asps: vec![Asp {
            number: 1,
            kind: AspKind::System,
            capacity_mb: 143_360,
            used_mb: 56_320,
            threshold: 90,
            units: 2,
            protection: Protection::Mirrored,
        }],
        units: vec![
            unit(1, "DD001", "21-0001", DiskStatus::Operational),
            unit(2, "DD002", "21-0002", DiskStatus::Resuming),
        ],
    }
}
