// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `TRCCNN TCPDTA`: which packets a connection trace keeps. Its six
//! elements are the protocol (`*TCP *UDP *ICMP *IGMP *ARP *ICMP6`), the
//! local and the remote port (one port, or two for a range), the local
//! and the remote IP address and the line description. An element left
//! out matches anything. "Local" is this system's side: the source of a
//! packet it sent, the destination of one it received.

use std::net::IpAddr;

use crate::cmntrc::frame::{self, Frame, L4};

/// The protocol element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    /// `*TCP` (1).
    Tcp,
    /// `*UDP` (2).
    Udp,
    /// `*ICMP` (3).
    Icmp,
    /// `*IGMP` (4).
    Igmp,
    /// `*ARP` (5).
    Arp,
    /// `*ICMP6` (6).
    Icmp6,
}

impl Protocol {
    /// From the special value or the number it maps to.
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_uppercase().as_str() {
            "*TCP" | "1" => Protocol::Tcp,
            "*UDP" | "2" => Protocol::Udp,
            "*ICMP" | "3" => Protocol::Icmp,
            "*IGMP" | "4" => Protocol::Igmp,
            "*ARP" | "5" => Protocol::Arp,
            "*ICMP6" | "6" => Protocol::Icmp6,
            _ => return None,
        })
    }

    /// The special value.
    pub fn name(self) -> &'static str {
        match self {
            Protocol::Tcp => "*TCP",
            Protocol::Udp => "*UDP",
            Protocol::Icmp => "*ICMP",
            Protocol::Igmp => "*IGMP",
            Protocol::Arp => "*ARP",
            Protocol::Icmp6 => "*ICMP6",
        }
    }

    fn matches(self, f: &Frame) -> bool {
        match self {
            Protocol::Arp => f.arp.is_some(),
            Protocol::Tcp => matches!(f.l4, Some(L4::Tcp { .. })),
            Protocol::Udp => matches!(f.l4, Some(L4::Udp { .. })),
            Protocol::Icmp => f.ip.as_ref().is_some_and(|ip| ip.proto == 1),
            Protocol::Igmp => f.ip.as_ref().is_some_and(|ip| ip.proto == 2),
            Protocol::Icmp6 => f.ip.as_ref().is_some_and(|ip| ip.proto == 58),
        }
    }
}

/// Which element was not valid.
#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum FilterError {
    /// The protocol is not one of the special values.
    #[error("protocol {0} is not one TRCCNN traces")]
    Protocol(String),
    /// A port is not 1 to 65535, or a range runs backwards.
    #[error("port {0} is not valid")]
    Port(String),
    /// An address is not an IPv4 or IPv6 address.
    #[error("address {0} is not valid")]
    Address(String),
    /// The line name is not a name.
    #[error("line {0} is not a name")]
    Line(String),
    /// The value's parentheses or quotes do not close, or it has more
    /// elements than six.
    #[error("TCPDTA is not well formed")]
    Form,
}

/// The filter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// The protocol.
    pub protocol: Option<Protocol>,
    /// The local port range.
    pub local_port: Option<(u16, u16)>,
    /// The remote port range.
    pub remote_port: Option<(u16, u16)>,
    /// The local address.
    pub local: Option<IpAddr>,
    /// The remote address.
    pub remote: Option<IpAddr>,
    /// The line description (upper case).
    pub line: Option<String>,
}

fn blank(s: &str) -> bool {
    let t = s.trim().trim_matches('\'').trim();
    t.is_empty() || t == "*N"
}

fn ports(v: &[&str]) -> Result<Option<(u16, u16)>, FilterError> {
    let v: Vec<&str> = v.iter().copied().filter(|s| !blank(s)).collect();
    let one = |s: &str| {
        s.trim()
            .parse::<u16>()
            .ok()
            .filter(|p| *p > 0)
            .ok_or_else(|| FilterError::Port(s.trim().to_string()))
    };
    match v.as_slice() {
        [] => Ok(None),
        [p] => {
            let p = one(p)?;
            Ok(Some((p, p)))
        }
        [a, b] => {
            let (a, b) = (one(a)?, one(b)?);
            if b < a {
                return Err(FilterError::Port(format!("{a} {b}")));
            }
            Ok(Some((a, b)))
        }
        _ => Err(FilterError::Form),
    }
}

fn address(s: &str) -> Result<Option<IpAddr>, FilterError> {
    if blank(s) {
        return Ok(None);
    }
    let t = s.trim().trim_matches('\'').trim();
    t.parse()
        .map(Some)
        .map_err(|_| FilterError::Address(t.to_string()))
}

impl Filter {
    /// From the elements as the command gives them: the protocol, the
    /// local and remote port values, the two addresses and the line.
    /// Blank and `*N` elements are left out.
    pub fn parse(
        protocol: &str,
        local_port: &[&str],
        remote_port: &[&str],
        local: &str,
        remote: &str,
        line: &str,
    ) -> Result<Self, FilterError> {
        let protocol = if blank(protocol) {
            None
        } else {
            Some(
                Protocol::parse(protocol)
                    .ok_or_else(|| FilterError::Protocol(protocol.trim().to_string()))?,
            )
        };
        let line = if blank(line) {
            None
        } else {
            let l = line.trim().trim_matches('\'').to_ascii_uppercase();
            if l.len() > 10
                || !l
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "$#@_".contains(c))
            {
                return Err(FilterError::Line(l));
            }
            Some(l)
        };
        Ok(Self {
            protocol,
            local_port: ports(local_port)?,
            remote_port: ports(remote_port)?,
            local: address(local)?,
            remote: address(remote)?,
            line,
        })
    }

    /// From the value as written in a command string:
    /// `*TCP (21) (1024 65535) '10.1.1.1' *N ETHLINE`.
    pub fn parse_text(text: &str) -> Result<Self, FilterError> {
        let items = split(text)?;
        if items.len() > 6 {
            return Err(FilterError::Form);
        }
        let get = |i: usize| items.get(i).cloned().unwrap_or(Item::Word(String::new()));
        let word = |i: usize| match get(i) {
            Item::Word(w) => Ok(w),
            Item::Group(_) => Err(FilterError::Form),
        };
        let list = |i: usize| match get(i) {
            Item::Word(w) => vec![w],
            Item::Group(g) => g,
        };
        let lp = list(1);
        let rp = list(2);
        let lp: Vec<&str> = lp.iter().map(String::as_str).collect();
        let rp: Vec<&str> = rp.iter().map(String::as_str).collect();
        Self::parse(&word(0)?, &lp, &rp, &word(3)?, &word(4)?, &word(5)?)
    }

    /// Whether nothing is asked.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Whether a frame seen on `line` (its description, when it has one)
    /// going this way (`sent`) is kept.
    pub fn keeps(&self, frame: &[u8], sent: bool, line: Option<&str>) -> bool {
        if let Some(want) = &self.line
            && !line.is_some_and(|l| l.eq_ignore_ascii_case(want))
        {
            return false;
        }
        if self.protocol.is_none()
            && self.local_port.is_none()
            && self.remote_port.is_none()
            && self.local.is_none()
            && self.remote.is_none()
        {
            return true;
        }
        let Some(f) = frame::parse(frame) else {
            return false;
        };
        self.keeps_frame(&f, sent)
    }

    /// As [`Filter::keeps`] for a decoded frame.
    pub fn keeps_frame(&self, f: &Frame, sent: bool) -> bool {
        if let Some(p) = self.protocol
            && !p.matches(f)
        {
            return false;
        }
        let addrs = match (&f.ip, &f.arp) {
            (Some(ip), _) => Some((ip.src, ip.dst)),
            (None, Some(a)) => Some((IpAddr::V4(a.spa), IpAddr::V4(a.tpa))),
            _ => None,
        };
        let (local, remote) = match addrs {
            Some((s, d)) if sent => (Some(s), Some(d)),
            Some((s, d)) => (Some(d), Some(s)),
            None => (None, None),
        };
        if self.local.is_some() && self.local != local {
            return false;
        }
        if self.remote.is_some() && self.remote != remote {
            return false;
        }
        if self.local_port.is_some() || self.remote_port.is_some() {
            let Some((s, d)) = f.ports() else {
                return false;
            };
            let (lp, rp) = if sent { (s, d) } else { (d, s) };
            let within =
                |r: Option<(u16, u16)>, p: u16| r.is_none_or(|(a, b)| (a..=b).contains(&p));
            if !within(self.local_port, lp) || !within(self.remote_port, rp) {
                return false;
            }
        }
        true
    }
}

#[derive(Clone, Debug)]
enum Item {
    Word(String),
    Group(Vec<String>),
}

/// The value's elements: words, quoted strings and one level of
/// parenthesized lists. Outer parentheses around the whole are allowed.
fn split(text: &str) -> Result<Vec<Item>, FilterError> {
    let mut t = text.trim();
    if t.starts_with('(') && t.ends_with(')') && t.len() >= 2 {
        let inner = &t[1..t.len() - 1];
        if balanced(inner) {
            t = inner;
        }
    }
    let mut out = Vec::new();
    let mut group: Option<Vec<String>> = None;
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => {}
            '(' => {
                if group.is_some() {
                    return Err(FilterError::Form);
                }
                group = Some(Vec::new());
            }
            ')' => out.push(Item::Group(group.take().ok_or(FilterError::Form)?)),
            '\'' => {
                let mut s = String::from('\'');
                loop {
                    match chars.next() {
                        Some('\'') if chars.peek() == Some(&'\'') => {
                            chars.next();
                            s.push('\'');
                        }
                        Some('\'') => break,
                        Some(x) => s.push(x),
                        None => return Err(FilterError::Form),
                    }
                }
                s.push('\'');
                push(&mut out, &mut group, s);
            }
            _ => {
                let mut s = String::from(c);
                while let Some(&x) = chars.peek() {
                    if matches!(x, ' ' | '\t' | '(' | ')' | '\'') {
                        break;
                    }
                    s.push(x);
                    chars.next();
                }
                push(&mut out, &mut group, s);
            }
        }
        if out.len() > 6 || group.as_ref().is_some_and(|g| g.len() > 2) {
            return Err(FilterError::Form);
        }
    }
    if group.is_some() {
        return Err(FilterError::Form);
    }
    Ok(out)
}

fn push(out: &mut Vec<Item>, group: &mut Option<Vec<String>>, s: String) {
    match group {
        Some(g) => g.push(s),
        None => out.push(Item::Word(s)),
    }
}

fn balanced(s: &str) -> bool {
    let mut depth = 0i32;
    for c in s.chars() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An Ethernet frame of IPv4 `proto` from `src:sp` to `dst:dp`.
    pub(crate) fn ipv4(proto: u8, src: [u8; 4], sp: u16, dst: [u8; 4], dp: u16) -> Vec<u8> {
        let mut b = vec![0u8; 14];
        b[12] = 0x08;
        let l4 = if proto == 6 { 20 } else { 8 };
        let total = u16::try_from(20 + l4).unwrap();
        b.extend_from_slice(&[0x45, 0, 0, 0, 0, 1, 0x40, 0, 64, proto, 0, 0]);
        b[16..18].copy_from_slice(&total.to_be_bytes());
        b.extend_from_slice(&src);
        b.extend_from_slice(&dst);
        let mut t = vec![0u8; l4];
        t[0..2].copy_from_slice(&sp.to_be_bytes());
        t[2..4].copy_from_slice(&dp.to_be_bytes());
        if proto == 6 {
            t[12] = 0x50;
            t[13] = 0x18;
        }
        b.extend_from_slice(&t);
        b
    }

    #[test]
    fn elements_parse() {
        let f = Filter::parse_text("*TCP (21) (1024 65535) '10.1.1.1' *N ethline").unwrap();
        assert_eq!(f.protocol, Some(Protocol::Tcp));
        assert_eq!(f.local_port, Some((21, 21)));
        assert_eq!(f.remote_port, Some((1024, 65535)));
        assert_eq!(f.local, Some("10.1.1.1".parse().unwrap()));
        assert_eq!(f.remote, None);
        assert_eq!(f.line.as_deref(), Some("ETHLINE"));
        assert!(Filter::parse_text("").unwrap().is_empty());
        assert_eq!(
            Filter::parse_text("(*UDP)").unwrap().protocol,
            Some(Protocol::Udp)
        );
        assert_eq!(
            Filter::parse_text("*FTP").unwrap_err(),
            FilterError::Protocol("*FTP".into())
        );
        assert_eq!(
            Filter::parse_text("*TCP (9 8)").unwrap_err(),
            FilterError::Port("9 8".into())
        );
        assert_eq!(
            Filter::parse_text("*TCP 0").unwrap_err(),
            FilterError::Port("0".into())
        );
        assert!(matches!(
            Filter::parse_text("*TCP *N *N 'x'"),
            Err(FilterError::Address(_))
        ));
        assert_eq!(Filter::parse_text("(*TCP"), Err(FilterError::Form));
        assert_eq!(Filter::parse_text("a b c d e f g"), Err(FilterError::Form));
        assert_eq!(Filter::parse_text("*TCP (1 2 3)"), Err(FilterError::Form));
    }

    #[test]
    fn keeps_by_side() {
        let out = ipv4(6, [10, 0, 0, 1], 40000, [10, 0, 0, 2], 21);
        let f = Filter::parse_text("*TCP *N (21)").unwrap();
        assert!(f.keeps(&out, true, None), "sent: remote port 21");
        assert!(!f.keeps(&out, false, None), "received: local port 21");
        let f = Filter::parse_text("*UDP").unwrap();
        assert!(!f.keeps(&out, true, None));
        let f = Filter::parse_text("*N *N *N '10.0.0.1' '10.0.0.2'").unwrap();
        assert!(f.keeps(&out, true, None));
        assert!(!f.keeps(&out, false, None));
        let f = Filter::parse_text("*N *N *N *N *N LOOP").unwrap();
        assert!(!f.keeps(&out, true, Some("ETHLINE")));
        assert!(f.keeps(&out, true, Some("loop")));
        let icmp = ipv4(1, [10, 0, 0, 1], 0, [10, 0, 0, 2], 0);
        assert!(
            Filter::parse_text("*ICMP")
                .unwrap()
                .keeps(&icmp, true, None)
        );
        assert!(
            !Filter::parse_text("*ICMP (7)")
                .unwrap()
                .keeps(&icmp, true, None)
        );
    }
}
