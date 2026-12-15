// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The neighbour lists of `QTOCNETSTS`: `QtocLstPhyIfcARPTbl` (IPv4,
//! `ARPT0100`) and `QtocLstNeighborTbl` (IPv6, `NNCT0100`), with the
//! layouts of `QSYSINC/H(QTOCNETSTS)` at V7R5M0. Both are OS linkage:
//! the qualified user space, the format, the line and the error code,
//! by address; an optional virtual LAN identifier after them is not
//! read. The kernel's neighbour cache comes through the provider
//! ([`crate::Provider::neighbors`]); the storage service reads it with
//! netlink.
//! `QtocRmvARPTblE` is refused (see [`RMV_REFUSED`]).

use std::net::IpAddr;

use mi::Job;

use crate::net::abi::{bound_c, fat};
use crate::param::{Args, ErrCode, Out};
use crate::provider::ApiFail;

/// One entry of the kernel's neighbour cache.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Neighbor {
    /// The protocol address.
    pub addr: Option<IpAddr>,
    /// The link-layer address; empty while unresolved.
    pub lladdr: Vec<u8>,
    /// The line description over the link.
    pub line: String,
    /// The kernel's `NUD_*` state bits.
    pub nud: u16,
    /// The neighbour said it is a router.
    pub router: bool,
    /// When the state last changed: `MM/DD/YY` and `HH:MM:SS`.
    pub changed: (String, String),
    /// Seconds since the state last changed, when known.
    pub age: Option<u32>,
    /// The link's unicast and multicast solicitations and first probe
    /// delay in seconds (`neigh` sysctls).
    pub ucast: u32,
    /// See `ucast`.
    pub mcast: u32,
    /// See `ucast`.
    pub delay: u32,
}

const NUD_INCOMPLETE: u16 = 0x01;
const NUD_REACHABLE: u16 = 0x02;
const NUD_STALE: u16 = 0x04;
const NUD_DELAY: u16 = 0x08;
const NUD_PROBE: u16 = 0x10;
const NUD_FAILED: u16 = 0x20;
const NUD_NOARP: u16 = 0x40;
const NUD_PERMANENT: u16 = 0x80;

/// `ARPT0100`'s length.
pub const ARPT0100_LEN: usize = 92;
/// `NNCT0100`'s length.
pub const NNCT0100_LEN: usize = 168;

/// The message `QtocRmvARPTblE` fails with (`CPF9898`, its text
/// [`RMV_TEXT`]): the values of its entry type parameter were not
/// captured, so a call cannot be read as IBM's would.
pub const RMV_REFUSED: &str = "CPF9898";

/// `QtocRmvARPTblE`'s refusal.
const RMV_TEXT: &str = "QtocRmvARPTblE is not available in this release.";

impl Neighbor {
    /// The entry as the storage service sends it (a `NETSTAT` list row).
    #[must_use]
    pub fn to_row(&self) -> Vec<(String, String)> {
        let hex: Vec<String> = self.lladdr.iter().map(|b| format!("{b:02X}")).collect();
        vec![
            (
                "ADDR".into(),
                self.addr.map(|a| a.to_string()).unwrap_or_default(),
            ),
            ("LL".into(), hex.join(":")),
            ("LINE".into(), self.line.clone()),
            ("NUD".into(), self.nud.to_string()),
            ("ROUTER".into(), u8::from(self.router).to_string()),
            ("DATE".into(), self.changed.0.clone()),
            ("TIME".into(), self.changed.1.clone()),
            (
                "AGE".into(),
                self.age.map(|a| a.to_string()).unwrap_or_default(),
            ),
            ("UCAST".into(), self.ucast.to_string()),
            ("MCAST".into(), self.mcast.to_string()),
            ("DELAY".into(), self.delay.to_string()),
        ]
    }

    /// An entry from a row ([`Neighbor::to_row`]).
    #[must_use]
    pub fn from_row(row: &[(String, String)]) -> Self {
        let get = |k: &str| {
            row.iter()
                .find(|(n, _)| n == k)
                .map_or("", |(_, v)| v.as_str())
        };
        let num = |k: &str| get(k).parse::<u32>().unwrap_or(0);
        Self {
            addr: get("ADDR").parse().ok(),
            lladdr: get("LL")
                .split(':')
                .filter_map(|h| u8::from_str_radix(h, 16).ok())
                .collect(),
            line: get("LINE").to_string(),
            nud: get("NUD").parse().unwrap_or(0),
            router: get("ROUTER") == "1",
            changed: (get("DATE").to_string(), get("TIME").to_string()),
            age: get("AGE").parse().ok(),
            ucast: num("UCAST"),
            mcast: num("MCAST"),
            delay: num("DELAY"),
        }
    }

    /// Whether the list shows it: a resolved, resolving or failed entry,
    /// not a multicast (`NUD_NOARP`) or an empty one.
    fn listed(&self) -> bool {
        self.nud != 0 && self.nud & NUD_NOARP == 0 && self.addr.is_some()
    }

    /// The physical address as the lists show it, `XX:XX:XX:XX:XX:XX`.
    fn physical(&self) -> String {
        let hex: Vec<String> = self.lladdr.iter().map(|b| format!("{b:02X}")).collect();
        hex.join(":")
    }

    /// The reachability state `NNCT0100` names (`QTOC_IP6_NC_*`).
    #[must_use]
    pub fn reachability(&self) -> i32 {
        match self.nud {
            s if s & (NUD_REACHABLE | NUD_PERMANENT) != 0 => 2,
            s if s & NUD_STALE != 0 => 3,
            s if s & NUD_DELAY != 0 => 4,
            s if s & NUD_PROBE != 0 => 5,
            s if s & NUD_INCOMPLETE != 0 => 1,
            s if s & NUD_FAILED != 0 => 7,
            _ => -1,
        }
    }
}

/// An `ARPT0100` entry.
#[must_use]
pub fn arpt0100(n: &Neighbor) -> Vec<u8> {
    let mut e = Out::new();
    let v4 = match n.addr {
        Some(IpAddr::V4(a)) => a,
        _ => std::net::Ipv4Addr::UNSPECIFIED,
    };
    e.char(0, 15, &v4.to_string());
    e.blank(15, 1);
    e.bytes(16, &v4.octets());
    // Line type 1, *ELAN (QTOC_PI_ELAN); Ethernet type 1, version 2.
    e.bin4(20, 1);
    e.bin4(24, 1);
    // Type of entry: 0 dynamic, 1 static (as the route constants).
    e.bin4(28, i32::from(n.nud & NUD_PERMANENT != 0));
    e.bin4(32, 0);
    e.bin4(36, 0);
    e.blank(40, 18);
    e.char(58, 17, &n.physical());
    e.blank(75, 1);
    e.char(76, 10, &n.line);
    e.blank(86, 2);
    e.bin4(88, 0);
    e.buf
}

/// An `NNCT0100` entry.
#[must_use]
pub fn nnct0100(n: &Neighbor) -> Vec<u8> {
    let mut e = Out::new();
    let v6 = match n.addr {
        Some(IpAddr::V6(a)) => a,
        _ => std::net::Ipv6Addr::UNSPECIFIED,
    };
    e.char(0, 45, &v6.to_string());
    e.blank(45, 3);
    e.bytes(48, &v6.octets());
    e.char(64, 17, &n.physical());
    e.blank(81, 7);
    let mut ll = [0u8; 8];
    let take = n.lladdr.len().min(8);
    ll[8 - take..].copy_from_slice(&n.lladdr[n.lladdr.len() - take..]);
    e.bytes(88, &ll);
    e.char(96, 10, &n.line);
    e.blank(106, 2);
    let state = n.reachability();
    e.bin4(108, state);
    e.char(112, 8, &n.changed.0);
    e.char(120, 9, &n.changed.1);
    e.blank(129, 3);
    e.bin4(132, i32::from(state == 7));
    let reachable = if state == 2 {
        n.age.and_then(|a| i32::try_from(a).ok()).unwrap_or(0)
    } else {
        -1
    };
    e.bin4(136, reachable);
    e.bin4(140, i32::from(n.router));
    e.bin4(144, 0);
    e.bin4(148, 0);
    let int = |v: u32| i32::try_from(v).unwrap_or(i32::MAX);
    e.bin4(152, int(n.delay));
    e.bin4(156, int(n.ucast));
    e.bin4(160, int(n.mcast));
    e.bin4(164, 0);
    e.buf
}

/// The procedures of this module with their code addresses.
pub(crate) fn procedures() -> Vec<(&'static str, usize)> {
    vec![
        ("QtocLstPhyIfcARPTbl", b_arp as *const () as usize),
        ("QtocLstNeighborTbl", b_nbr as *const () as usize),
        ("QtocRmvARPTblE", b_rmv as *const () as usize),
    ]
}

bound_c!(b_arp(us: u128, fmt: u128, line: u128, err: u128) -> i64 = arp);
bound_c!(b_nbr(us: u128, fmt: u128, line: u128, err: u128) -> i64 = nbr);
bound_c!(b_rmv(line: u128, addr: u128, ty: u128, err: u128) -> i64 = rmv);

/// The address a pointer argument names, 0 for null or dead.
fn addr(j: &Job, p: u128) -> u64 {
    if fat(p).is_null() {
        return 0;
    }
    j.spaces.extent(fat(p)).map_or(0, |(at, _)| at)
}

fn arp(j: &mut Job, us: u128, fmt: u128, line: u128, err: u128) -> i64 {
    list(j, [us, fmt, line, err], false);
    0
}

fn nbr(j: &mut Job, us: u128, fmt: u128, line: u128, err: u128) -> i64 {
    list(j, [us, fmt, line, err], true);
    0
}

fn rmv(j: &mut Job, _line: u128, _addr: u128, _ty: u128, err: u128) -> i64 {
    let e = ErrCode::from_addr(addr(j, err));
    // BLOCKED(netdiag): the entry type values of QtocRmvARPTblE were not captured.
    e.fail(j, &ApiFail::id(RMV_REFUSED).text(RMV_TEXT, 512));
    0
}

/// Either list: `v6` the neighbour table, else the ARP table.
fn list(j: &mut Job, ptrs: [u128; 4], v6: bool) {
    let addrs: Vec<u64> = ptrs.iter().map(|p| addr(j, *p)).collect();
    let a = Args(&addrs);
    let e = ErrCode::from_addr(addrs[3]);
    let (api, want, size) = if v6 {
        ("QtocLstNeighborTbl", "NNCT0100", NNCT0100_LEN)
    } else {
        ("QtocLstPhyIfcARPTbl", "ARPT0100", ARPT0100_LEN)
    };
    let r = (|| {
        if addrs[0] == 0 || addrs[1] == 0 || addrs[2] == 0 {
            return Err(ApiFail::id("CPF9898").text("A required parameter is missing.", 512));
        }
        let format = a.char(1, 8);
        if format != want {
            return Err(ApiFail::id("CPF3C21").text(&format, 8));
        }
        let line = a.char(2, 10);
        let (name, lib) = a.qual(0);
        let used_lib = j
            .usrspcs
            .library_of(&name, &lib)
            .ok_or_else(|| ApiFail::not_found(&name, &lib))?;
        let all = match crate::provider_of(j) {
            Some(p) => p.borrow_mut().neighbors(&line)?,
            None => return Err(ApiFail::id("TCP2640")),
        };
        let entries: Vec<Vec<u8>> = all
            .iter()
            .filter(|n| n.listed() && n.addr.is_some_and(|a| a.is_ipv6() == v6))
            .filter(|n| line == "*ALL" || n.line == line)
            .map(|n| if v6 { nnct0100(n) } else { arpt0100(n) })
            .collect();
        let mut input = Out::new();
        input.bytes(0, &a.bytes(0, 20));
        input.char(20, 8, &format);
        input.char(28, 10, &line);
        input.blank(38, 2);
        input.bin4(40, 0);
        let mut header = Out::new();
        header.char(0, 10, &name);
        header.char(10, 10, &used_lib);
        header.char(20, 10, &line);
        crate::obj::write_list(
            j,
            &a,
            0,
            &format,
            api,
            &input.buf,
            &header.buf,
            &entries,
            size,
        )
    })();
    match r {
        Ok(()) => e.ok(),
        Err(f) => e.fail(j, &f),
    }
}

/// What a provider without the storage service answers.
pub(crate) fn unreachable() -> ApiFail {
    ApiFail::id("TCP2640")
}

/// The answer of [`crate::MemProvider`]: its entries, or `TCP9509`
/// for a line none of them is on.
pub(crate) fn from_list(all: &[Neighbor], line: &str) -> Result<Vec<Neighbor>, ApiFail> {
    if line != "*ALL" && !all.iter().any(|n| n.line == line) {
        return Err(ApiFail::id("TCP9509").text(line, 10));
    }
    Ok(all.to_vec())
}

/// For `Provider` implementations in other crates: the line was not
/// found.
#[must_use]
pub fn no_line(line: &str) -> ApiFail {
    ApiFail::id("TCP9509").text(line, 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(addr: &str, nud: u16) -> Neighbor {
        Neighbor {
            addr: addr.parse().ok(),
            lladdr: vec![0x52, 0x55, 0x0a, 0x00, 0x02, 0x02],
            line: "ETHLINE".into(),
            nud,
            router: true,
            changed: ("12/15/26".into(), "10:11:12".into()),
            age: Some(7),
            ucast: 3,
            mcast: 3,
            delay: 5,
        }
    }

    #[test]
    fn rows_round_trip() {
        let a = n("fe80::2", NUD_REACHABLE);
        assert_eq!(Neighbor::from_row(&a.to_row()), a);
        let b = Neighbor {
            lladdr: Vec::new(),
            age: None,
            ..n("10.0.2.9", NUD_INCOMPLETE)
        };
        assert_eq!(Neighbor::from_row(&b.to_row()), b);
    }

    #[test]
    fn arp_entry_layout() {
        let e = arpt0100(&n("10.0.2.2", NUD_REACHABLE));
        assert_eq!(e.len(), ARPT0100_LEN);
        assert_eq!(ccsid::decode_trimmed(&e[0..15]), "10.0.2.2");
        assert_eq!(&e[16..20], &[10, 0, 2, 2]);
        assert_eq!(&e[28..32], &0i32.to_be_bytes(), "dynamic");
        assert_eq!(ccsid::decode_trimmed(&e[58..75]), "52:55:0A:00:02:02");
        assert_eq!(ccsid::decode_trimmed(&e[76..86]), "ETHLINE");
        let s = arpt0100(&n("10.0.2.3", NUD_PERMANENT));
        assert_eq!(&s[28..32], &1i32.to_be_bytes(), "static");
    }

    #[test]
    fn neighbor_entry_layout() {
        let e = nnct0100(&n("fe80::2", NUD_REACHABLE));
        assert_eq!(e.len(), NNCT0100_LEN);
        assert_eq!(ccsid::decode_trimmed(&e[0..45]), "fe80::2");
        assert_eq!(e[63], 2);
        assert_eq!(&e[88..96], &[0, 0, 0x52, 0x55, 0x0a, 0, 2, 2]);
        assert_eq!(&e[108..112], &2i32.to_be_bytes(), "reachable");
        assert_eq!(ccsid::decode_trimmed(&e[112..120]), "12/15/26");
        assert_eq!(&e[136..140], &7i32.to_be_bytes(), "seconds reachable");
        assert_eq!(&e[140..144], &1i32.to_be_bytes(), "a router");
        let s = nnct0100(&n("fe80::3", NUD_STALE));
        assert_eq!(&s[108..112], &3i32.to_be_bytes());
        assert_eq!(&s[136..140], &(-1i32).to_be_bytes(), "not reachable");
        let f = nnct0100(&n("fe80::4", NUD_FAILED));
        assert_eq!(&f[108..112], &7i32.to_be_bytes());
        assert_eq!(&f[132..136], &1i32.to_be_bytes());
    }

    #[test]
    fn multicast_entries_are_not_listed() {
        assert!(!n("ff02::1", NUD_NOARP).listed());
        assert!(n("fe80::1", NUD_DELAY).listed());
        assert_eq!(n("fe80::1", NUD_DELAY).reachability(), 4);
        assert_eq!(n("fe80::1", NUD_PROBE).reachability(), 5);
    }
}
