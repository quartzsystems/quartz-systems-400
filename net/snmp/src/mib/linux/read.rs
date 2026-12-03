// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The readers: the kernel's network through netlink and `/proc`, and
//! the memory, processor and uptime files the subagent adds to what the
//! storage service tells it.

use std::fs;
use std::path::Path;

use netlink::procnet::{self, Table};
use netlink::route::Rtnl;

use super::ReadError;
use super::map::{self, LinkFacts};
use super::proc::{self, CpuTimes, DevCounters};
use crate::mib::host::Network;

fn read(path: impl AsRef<Path>) -> Result<String, ReadError> {
    let path = path.as_ref();
    fs::read_to_string(path).map_err(|e| ReadError::File(path.display().to_string(), e))
}

fn sys_u64(name: &str, file: &str) -> Option<u64> {
    let t = fs::read_to_string(format!("/sys/class/net/{name}/{file}")).ok()?;
    // `speed` is -1 when the driver does not know it.
    t.trim()
        .parse::<i64>()
        .ok()
        .and_then(|v| u64::try_from(v).ok())
}

fn facts(name: &str) -> LinkFacts {
    LinkFacts {
        speed_mbps: sys_u64(name, "speed").filter(|&s| s > 0),
        physical: Path::new(&format!("/sys/class/net/{name}/device")).exists(),
        rx_nohandler: sys_u64(name, "statistics/rx_nohandler"),
    }
}

/// The network as the kernel shows it. `line` names the line
/// description over a kernel link (`ifDescr`), when one does.
///
/// # Errors
/// [`ReadError`] when netlink or a `/proc/net` file cannot be read.
pub fn network(line: &dyn Fn(&str) -> Option<String>) -> Result<Network, ReadError> {
    let mut rtnl = Rtnl::open()?;
    let links = rtnl.links()?;
    let devs: Vec<DevCounters> = proc::dev(&read("/proc/net/dev")?);
    let interfaces = links
        .iter()
        .map(|l| {
            let dev = devs.iter().find(|d| d.name == l.name);
            map::interface(
                l,
                &links,
                dev,
                &facts(&l.name),
                map::descr(l, line(&l.name)),
            )
        })
        .collect();
    let addrs = rtnl.addresses(None)?.iter().map(map::address).collect();
    let routes = rtnl.routes(None)?.iter().filter_map(map::route).collect();
    let neighbors = rtnl.neighbors(None)?.iter().map(map::neighbor).collect();
    let owners = procnet::socket_owners();
    let mut tcp = Vec::new();
    for t in [Table::Tcp, Table::Tcp6] {
        tcp.extend(
            procnet::read(t)
                .unwrap_or_default()
                .iter()
                .map(|s| map::tcp(s, &owners)),
        );
    }
    let mut udp = Vec::new();
    for t in [Table::Udp, Table::Udp6] {
        udp.extend(
            procnet::read(t)
                .unwrap_or_default()
                .iter()
                .map(|s| map::udp(s, &owners)),
        );
    }
    let mut stats = proc::pairs(&read("/proc/net/snmp")?);
    stats.extend(proc::pairs(
        &fs::read_to_string("/proc/net/netstat").unwrap_or_default(),
    ));
    let v6 = fs::read_to_string("/proc/net/snmp6").unwrap_or_default();
    stats.extend(proc::snmp6(&v6));
    let flag = |p: &str| {
        fs::read_to_string(p)
            .ok()
            .and_then(|t| t.trim().parse::<u32>().ok())
    };
    Ok(Network {
        interfaces,
        addrs,
        neighbors,
        routes,
        tcp,
        udp,
        stats,
        ipv6_forwarding: flag("/proc/sys/net/ipv6/conf/all/forwarding").map(|v| v != 0),
        ipv6_hop_limit: flag("/proc/sys/net/ipv6/conf/default/hop_limit"),
    })
}

/// Main storage in KiB (`MemTotal`).
///
/// # Errors
/// [`ReadError`] when `/proc/meminfo` cannot be read or lacks it.
pub fn memory_kb() -> Result<u64, ReadError> {
    proc::meminfo(&read("/proc/meminfo")?)
        .get("MemTotal")
        .copied()
        .ok_or(ReadError::Missing("MemTotal"))
}

/// Each processor's times now; [`proc::load`] of two samples is its
/// `hrProcessorLoad`.
///
/// # Errors
/// [`ReadError`] when `/proc/stat` cannot be read.
pub fn cpu_times() -> Result<Vec<CpuTimes>, ReadError> {
    Ok(proc::stat(&read("/proc/stat")?))
}

/// The time since the kernel started, in hundredths of a second.
///
/// # Errors
/// [`ReadError`] when `/proc/uptime` cannot be read.
pub fn uptime() -> Result<u32, ReadError> {
    proc::uptime(&read("/proc/uptime")?).ok_or(ReadError::Missing("uptime"))
}
