// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Record data in presentation form, as BIND's tools print it: names
//! absolute, character strings quoted with escapes, binary fields in
//! hex or base64 split into chunks, unknown types as `\# len hex`
//! (RFC 3597). Also the encodings the key files and `TSIG` need.

use std::fmt::Write as _;

use super::types::{class, rtype};
use super::wire::{Rdata, Record};

/// How record data is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Long hex and base64 fields are cut into chunks this long
    /// (0: not cut).
    pub split: usize,
    /// `+multiline`: the long records over several lines with comments.
    pub multiline: bool,
}

impl Default for Layout {
    /// One line, chunks of 56 (`dig`'s default).
    fn default() -> Self {
        Self {
            split: 56,
            multiline: false,
        }
    }
}

/// The DNSSEC algorithm mnemonics.
#[must_use]
pub fn algorithm_name(a: u8) -> String {
    match a {
        1 => "RSAMD5",
        3 => "DSA",
        5 => "RSASHA1",
        6 => "NSEC3DSA",
        7 => "NSEC3RSASHA1",
        8 => "RSASHA256",
        10 => "RSASHA512",
        13 => "ECDSAP256SHA256",
        14 => "ECDSAP384SHA384",
        15 => "ED25519",
        16 => "ED448",
        n => return n.to_string(),
    }
    .to_string()
}

/// A character string, quoted, with `"` and `\` escaped and other
/// bytes outside printable ASCII as `\DDD`.
#[must_use]
pub fn quoted(s: &[u8]) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for &c in s {
        match c {
            b'"' | b'\\' => {
                out.push('\\');
                out.push(char::from(c));
            }
            0x20..=0x7e => out.push(char::from(c)),
            _ => {
                let _ = write!(out, "\\{c:03}");
            }
        }
    }
    out.push('"');
    out
}

/// Bytes as upper-case hex.
#[must_use]
pub fn hex(b: &[u8]) -> String {
    b.iter()
        .fold(String::with_capacity(b.len() * 2), |mut s, x| {
            let _ = write!(s, "{x:02X}");
            s
        })
}

/// Hex text to bytes (spaces ignored).
#[must_use]
pub fn unhex(s: &str) -> Option<Vec<u8>> {
    let digits: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    if !digits.len().is_multiple_of(2) {
        return None;
    }
    digits
        .chunks(2)
        .map(|p| {
            let h = char::from(p[0]).to_digit(16)?;
            let l = char::from(p[1]).to_digit(16)?;
            u8::try_from(h * 16 + l).ok()
        })
        .collect()
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Bytes in base64.
#[must_use]
pub fn base64(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                s.push(char::from(B64[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                s.push('=');
            }
        }
    }
    s
}

/// Base64 text to bytes (white space ignored); `None` when it is not
/// base64.
#[must_use]
pub fn unbase64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut bits = 0;
    let mut pad = 0;
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace()) {
        if c == b'=' {
            pad += 1;
            continue;
        }
        if pad > 0 {
            return None;
        }
        let v = u32::try_from(B64.iter().position(|&x| x == c)?).ok()?;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((acc >> bits) & 0xff).ok()?);
        }
    }
    (pad <= 2).then_some(out)
}

/// Bytes in base32 with the extended hex alphabet, upper case, no
/// padding (`NSEC3`'s hashed names).
#[must_use]
pub fn base32hex(b: &[u8]) -> String {
    const A: &[u8; 32] = b"0123456789ABCDEFGHIJKLMNOPQRSTUV";
    let mut s = String::new();
    let mut acc = 0u64;
    let mut bits = 0;
    for &x in b {
        acc = (acc << 8) | u64::from(x);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            s.push(char::from(A[((acc >> bits) & 31) as usize]));
        }
    }
    if bits > 0 {
        s.push(char::from(A[((acc << (5 - bits)) & 31) as usize]));
    }
    s
}

/// `s` cut into chunks of `n` joined by `sep` (`n` 0: whole).
fn chunked(s: &str, n: usize, sep: &str) -> String {
    if n == 0 || s.len() <= n {
        return s.to_string();
    }
    s.as_bytes()
        .chunks(n)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join(sep)
}

/// The type list of `NSEC` and `NSEC3`.
fn type_list(types: &[u16]) -> String {
    types
        .iter()
        .map(|t| rtype::name(*t))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `YYYYMMDDHHMMSS` of seconds since 1970 (UTC).
#[must_use]
pub fn timestamp(secs: u64) -> String {
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let rem = secs % 86_400;
    let (y, m, d) = civil(days);
    format!(
        "{y:04}{m:02}{d:02}{:02}{:02}{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Days since 1970-01-01 to a year, month and day.
#[must_use]
pub fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// A TTL in words (`2 hours`, `1 week 1 day`), as the multiline SOA's
/// comments give it.
#[must_use]
pub fn ttl_words(v: u32) -> String {
    if v == 0 {
        return "0 seconds".to_string();
    }
    let parts = [
        (v / 604_800, "week"),
        (v % 604_800 / 86_400, "day"),
        (v % 86_400 / 3600, "hour"),
        (v % 3600 / 60, "minute"),
        (v % 60, "second"),
    ];
    parts
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, w)| format!("{n} {w}{}", if *n == 1 { "" } else { "s" }))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The key tag of a `DNSKEY`'s data (RFC 4034 appendix B).
#[must_use]
pub fn key_tag(flags: u16, protocol: u8, algorithm: u8, key: &[u8]) -> u16 {
    let mut b = Vec::with_capacity(key.len() + 4);
    b.extend_from_slice(&flags.to_be_bytes());
    b.push(protocol);
    b.push(algorithm);
    b.extend_from_slice(key);
    let mut ac: u32 = 0;
    for (i, x) in b.iter().enumerate() {
        ac += if i & 1 == 1 {
            u32::from(*x)
        } else {
            u32::from(*x) << 8
        };
    }
    ac += (ac >> 16) & 0xffff;
    u16::try_from(ac & 0xffff).unwrap_or(0)
}

/// The data of a record in presentation form on one line.
#[must_use]
pub fn rdata(rt: u16, d: &Rdata) -> String {
    rdata_with(rt, d, Layout::default())
}

/// The data of a record laid out as `l` says. In multiline layout the
/// continuation lines start with `\n` and the caller's indent is the
/// text `"\t\t\t\t"` (column 32).
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn rdata_with(rt: u16, d: &Rdata, l: Layout) -> String {
    let split = if l.multiline && l.split == 56 {
        44
    } else {
        l.split
    };
    let brk = if l.multiline { "\n\t\t\t\t" } else { " " };
    match d {
        Rdata::A(a) => a.to_string(),
        Rdata::Aaaa(a) => a.to_string(),
        Rdata::Name(n) => n.to_string(),
        Rdata::Soa {
            mname,
            rname,
            serial,
            refresh,
            retry,
            expire,
            minimum,
        } => {
            if !l.multiline {
                return format!("{mname} {rname} {serial} {refresh} {retry} {expire} {minimum}");
            }
            let mut s = format!("{mname} {rname} (");
            let names = ["serial", "refresh", "retry", "expire", "minimum"];
            for (i, v) in [serial, refresh, retry, expire, minimum].iter().enumerate() {
                let _ = write!(s, "{brk}{v:<10} ; {}", names[i]);
                if i >= 1 {
                    let _ = write!(s, " ({})", ttl_words(**v));
                }
            }
            s.push_str(brk);
            s.push(')');
            s
        }
        Rdata::NumName(n, name) => format!("{n} {name}"),
        Rdata::TwoNames(a, b) => format!("{a} {b}"),
        Rdata::Strings(v) => v.iter().map(|s| quoted(s)).collect::<Vec<_>>().join(" "),
        Rdata::Srv {
            priority,
            weight,
            port,
            target,
        } => format!("{priority} {weight} {port} {target}"),
        Rdata::Naptr {
            order,
            preference,
            flags,
            services,
            regexp,
            replacement,
        } => format!(
            "{order} {preference} {} {} {} {replacement}",
            quoted(flags),
            quoted(services),
            quoted(regexp)
        ),
        Rdata::Ds {
            key_tag,
            algorithm,
            digest_type,
            digest,
        } => {
            let h = chunked(&hex(digest), split, brk);
            if l.multiline {
                format!("{key_tag} {algorithm} {digest_type} ({brk}{h} )")
            } else {
                format!("{key_tag} {algorithm} {digest_type} {h}")
            }
        }
        Rdata::Sshfp {
            algorithm,
            fp_type,
            fingerprint,
        } => format!(
            "{algorithm} {fp_type} {}",
            chunked(&hex(fingerprint), split, brk)
        ),
        Rdata::Rrsig {
            covered,
            algorithm,
            labels,
            original_ttl,
            expiration,
            inception,
            key_tag,
            signer,
            signature,
        } => {
            let sig = chunked(&base64(signature), split, brk);
            let head = format!(
                "{} {algorithm} {labels} {original_ttl}",
                rtype::name(*covered)
            );
            let times = format!(
                "{} {} {key_tag} {signer}",
                timestamp(u64::from(*expiration)),
                timestamp(u64::from(*inception))
            );
            if l.multiline {
                format!("{head} ({brk}{times}{brk}{sig} )")
            } else {
                format!("{head} {times} {sig}")
            }
        }
        Rdata::Nsec { next, types } => format!("{next} {}", type_list(types)),
        Rdata::Dnskey {
            flags,
            protocol,
            algorithm,
            key,
        } => {
            let k = chunked(&base64(key), split, brk);
            if l.multiline {
                let kind = if flags & 1 == 1 { "KSK" } else { "ZSK" };
                format!(
                    "{flags} {protocol} {algorithm} ({brk}{k}{brk}) ; {kind}; alg = {} ; key id = {}",
                    algorithm_name(*algorithm),
                    key_tag(*flags, *protocol, *algorithm, key)
                )
            } else {
                format!("{flags} {protocol} {algorithm} {k}")
            }
        }
        Rdata::Nsec3 {
            algorithm,
            flags,
            iterations,
            salt,
            next,
            types,
        } => {
            let salt = if salt.is_empty() {
                "-".to_string()
            } else {
                hex(salt)
            };
            let tl = type_list(types);
            let tail = if tl.is_empty() {
                String::new()
            } else {
                format!(" {tl}")
            };
            format!(
                "{algorithm} {flags} {iterations} {salt} {}{tail}",
                base32hex(next)
            )
        }
        Rdata::Nsec3param {
            algorithm,
            flags,
            iterations,
            salt,
        } => {
            let salt = if salt.is_empty() {
                "-".to_string()
            } else {
                hex(salt)
            };
            format!("{algorithm} {flags} {iterations} {salt}")
        }
        Rdata::Tlsa {
            usage,
            selector,
            matching,
            data,
        } => format!(
            "{usage} {selector} {matching} {}",
            chunked(&hex(data), split, brk)
        ),
        Rdata::Caa { flags, tag, value } => {
            format!("{flags} {} {}", String::from_utf8_lossy(tag), quoted(value))
        }
        Rdata::Uri {
            priority,
            weight,
            target,
        } => format!("{priority} {weight} {}", quoted(target)),
        Rdata::Tsig(t) => format!(
            "{} {} {} {} {} {} {} {}",
            t.algorithm,
            t.time,
            t.fudge,
            t.mac.len(),
            base64(&t.mac),
            t.original_id,
            super::types::rcode::tsig_name(t.error),
            t.other.len()
        ),
        Rdata::Opt(o) => format!("; {} options", o.len()),
        Rdata::Unknown(v) => {
            if v.is_empty() {
                // An update's deletion: no data.
                let _ = rt;
                String::new()
            } else {
                format!("\\# {} {}", v.len(), chunked(&hex(v), split, brk))
            }
        }
    }
}

/// The class mnemonic of a record (`IN`).
#[must_use]
pub fn class_of(r: &Record) -> String {
    class::name(r.class)
}

/// The words of a line of record text: quoted strings whole (quotes
/// kept), `;` starting a comment.
#[must_use]
pub fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                cur.push(c);
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            '"' => {
                cur.push(c);
                quoted = !quoted;
            }
            ';' if !quoted => break,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// A character string's bytes from its text (quoted or not), escapes
/// undone.
#[must_use]
pub fn unquote(w: &str) -> Vec<u8> {
    let inner = w
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(w);
    let b = inner.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            let rest = &b[i + 1..];
            if rest.len() >= 3 && rest[..3].iter().all(u8::is_ascii_digit) {
                let v = u32::from(rest[0] - b'0') * 100
                    + u32::from(rest[1] - b'0') * 10
                    + u32::from(rest[2] - b'0');
                out.push(u8::try_from(v.min(255)).unwrap_or(255));
                i += 4;
                continue;
            }
            out.push(rest[0]);
            i += 2;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

/// Record data of type `t` from its presentation words; the error says
/// what is wrong.
#[allow(clippy::too_many_lines)]
pub fn parse_rdata(t: u16, w: &[String]) -> Result<Rdata, String> {
    use super::name::Name;
    let bad = || format!("bad {} data: {}", rtype::name(t), w.join(" "));
    let name = |s: &str| Name::parse(s).map_err(|_| bad());
    let num = |s: &str| s.parse::<u32>().map_err(|_| bad());
    let n16 = |s: &str| s.parse::<u16>().map_err(|_| bad());
    let n8 = |s: &str| s.parse::<u8>().map_err(|_| bad());
    let need = |n: usize| if w.len() < n { Err(bad()) } else { Ok(()) };
    if w.first().is_some_and(|x| x == "\\#") {
        need(2)?;
        let len: usize = w[1].parse().map_err(|_| bad())?;
        let data = unhex(&w[2..].concat()).ok_or_else(bad)?;
        if data.len() != len {
            return Err(bad());
        }
        return Ok(Rdata::Unknown(data));
    }
    Ok(match t {
        rtype::A => {
            need(1)?;
            Rdata::A(w[0].parse().map_err(|_| bad())?)
        }
        rtype::AAAA => {
            need(1)?;
            Rdata::Aaaa(w[0].parse().map_err(|_| bad())?)
        }
        rtype::NS | rtype::CNAME | rtype::PTR | rtype::DNAME => {
            need(1)?;
            Rdata::Name(name(&w[0])?)
        }
        rtype::MX | rtype::KX | rtype::AFSDB => {
            need(2)?;
            Rdata::NumName(n16(&w[0])?, name(&w[1])?)
        }
        rtype::RP => {
            need(2)?;
            Rdata::TwoNames(name(&w[0])?, name(&w[1])?)
        }
        rtype::TXT | rtype::SPF => {
            need(1)?;
            Rdata::Strings(w.iter().map(|s| unquote(s)).collect())
        }
        rtype::HINFO => {
            need(2)?;
            Rdata::Strings(vec![unquote(&w[0]), unquote(&w[1])])
        }
        rtype::SOA => {
            need(7)?;
            Rdata::Soa {
                mname: name(&w[0])?,
                rname: name(&w[1])?,
                serial: num(&w[2])?,
                refresh: num(&w[3])?,
                retry: num(&w[4])?,
                expire: num(&w[5])?,
                minimum: num(&w[6])?,
            }
        }
        rtype::SRV => {
            need(4)?;
            Rdata::Srv {
                priority: n16(&w[0])?,
                weight: n16(&w[1])?,
                port: n16(&w[2])?,
                target: name(&w[3])?,
            }
        }
        rtype::NAPTR => {
            need(6)?;
            Rdata::Naptr {
                order: n16(&w[0])?,
                preference: n16(&w[1])?,
                flags: unquote(&w[2]),
                services: unquote(&w[3]),
                regexp: unquote(&w[4]),
                replacement: name(&w[5])?,
            }
        }
        rtype::DS | rtype::CDS => {
            need(4)?;
            Rdata::Ds {
                key_tag: n16(&w[0])?,
                algorithm: n8(&w[1])?,
                digest_type: n8(&w[2])?,
                digest: unhex(&w[3..].concat()).ok_or_else(bad)?,
            }
        }
        rtype::SSHFP => {
            need(3)?;
            Rdata::Sshfp {
                algorithm: n8(&w[0])?,
                fp_type: n8(&w[1])?,
                fingerprint: unhex(&w[2..].concat()).ok_or_else(bad)?,
            }
        }
        rtype::TLSA => {
            need(4)?;
            Rdata::Tlsa {
                usage: n8(&w[0])?,
                selector: n8(&w[1])?,
                matching: n8(&w[2])?,
                data: unhex(&w[3..].concat()).ok_or_else(bad)?,
            }
        }
        rtype::CAA => {
            need(3)?;
            Rdata::Caa {
                flags: n8(&w[0])?,
                tag: w[1].as_bytes().to_vec(),
                value: unquote(&w[2]),
            }
        }
        rtype::DNSKEY | rtype::CDNSKEY => {
            need(4)?;
            Rdata::Dnskey {
                flags: n16(&w[0])?,
                protocol: n8(&w[1])?,
                algorithm: n8(&w[2])?,
                key: unbase64(&w[3..].concat()).ok_or_else(bad)?,
            }
        }
        rtype::URI => {
            need(3)?;
            Rdata::Uri {
                priority: n16(&w[0])?,
                weight: n16(&w[1])?,
                target: unquote(&w[2]),
            }
        }
        _ => {
            return Err(format!(
                "unsupported type {} (use \\# form)",
                rtype::name(t)
            ));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dns::name::Name;

    #[test]
    fn encodings() {
        assert_eq!(base64(b"hello"), "aGVsbG8=");
        assert_eq!(unbase64("aGVs bG8=").unwrap(), b"hello");
        assert!(unbase64("a$").is_none());
        assert_eq!(hex(&[0xab, 1]), "AB01");
        assert_eq!(unhex("ab 01").unwrap(), vec![0xab, 1]);
        assert_eq!(base32hex(&[0xff; 5]), "VVVVVVVV");
        assert_eq!(timestamp(0), "19700101000000");
        assert_eq!(timestamp(1_700_000_000), "20231114221320");
        assert_eq!(ttl_words(7200), "2 hours");
        assert_eq!(ttl_words(1_209_600), "2 weeks");
        assert_eq!(ttl_words(691_200), "1 week 1 day");
        assert_eq!(quoted(b"a\"b\\c\x01"), "\"a\\\"b\\\\c\\001\"");
    }

    #[test]
    fn records_as_bind_prints_them() {
        let n = |s: &str| Name::parse(s).unwrap();
        assert_eq!(
            rdata(rtype::MX, &Rdata::NumName(10, n("mail.example.com"))),
            "10 mail.example.com."
        );
        assert_eq!(
            rdata(
                rtype::TXT,
                &Rdata::Strings(vec![b"v=spf1 -all".to_vec(), b"x".to_vec()])
            ),
            "\"v=spf1 -all\" \"x\""
        );
        assert_eq!(
            rdata(65280, &Rdata::Unknown(vec![10, 0, 0, 1])),
            "\\# 4 0A000001"
        );
        let soa = Rdata::Soa {
            mname: n("ns.example.com"),
            rname: n("hostmaster.example.com"),
            serial: 2_026_121_501,
            refresh: 7200,
            retry: 3600,
            expire: 1_209_600,
            minimum: 3600,
        };
        assert_eq!(
            rdata(rtype::SOA, &soa),
            "ns.example.com. hostmaster.example.com. 2026121501 7200 3600 1209600 3600"
        );
        let ml = rdata_with(
            rtype::SOA,
            &soa,
            Layout {
                split: 56,
                multiline: true,
            },
        );
        assert!(ml.contains("\n\t\t\t\t7200       ; refresh (2 hours)"));
        let ds = Rdata::Ds {
            key_tag: 2371,
            algorithm: 13,
            digest_type: 2,
            digest: vec![0x32; 32],
        };
        let t = rdata(rtype::DS, &ds);
        assert_eq!(t.split(' ').nth(3).unwrap().len(), 56);
        assert_eq!(t.split(' ').nth(4).unwrap().len(), 8);
    }

    #[test]
    fn key_tags() {
        // A key's tag over its fields: a stable value for fixed data.
        assert_eq!(key_tag(256, 3, 8, &[1, 2, 3, 4]), 0x080e);
    }
}
