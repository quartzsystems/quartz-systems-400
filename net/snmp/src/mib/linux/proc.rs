// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Parsers of the `/proc` files the MIB modules read. Pure: they take
//! the files' text, so they run anywhere.

use std::collections::BTreeMap;

/// `/proc/net/snmp` and `/proc/net/netstat`: pairs of lines, names then
/// values, under a prefix. The counters keyed `Prefix.Name`
/// (`Ip.InReceives`, `IpExt.InOctets`).
#[must_use]
pub fn pairs(text: &str) -> BTreeMap<String, i64> {
    let mut out = BTreeMap::new();
    let mut lines = text.lines();
    while let (Some(names), Some(values)) = (lines.next(), lines.next()) {
        let (Some((p, names)), Some((q, values))) = (names.split_once(':'), values.split_once(':'))
        else {
            break;
        };
        if p != q {
            break;
        }
        for (n, v) in names.split_whitespace().zip(values.split_whitespace()) {
            if let Ok(v) = v.parse::<i64>() {
                out.insert(format!("{p}.{n}"), v);
            } else if let Ok(v) = v.parse::<u64>() {
                // Past i64: a counter this large has wrapped for every
                // MIB's purpose; keep its low 63 bits.
                out.insert(
                    format!("{p}.{n}"),
                    i64::try_from(v & 0x7fff_ffff_ffff_ffff).unwrap_or(i64::MAX),
                );
            }
        }
    }
    out
}

/// `/proc/net/snmp6`: a name and a value a line, keyed as written
/// (`Ip6InReceives`, `Icmp6InType135`).
#[must_use]
pub fn snmp6(text: &str) -> BTreeMap<String, i64> {
    text.lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let (k, v) = (w.next()?, w.next()?);
            Some((k.to_string(), v.parse().ok()?))
        })
        .collect()
}

/// One interface's line of `/proc/net/dev`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DevCounters {
    /// The kernel's interface name.
    pub name: String,
    /// Bytes received.
    pub rx_bytes: u64,
    /// Packets received.
    pub rx_packets: u64,
    /// Receive errors.
    pub rx_errs: u64,
    /// Received packets dropped.
    pub rx_drop: u64,
    /// Multicast packets received.
    pub rx_multicast: u64,
    /// Bytes sent.
    pub tx_bytes: u64,
    /// Packets sent.
    pub tx_packets: u64,
    /// Send errors.
    pub tx_errs: u64,
    /// Packets dropped before sending.
    pub tx_drop: u64,
}

/// `/proc/net/dev`.
#[must_use]
pub fn dev(text: &str) -> Vec<DevCounters> {
    text.lines()
        .filter_map(|l| {
            let (name, rest) = l.split_once(':')?;
            let n: Vec<u64> = rest
                .split_whitespace()
                .map(str::parse)
                .collect::<Result<_, _>>()
                .ok()?;
            (n.len() >= 16).then(|| DevCounters {
                name: name.trim().to_string(),
                rx_bytes: n[0],
                rx_packets: n[1],
                rx_errs: n[2],
                rx_drop: n[3],
                rx_multicast: n[7],
                tx_bytes: n[8],
                tx_packets: n[9],
                tx_errs: n[10],
                tx_drop: n[11],
            })
        })
        .collect()
}

/// `/proc/meminfo`: sizes in KiB by name (`MemTotal`).
#[must_use]
pub fn meminfo(text: &str) -> BTreeMap<String, u64> {
    text.lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            let v = v.split_whitespace().next()?.parse().ok()?;
            Some((k.trim().to_string(), v))
        })
        .collect()
}

/// One processor's times from `/proc/stat`, in clock ticks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTimes {
    /// Every tick not idle or waiting for I/O.
    pub busy: u64,
    /// Every tick.
    pub total: u64,
}

/// The `cpuN` lines of `/proc/stat`, in order (the summary `cpu` line
/// left out).
#[must_use]
pub fn stat(text: &str) -> Vec<CpuTimes> {
    text.lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let name = w.next()?;
            if !name.starts_with("cpu") || name == "cpu" {
                return None;
            }
            let t: Vec<u64> = w.map(|x| x.parse().unwrap_or(0)).collect();
            // user nice system idle iowait irq softirq steal (guests are
            // already in user).
            let total: u64 = t.iter().take(8).sum();
            let idle = t.get(3).copied().unwrap_or(0) + t.get(4).copied().unwrap_or(0);
            Some(CpuTimes {
                busy: total.saturating_sub(idle),
                total,
            })
        })
        .collect()
}

/// `hrProcessorLoad`: percent busy between two samples.
#[must_use]
pub fn load(then: CpuTimes, now: CpuTimes) -> Option<i32> {
    let total = now.total.checked_sub(then.total)?;
    let busy = now.busy.checked_sub(then.busy)?;
    if total == 0 {
        return None;
    }
    i32::try_from(busy * 100 / total).ok()
}

/// `/proc/uptime` in hundredths of a second (`TimeTicks`, wrapping).
#[must_use]
pub fn uptime(text: &str) -> Option<u32> {
    let secs = text.split_whitespace().next()?;
    let (whole, frac) = secs.split_once('.').unwrap_or((secs, "0"));
    let whole: u64 = whole.parse().ok()?;
    let frac: u64 = format!("{frac:0<2}")[..2].parse().ok()?;
    #[allow(clippy::cast_possible_truncation)] // TimeTicks wrap
    Some((whole * 100 + frac) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SNMP: &str = include_str!("../../../tests/data/linux/snmp");
    const NETSTAT: &str = include_str!("../../../tests/data/linux/netstat");
    const SNMP6: &str = include_str!("../../../tests/data/linux/snmp6");
    const DEV: &str = include_str!("../../../tests/data/linux/dev");
    const MEMINFO: &str = include_str!("../../../tests/data/linux/meminfo");
    const STAT: &str = include_str!("../../../tests/data/linux/stat");
    const UPTIME: &str = include_str!("../../../tests/data/linux/uptime");

    #[test]
    fn snmp_and_netstat() {
        let m = pairs(SNMP);
        assert_eq!(m["Ip.Forwarding"], 2);
        assert_eq!(m["Ip.OutTransmits"], 165_042);
        assert_eq!(m["Tcp.MaxConn"], -1);
        assert_eq!(m["Tcp.InSegs"], 6_442_450_944);
        assert_eq!(m["IcmpMsg.InType8"], 30);
        assert_eq!(m["Udp.IgnoredMulti"], 610);
        assert_eq!(m["UdpLite.InDatagrams"], 0);
        let x = pairs(NETSTAT);
        assert_eq!(x["IpExt.InOctets"], 210_334_567);
        assert_eq!(x["TcpExt.SyncookiesSent"], 0);
        let six = snmp6(SNMP6);
        assert_eq!(six["Ip6InReceives"], 2210);
        assert_eq!(six["Icmp6OutType133"], 1);
    }

    #[test]
    fn dev_lines() {
        let d = dev(DEV);
        assert_eq!(d.len(), 2);
        assert_eq!(d[1].name, "eth0");
        assert_eq!(d[1].rx_bytes, 210_334_567);
        assert_eq!(d[1].rx_multicast, 120);
        assert_eq!(d[1].rx_drop, 14);
        assert_eq!(d[1].tx_errs, 1);
    }

    #[test]
    fn memory_processors_uptime() {
        assert_eq!(meminfo(MEMINFO)["MemTotal"], 8_150_412);
        let cpus = stat(STAT);
        assert_eq!(cpus.len(), 2);
        assert_eq!(cpus[0].total, 5100 + 2000 + 451_000 + 200 + 60);
        assert_eq!(cpus[0].busy, 5100 + 2000 + 60);
        let later = CpuTimes {
            busy: cpus[0].busy + 30,
            total: cpus[0].total + 100,
        };
        assert_eq!(load(cpus[0], later), Some(30));
        assert_eq!(load(later, cpus[0]), None);
        assert_eq!(uptime(UPTIME), Some(8_640_027));
        assert_eq!(uptime("12.5 0"), Some(1250));
    }
}
