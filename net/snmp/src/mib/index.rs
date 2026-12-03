// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Table index encodings (RFC 2578 §7.7): an index's values as arcs
//! appended to a column's OID, and back.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::oid::Oid;

/// `InetAddressType` (RFC 4001).
pub mod inet_type {
    /// `unknown(0)`: an empty address.
    pub const UNKNOWN: u32 = 0;
    /// `ipv4(1)`.
    pub const IPV4: u32 = 1;
    /// `ipv6(2)`.
    pub const IPV6: u32 = 2;
    /// `ipv4z(3)`.
    pub const IPV4Z: u32 = 3;
    /// `ipv6z(4)`: 16 bytes and a 4-byte zone index.
    pub const IPV6Z: u32 = 4;
}

/// An index under construction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index(Vec<u32>);

impl Index {
    /// An empty index.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// An `INTEGER` or `Unsigned32` (one arc).
    #[must_use]
    pub fn int(mut self, v: u32) -> Self {
        self.0.push(v);
        self
    }

    /// An `IpAddress`: four arcs.
    #[must_use]
    pub fn ipv4(mut self, a: Ipv4Addr) -> Self {
        self.0.extend(a.octets().iter().map(|&b| u32::from(b)));
        self
    }

    /// An `InetAddressType` then its `InetAddress`, length-prefixed (not
    /// `IMPLIED`). `None` is `unknown(0)` with an empty address.
    #[must_use]
    pub fn inet(self, a: Option<IpAddr>) -> Self {
        match a {
            None => self.int(inet_type::UNKNOWN).octets(&[]),
            Some(IpAddr::V4(v)) => self.int(inet_type::IPV4).octets(&v.octets()),
            Some(IpAddr::V6(v)) => self.int(inet_type::IPV6).octets(&v.octets()),
        }
    }

    /// As [`Index::inet`], but a link-local IPv6 address with a zone is
    /// `ipv6z(4)` (RFC 4001 §3): 16 bytes and the zone, network order.
    #[must_use]
    pub fn inet_zoned(self, a: IpAddr, zone: Option<u32>) -> Self {
        match (a, zone) {
            (IpAddr::V6(v), Some(z)) if is_link_local(v) => {
                let mut b = v.octets().to_vec();
                b.extend_from_slice(&z.to_be_bytes());
                self.int(inet_type::IPV6Z).octets(&b)
            }
            _ => self.inet(Some(a)),
        }
    }

    /// An `OCTET STRING`: its length then its bytes, or the bytes alone
    /// when `IMPLIED` (the last index of a row).
    #[must_use]
    pub fn bytes(mut self, b: &[u8], implied: bool) -> Self {
        if !implied {
            self.0.push(u32::try_from(b.len()).unwrap_or(u32::MAX));
        }
        self.0.extend(b.iter().map(|&x| u32::from(x)));
        self
    }

    /// A length-prefixed `OCTET STRING`.
    #[must_use]
    pub fn octets(self, b: &[u8]) -> Self {
        self.bytes(b, false)
    }

    /// An `OBJECT IDENTIFIER`: its arc count then its arcs, or the arcs
    /// alone when `IMPLIED`.
    #[must_use]
    pub fn oid(mut self, o: &Oid, implied: bool) -> Self {
        if !implied {
            self.0.push(u32::try_from(o.len()).unwrap_or(u32::MAX));
        }
        self.0.extend_from_slice(o.arcs());
        self
    }

    /// The arcs.
    #[must_use]
    pub fn arcs(&self) -> &[u32] {
        &self.0
    }
}

/// Whether `a` is in `fe80::/10`.
#[must_use]
pub fn is_link_local(a: Ipv6Addr) -> bool {
    a.segments()[0] & 0xffc0 == 0xfe80
}

/// Reads an index's values back from arcs, in order.
#[derive(Clone, Debug)]
pub struct Reader<'a> {
    arcs: &'a [u32],
}

impl<'a> Reader<'a> {
    /// A reader over an instance's index arcs.
    #[must_use]
    pub fn new(arcs: &'a [u32]) -> Self {
        Self { arcs }
    }

    fn take(&mut self, n: usize) -> Option<&'a [u32]> {
        if self.arcs.len() < n {
            return None;
        }
        let (h, t) = self.arcs.split_at(n);
        self.arcs = t;
        Some(h)
    }

    /// One arc.
    pub fn int(&mut self) -> Option<u32> {
        self.take(1).map(|a| a[0])
    }

    /// An `IpAddress`.
    pub fn ipv4(&mut self) -> Option<Ipv4Addr> {
        let a = self.take(4)?;
        let b = bytes(a)?;
        Some(Ipv4Addr::new(b[0], b[1], b[2], b[3]))
    }

    /// An `OCTET STRING`, length-prefixed or (`implied`) the rest.
    pub fn bytes(&mut self, implied: bool) -> Option<Vec<u8>> {
        let n = if implied {
            self.arcs.len()
        } else {
            usize::try_from(self.int()?).ok()?
        };
        bytes(self.take(n)?)
    }

    /// An `InetAddressType` and `InetAddress`; `Some(None)` for
    /// `unknown(0)`. The zone of an `ipv6z` address is dropped.
    pub fn inet(&mut self) -> Option<Option<IpAddr>> {
        let t = self.int()?;
        let b = self.bytes(false)?;
        match (t, b.len()) {
            (inet_type::UNKNOWN, 0) => Some(None),
            (inet_type::IPV4, 4) => Some(Some(IpAddr::V4(Ipv4Addr::new(b[0], b[1], b[2], b[3])))),
            (inet_type::IPV6, 16) | (inet_type::IPV6Z, 20) => {
                let mut o = [0u8; 16];
                o.copy_from_slice(&b[..16]);
                Some(Some(IpAddr::V6(Ipv6Addr::from(o))))
            }
            _ => None,
        }
    }

    /// Whether every arc was read.
    #[must_use]
    pub fn done(&self) -> bool {
        self.arcs.is_empty()
    }
}

fn bytes(a: &[u32]) -> Option<Vec<u8>> {
    a.iter().map(|&x| u8::try_from(x).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodings() {
        let a: IpAddr = "10.0.2.15".parse().unwrap();
        assert_eq!(Index::new().inet(Some(a)).arcs(), &[1, 4, 10, 0, 2, 15]);
        assert_eq!(Index::new().inet(None).arcs(), &[0, 0]);
        assert_eq!(
            Index::new().ipv4("1.2.3.4".parse().unwrap()).int(23).arcs(),
            &[1, 2, 3, 4, 23]
        );
        assert_eq!(Index::new().bytes(b"ab", false).arcs(), &[2, 97, 98]);
        assert_eq!(Index::new().bytes(b"ab", true).arcs(), &[97, 98]);
        let o = Oid::from_slice(&[0, 0]);
        assert_eq!(Index::new().oid(&o, false).arcs(), &[2, 0, 0]);
        assert_eq!(Index::new().oid(&o, true).arcs(), &[0, 0]);
        let ll: IpAddr = "fe80::1".parse().unwrap();
        let z = Index::new().inet_zoned(ll, Some(2));
        assert_eq!(z.arcs()[..2], [4, 20]);
        assert_eq!(z.arcs()[18..], [0, 0, 0, 2]);
        let g: IpAddr = "fd00::1".parse().unwrap();
        assert_eq!(Index::new().inet_zoned(g, Some(2)).arcs()[..2], [2, 16]);
    }

    #[test]
    fn reader_round_trips() {
        let a: IpAddr = "fd00::15".parse().unwrap();
        let i = Index::new()
            .int(7)
            .inet(Some(a))
            .int(161)
            .inet(None)
            .bytes(b"QSYS", true);
        let mut r = Reader::new(i.arcs());
        assert_eq!(r.int(), Some(7));
        assert_eq!(r.inet(), Some(Some(a)));
        assert_eq!(r.int(), Some(161));
        assert_eq!(r.inet(), Some(None));
        assert_eq!(r.bytes(true).as_deref(), Some(&b"QSYS"[..]));
        assert!(r.done());
        assert_eq!(Reader::new(&[1, 4, 300, 0, 0, 1]).inet(), None);
    }
}
