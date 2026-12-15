// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Domain names: labels as bytes, the presentation form with BIND's
//! escapes (`\.`, `\\`, `\DDD`), and the reverse names of addresses.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use super::wire::WireError;

/// The longest name on the wire, its length bytes and the root's zero
/// included.
pub const MAX_WIRE: usize = 255;

/// A domain name, absolute: its labels from the leftmost, the root
/// none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Name {
    labels: Vec<Vec<u8>>,
}

impl Name {
    /// The root.
    #[must_use]
    pub fn root() -> Self {
        Self::default()
    }

    /// From labels already checked.
    pub fn from_labels(labels: Vec<Vec<u8>>) -> Result<Self, WireError> {
        let n = Self { labels };
        if n.labels.iter().any(|l| l.is_empty() || l.len() > 63) || n.wire_len() > MAX_WIRE {
            return Err(WireError::BadName);
        }
        Ok(n)
    }

    /// A name in presentation form, with or without its final dot
    /// (both are taken as absolute); `.` and the empty string are the
    /// root.
    pub fn parse(text: &str) -> Result<Self, WireError> {
        let b = text.as_bytes();
        if b.is_empty() || b == b"." {
            return Ok(Self::root());
        }
        let mut labels = Vec::new();
        let mut cur = Vec::new();
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'.' => {
                    if cur.is_empty() {
                        return Err(WireError::BadName);
                    }
                    labels.push(std::mem::take(&mut cur));
                    i += 1;
                }
                b'\\' => {
                    let rest = &b[i + 1..];
                    if rest.len() >= 3 && rest[..3].iter().all(u8::is_ascii_digit) {
                        let v = u32::from(rest[0] - b'0') * 100
                            + u32::from(rest[1] - b'0') * 10
                            + u32::from(rest[2] - b'0');
                        cur.push(u8::try_from(v).map_err(|_| WireError::BadName)?);
                        i += 4;
                    } else if let Some(&c) = rest.first() {
                        cur.push(c);
                        i += 2;
                    } else {
                        return Err(WireError::BadName);
                    }
                }
                c => {
                    cur.push(c);
                    i += 1;
                }
            }
        }
        if !cur.is_empty() {
            labels.push(cur);
        }
        Self::from_labels(labels)
    }

    /// The labels, leftmost first.
    #[must_use]
    pub fn labels(&self) -> &[Vec<u8>] {
        &self.labels
    }

    /// How many labels (the root's none).
    #[must_use]
    pub fn label_count(&self) -> usize {
        self.labels.len()
    }

    /// The root.
    #[must_use]
    pub fn is_root(&self) -> bool {
        self.labels.is_empty()
    }

    /// The length on the wire.
    #[must_use]
    pub fn wire_len(&self) -> usize {
        self.labels.iter().map(|l| l.len() + 1).sum::<usize>() + 1
    }

    /// The wire form, uncompressed.
    pub fn put(&self, out: &mut Vec<u8>) {
        for l in &self.labels {
            out.push(u8::try_from(l.len()).unwrap_or(63));
            out.extend_from_slice(l);
        }
        out.push(0);
    }

    /// The wire form in lower case (TSIG and DNSSEC digests).
    pub fn put_canonical(&self, out: &mut Vec<u8>) {
        for l in &self.labels {
            out.push(u8::try_from(l.len()).unwrap_or(63));
            out.extend(l.iter().map(u8::to_ascii_lowercase));
        }
        out.push(0);
    }

    /// The name without its leftmost label (the root stays the root).
    #[must_use]
    pub fn parent(&self) -> Self {
        Self {
            labels: self.labels.iter().skip(1).cloned().collect(),
        }
    }

    /// `label.self`.
    pub fn child(&self, label: &[u8]) -> Result<Self, WireError> {
        let mut labels = vec![label.to_vec()];
        labels.extend(self.labels.iter().cloned());
        Self::from_labels(labels)
    }

    /// `self` with `suffix`'s labels after it.
    pub fn join(&self, suffix: &Name) -> Result<Self, WireError> {
        let mut labels = self.labels.clone();
        labels.extend(suffix.labels.iter().cloned());
        Self::from_labels(labels)
    }

    /// Equal ignoring ASCII case.
    #[must_use]
    pub fn eq_ignore_case(&self, o: &Name) -> bool {
        self.labels.len() == o.labels.len()
            && self
                .labels
                .iter()
                .zip(&o.labels)
                .all(|(a, b)| a.eq_ignore_ascii_case(b))
    }

    /// At or below `zone`.
    #[must_use]
    pub fn is_subdomain_of(&self, zone: &Name) -> bool {
        let n = zone.labels.len();
        self.labels.len() >= n
            && self.labels[self.labels.len() - n..]
                .iter()
                .zip(&zone.labels)
                .all(|(a, b)| a.eq_ignore_ascii_case(b))
    }

    /// The presentation form without the final dot (`.` for the root).
    #[must_use]
    pub fn bare(&self) -> String {
        if self.labels.is_empty() {
            return ".".to_string();
        }
        let mut s = String::new();
        for (i, l) in self.labels.iter().enumerate() {
            if i > 0 {
                s.push('.');
            }
            escape_label(l, &mut s);
        }
        s
    }
}

/// A label's bytes in presentation form.
fn escape_label(l: &[u8], s: &mut String) {
    for &c in l {
        match c {
            b'.' | b'\\' | b'"' | b'(' | b')' | b';' | b'@' | b'$' => {
                s.push('\\');
                s.push(char::from(c));
            }
            0x21..=0x7e => s.push(char::from(c)),
            _ => {
                use fmt::Write as _;
                let _ = write!(s, "\\{c:03}");
            }
        }
    }
}

impl fmt::Display for Name {
    /// The absolute form, with the final dot (`.` for the root).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.labels.is_empty() {
            return f.write_str(".");
        }
        write!(f, "{}.", self.bare())
    }
}

/// The `in-addr.arpa` or `ip6.arpa` name of an address, without the
/// final dot.
#[must_use]
pub fn reverse(addr: IpAddr) -> String {
    match addr {
        IpAddr::V4(a) => v4_reverse(a),
        IpAddr::V6(a) => v6_reverse(a, "ip6.arpa"),
    }
}

/// The `ip6.int` name of an IPv6 address (the reverse tree before
/// `ip6.arpa`); an IPv4 address keeps its `in-addr.arpa` name.
#[must_use]
pub fn reverse_int(addr: IpAddr) -> String {
    match addr {
        IpAddr::V4(a) => v4_reverse(a),
        IpAddr::V6(a) => v6_reverse(a, "ip6.int"),
    }
}

fn v4_reverse(a: Ipv4Addr) -> String {
    let o = a.octets();
    format!("{}.{}.{}.{}.in-addr.arpa", o[3], o[2], o[1], o[0])
}

fn v6_reverse(a: Ipv6Addr, tree: &str) -> String {
    let mut nibbles = Vec::with_capacity(32);
    for b in a.octets().iter().rev() {
        nibbles.push(format!("{:x}", b & 0xf));
        nibbles.push(format!("{:x}", b >> 4));
    }
    format!("{}.{tree}", nibbles.join("."))
}

/// A name with its final dot.
#[must_use]
pub fn absolute(name: &str) -> String {
    if name.ends_with('.') {
        name.to_string()
    } else {
        format!("{name}.")
    }
}

/// A name without its final dot.
#[must_use]
pub fn bare(name: &str) -> &str {
    name.strip_suffix('.').unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_parse_and_print() {
        let n = Name::parse("www.Example.com.").unwrap();
        assert_eq!(n.label_count(), 3);
        assert_eq!(n.to_string(), "www.Example.com.");
        assert_eq!(n.bare(), "www.Example.com");
        assert!(n.eq_ignore_case(&Name::parse("WWW.example.COM").unwrap()));
        assert!(n.is_subdomain_of(&Name::parse("example.com").unwrap()));
        assert_eq!(Name::parse(".").unwrap().to_string(), ".");
        assert_eq!(Name::parse("a\\.b.c").unwrap().label_count(), 2);
        assert_eq!(Name::parse("a\\032b").unwrap().to_string(), "a\\032b.");
        assert!(Name::parse("a..b").is_err());
        assert!(Name::parse(&"x".repeat(64)).is_err());
    }

    #[test]
    fn reverse_names() {
        assert_eq!(
            reverse("93.184.216.34".parse().unwrap()),
            "34.216.184.93.in-addr.arpa"
        );
        let v6 = reverse("2001:db8::1".parse().unwrap());
        assert!(v6.starts_with("1.0.0.0.0.0.0.0."));
        assert!(v6.ends_with("8.b.d.0.1.0.0.2.ip6.arpa"));
        assert!(reverse_int("2001:db8::1".parse().unwrap()).ends_with(".ip6.int"));
        assert_eq!(absolute("a.b"), "a.b.");
        assert_eq!(bare("a.b."), "a.b");
    }
}
