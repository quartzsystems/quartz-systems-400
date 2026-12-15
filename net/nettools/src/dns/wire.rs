// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! DNS messages on the wire (RFC 1035 and its successors): the header
//! with every flag, questions, resource records with typed data for the
//! types the tools print, names with compression on decode, the EDNS
//! pseudo-record. [`Message::parse`] takes any bytes and never panics
//! (the fuzz target `dns-response` holds it to that); encoding writes
//! names uncompressed.

use std::net::{Ipv4Addr, Ipv6Addr};

use thiserror::Error;

use super::name::{MAX_WIRE, Name};
use super::types::{class, rtype};

/// A message that cannot be read or written.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum WireError {
    /// It ends inside a field.
    #[error("the message ends inside a field")]
    Truncated,
    /// A compression pointer loops or points forward.
    #[error("a name's compression pointers do not end")]
    PointerLoop,
    /// A label over 63 bytes, a name over 255, an empty label or a
    /// reserved label type.
    #[error("a name is not valid")]
    BadName,
    /// Record data that does not fit its type.
    #[error("the data of a {0} record is not valid")]
    BadRdata(String),
    /// Bytes after the last record.
    #[error("the message has {0} bytes after its last record")]
    Trailing(usize),
    /// A field too large to encode.
    #[error("a field is too long to encode")]
    TooLong,
}

type R<T> = Result<T, WireError>;

/// The 12-byte header.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Header {
    /// Query identifier.
    pub id: u16,
    /// A response.
    pub qr: bool,
    /// Operation ([`super::types::opcode`]).
    pub opcode: u8,
    /// Authoritative answer.
    pub aa: bool,
    /// Truncated.
    pub tc: bool,
    /// Recursion desired.
    pub rd: bool,
    /// Recursion available.
    pub ra: bool,
    /// The reserved bit.
    pub z: bool,
    /// Authentic data.
    pub ad: bool,
    /// Checking disabled.
    pub cd: bool,
    /// The low four bits of the response code.
    pub rcode: u8,
}

impl Header {
    /// The set flags by mnemonic, in `dig`'s order.
    #[must_use]
    pub fn flag_names(&self) -> Vec<&'static str> {
        let mut v = Vec::new();
        for (on, n) in [
            (self.qr, "qr"),
            (self.aa, "aa"),
            (self.tc, "tc"),
            (self.rd, "rd"),
            (self.ra, "ra"),
            (self.ad, "ad"),
            (self.cd, "cd"),
        ] {
            if on {
                v.push(n);
            }
        }
        v
    }
}

/// A question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// The name.
    pub name: Name,
    /// The type.
    pub qtype: u16,
    /// The class.
    pub qclass: u16,
}

/// Record data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rdata {
    /// `A`.
    A(Ipv4Addr),
    /// `AAAA`.
    Aaaa(Ipv6Addr),
    /// `NS`, `CNAME`, `PTR`, `DNAME`: one name.
    Name(Name),
    /// `SOA`.
    Soa {
        /// The primary server.
        mname: Name,
        /// The responsible mailbox.
        rname: Name,
        /// Serial number.
        serial: u32,
        /// Refresh interval.
        refresh: u32,
        /// Retry interval.
        retry: u32,
        /// Expiry.
        expire: u32,
        /// Negative caching time.
        minimum: u32,
    },
    /// `MX`, `KX`, `AFSDB`: a number and a name.
    NumName(u16, Name),
    /// `RP`: two names.
    TwoNames(Name, Name),
    /// `TXT`, `SPF`, `HINFO`: character strings.
    Strings(Vec<Vec<u8>>),
    /// `SRV`.
    Srv {
        /// Priority.
        priority: u16,
        /// Weight.
        weight: u16,
        /// Port.
        port: u16,
        /// Target.
        target: Name,
    },
    /// `NAPTR`.
    Naptr {
        /// Order.
        order: u16,
        /// Preference.
        preference: u16,
        /// Flags.
        flags: Vec<u8>,
        /// Services.
        services: Vec<u8>,
        /// Regular expression.
        regexp: Vec<u8>,
        /// Replacement.
        replacement: Name,
    },
    /// `DS`, `CDS`.
    Ds {
        /// Key tag.
        key_tag: u16,
        /// Algorithm.
        algorithm: u8,
        /// Digest type.
        digest_type: u8,
        /// Digest.
        digest: Vec<u8>,
    },
    /// `SSHFP`.
    Sshfp {
        /// Algorithm.
        algorithm: u8,
        /// Fingerprint type.
        fp_type: u8,
        /// Fingerprint.
        fingerprint: Vec<u8>,
    },
    /// `RRSIG`.
    Rrsig {
        /// The type covered.
        covered: u16,
        /// Algorithm.
        algorithm: u8,
        /// Labels of the owner.
        labels: u8,
        /// The original TTL.
        original_ttl: u32,
        /// Expiration, seconds since 1970 (serial arithmetic).
        expiration: u32,
        /// Inception.
        inception: u32,
        /// Key tag.
        key_tag: u16,
        /// Signer.
        signer: Name,
        /// Signature.
        signature: Vec<u8>,
    },
    /// `NSEC`.
    Nsec {
        /// The next name.
        next: Name,
        /// Types at the owner.
        types: Vec<u16>,
    },
    /// `DNSKEY`, `CDNSKEY`.
    Dnskey {
        /// Flags.
        flags: u16,
        /// Protocol (3).
        protocol: u8,
        /// Algorithm.
        algorithm: u8,
        /// The public key.
        key: Vec<u8>,
    },
    /// `NSEC3`.
    Nsec3 {
        /// Hash algorithm.
        algorithm: u8,
        /// Flags.
        flags: u8,
        /// Iterations.
        iterations: u16,
        /// Salt.
        salt: Vec<u8>,
        /// The next hashed owner.
        next: Vec<u8>,
        /// Types.
        types: Vec<u16>,
    },
    /// `NSEC3PARAM`.
    Nsec3param {
        /// Hash algorithm.
        algorithm: u8,
        /// Flags.
        flags: u8,
        /// Iterations.
        iterations: u16,
        /// Salt.
        salt: Vec<u8>,
    },
    /// `TLSA`.
    Tlsa {
        /// Certificate usage.
        usage: u8,
        /// Selector.
        selector: u8,
        /// Matching type.
        matching: u8,
        /// Association data.
        data: Vec<u8>,
    },
    /// `CAA`.
    Caa {
        /// Flags.
        flags: u8,
        /// Tag.
        tag: Vec<u8>,
        /// Value.
        value: Vec<u8>,
    },
    /// `URI`.
    Uri {
        /// Priority.
        priority: u16,
        /// Weight.
        weight: u16,
        /// Target.
        target: Vec<u8>,
    },
    /// `TSIG`.
    Tsig(Tsig),
    /// `OPT`: options as code and data.
    Opt(Vec<(u16, Vec<u8>)>),
    /// Any other type, or a record of class `ANY`/`NONE` without data.
    Unknown(Vec<u8>),
}

/// A `TSIG` record's data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tsig {
    /// The algorithm's name.
    pub algorithm: Name,
    /// Seconds since 1970, 48 bits.
    pub time: u64,
    /// The allowed clock difference.
    pub fudge: u16,
    /// The MAC.
    pub mac: Vec<u8>,
    /// The message's original identifier.
    pub original_id: u16,
    /// The error.
    pub error: u16,
    /// Other data (the server's time on `BADTIME`).
    pub other: Vec<u8>,
}

/// A resource record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// Owner name.
    pub name: Name,
    /// Type.
    pub rtype: u16,
    /// Class (the UDP size of `OPT`).
    pub class: u16,
    /// Time to live (the extended code, version and flags of `OPT`).
    pub ttl: u32,
    /// The data.
    pub data: Rdata,
}

impl Record {
    /// An `IN` record of `rtype`.
    #[must_use]
    pub fn new(name: Name, rtype: u16, ttl: u32, data: Rdata) -> Self {
        Self {
            name,
            rtype,
            class: class::IN,
            ttl,
            data,
        }
    }
}

/// What the `OPT` record says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Edns {
    /// The largest UDP payload the sender takes.
    pub udp_size: u16,
    /// The high eight bits of the response code.
    pub ext_rcode: u8,
    /// The version.
    pub version: u8,
    /// DNSSEC OK.
    pub dnssec_ok: bool,
    /// The other flag bits.
    pub flags: u16,
    /// The options.
    pub options: Vec<(u16, Vec<u8>)>,
}

impl Edns {
    /// The `OPT` record of these values.
    #[must_use]
    pub fn record(&self) -> Record {
        let mut f = self.flags & 0x7fff;
        if self.dnssec_ok {
            f |= 0x8000;
        }
        Record {
            name: Name::root(),
            rtype: rtype::OPT,
            class: self.udp_size,
            ttl: (u32::from(self.ext_rcode) << 24) | (u32::from(self.version) << 16) | u32::from(f),
            data: Rdata::Opt(self.options.clone()),
        }
    }
}

/// A message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Message {
    /// Header.
    pub header: Header,
    /// Questions.
    pub questions: Vec<Question>,
    /// Answers (the prerequisites of an update).
    pub answers: Vec<Record>,
    /// Authority records (an update's changes).
    pub authority: Vec<Record>,
    /// Additional records, `OPT` and `TSIG` among them.
    pub additional: Vec<Record>,
}

impl Message {
    /// A query for one name.
    #[must_use]
    pub fn query(id: u16, name: Name, qtype: u16, qclass: u16, recurse: bool) -> Self {
        Self {
            header: Header {
                id,
                rd: recurse,
                ..Header::default()
            },
            questions: vec![Question {
                name,
                qtype,
                qclass,
            }],
            ..Self::default()
        }
    }

    /// The `OPT` record's values, when there is one.
    #[must_use]
    pub fn edns(&self) -> Option<Edns> {
        let r = self.additional.iter().find(|r| r.rtype == rtype::OPT)?;
        let options = match &r.data {
            Rdata::Opt(o) => o.clone(),
            _ => Vec::new(),
        };
        let flags = u16::try_from(r.ttl & 0xffff).unwrap_or(0);
        Some(Edns {
            udp_size: r.class,
            ext_rcode: u8::try_from(r.ttl >> 24).unwrap_or(0),
            version: u8::try_from((r.ttl >> 16) & 0xff).unwrap_or(0),
            dnssec_ok: flags & 0x8000 != 0,
            flags: flags & 0x7fff,
            options,
        })
    }

    /// The whole response code, the `OPT` record's high bits with the
    /// header's.
    #[must_use]
    pub fn rcode(&self) -> u16 {
        let hi = self.edns().map_or(0, |e| u16::from(e.ext_rcode));
        (hi << 4) | u16::from(self.header.rcode)
    }

    /// The `TSIG` record, when the last additional record is one.
    #[must_use]
    pub fn tsig(&self) -> Option<(&Name, &Tsig)> {
        match self.additional.last() {
            Some(Record {
                name,
                data: Rdata::Tsig(t),
                ..
            }) => Some((name, t)),
            _ => None,
        }
    }

    /// Read a message.
    pub fn parse(b: &[u8]) -> R<Self> {
        let mut m = Self::parse_prefix(b)?;
        if m.0 < b.len() {
            return Err(WireError::Trailing(b.len() - m.0));
        }
        Ok(std::mem::take(&mut m.1))
    }

    /// Read a message and return how many bytes it took; with `best
    /// effort`, the records read before a malformed one (the header
    /// and questions must read).
    #[allow(clippy::many_single_char_names)]
    pub fn parse_best_effort(b: &[u8]) -> R<(Self, Option<WireError>)> {
        let mut r = Reader { b, at: 0 };
        let header = r.header()?;
        let counts = r.counts()?;
        let mut m = Message {
            header,
            ..Self::default()
        };
        for _ in 0..counts[0] {
            m.questions.push(r.question()?);
        }
        let mut secs: [Vec<Record>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        let mut damage = None;
        'all: for (i, sec) in secs.iter_mut().enumerate() {
            for _ in 0..counts[i + 1] {
                match r.record() {
                    Ok(rec) => sec.push(rec),
                    Err(e) => {
                        damage = Some(e);
                        break 'all;
                    }
                }
            }
        }
        let [a, b, c] = secs;
        m.answers = a;
        m.authority = b;
        m.additional = c;
        Ok((m, damage))
    }

    fn parse_prefix(b: &[u8]) -> R<(usize, Self)> {
        let mut r = Reader { b, at: 0 };
        let header = r.header()?;
        let counts = r.counts()?;
        let mut m = Message {
            header,
            ..Self::default()
        };
        for _ in 0..counts[0] {
            m.questions.push(r.question()?);
        }
        for _ in 0..counts[1] {
            m.answers.push(r.record()?);
        }
        for _ in 0..counts[2] {
            m.authority.push(r.record()?);
        }
        for _ in 0..counts[3] {
            m.additional.push(r.record()?);
        }
        Ok((r.at, m))
    }

    /// The header and question in wire form (what a `TSIG` signs before
    /// the records; also the size `dig +qr` reports).
    pub fn encode(&self) -> R<Vec<u8>> {
        let mut b = Vec::with_capacity(512);
        put_header(&mut b, &self.header);
        for n in [
            self.questions.len(),
            self.answers.len(),
            self.authority.len(),
            self.additional.len(),
        ] {
            b.extend_from_slice(
                &u16::try_from(n)
                    .map_err(|_| WireError::TooLong)?
                    .to_be_bytes(),
            );
        }
        for q in &self.questions {
            q.name.put(&mut b);
            b.extend_from_slice(&q.qtype.to_be_bytes());
            b.extend_from_slice(&q.qclass.to_be_bytes());
        }
        for r in self
            .answers
            .iter()
            .chain(&self.authority)
            .chain(&self.additional)
        {
            put_record(&mut b, r)?;
        }
        Ok(b)
    }
}

fn put_header(b: &mut Vec<u8>, h: &Header) {
    b.extend_from_slice(&h.id.to_be_bytes());
    let mut f1 = (h.opcode & 0x0f) << 3;
    for (on, bit) in [(h.qr, 0x80), (h.aa, 0x04), (h.tc, 0x02), (h.rd, 0x01)] {
        if on {
            f1 |= bit;
        }
    }
    let mut f2 = h.rcode & 0x0f;
    for (on, bit) in [(h.ra, 0x80), (h.z, 0x40), (h.ad, 0x20), (h.cd, 0x10)] {
        if on {
            f2 |= bit;
        }
    }
    b.push(f1);
    b.push(f2);
}

/// A record in wire form.
pub fn put_record(b: &mut Vec<u8>, r: &Record) -> R<()> {
    r.name.put(b);
    b.extend_from_slice(&r.rtype.to_be_bytes());
    b.extend_from_slice(&r.class.to_be_bytes());
    b.extend_from_slice(&r.ttl.to_be_bytes());
    let mut d = Vec::new();
    put_rdata(&mut d, &r.data, false)?;
    b.extend_from_slice(
        &u16::try_from(d.len())
            .map_err(|_| WireError::TooLong)?
            .to_be_bytes(),
    );
    b.extend_from_slice(&d);
    Ok(())
}

fn put_string(b: &mut Vec<u8>, s: &[u8]) -> R<()> {
    b.push(u8::try_from(s.len()).map_err(|_| WireError::TooLong)?);
    b.extend_from_slice(s);
    Ok(())
}

fn put_name(b: &mut Vec<u8>, n: &Name, canonical: bool) {
    if canonical {
        n.put_canonical(b);
    } else {
        n.put(b);
    }
}

/// Record data in wire form; `canonical` lowers the names that DNSSEC
/// lowers.
#[allow(clippy::too_many_lines)]
pub fn put_rdata(b: &mut Vec<u8>, d: &Rdata, canonical: bool) -> R<()> {
    match d {
        Rdata::A(a) => b.extend_from_slice(&a.octets()),
        Rdata::Aaaa(a) => b.extend_from_slice(&a.octets()),
        Rdata::Name(n) => put_name(b, n, canonical),
        Rdata::Soa {
            mname,
            rname,
            serial,
            refresh,
            retry,
            expire,
            minimum,
        } => {
            put_name(b, mname, canonical);
            put_name(b, rname, canonical);
            for v in [serial, refresh, retry, expire, minimum] {
                b.extend_from_slice(&v.to_be_bytes());
            }
        }
        Rdata::NumName(n, name) => {
            b.extend_from_slice(&n.to_be_bytes());
            put_name(b, name, canonical);
        }
        Rdata::TwoNames(a, c) => {
            put_name(b, a, canonical);
            put_name(b, c, canonical);
        }
        Rdata::Strings(v) => {
            for s in v {
                put_string(b, s)?;
            }
        }
        Rdata::Srv {
            priority,
            weight,
            port,
            target,
        } => {
            for v in [priority, weight, port] {
                b.extend_from_slice(&v.to_be_bytes());
            }
            put_name(b, target, canonical);
        }
        Rdata::Naptr {
            order,
            preference,
            flags,
            services,
            regexp,
            replacement,
        } => {
            b.extend_from_slice(&order.to_be_bytes());
            b.extend_from_slice(&preference.to_be_bytes());
            put_string(b, flags)?;
            put_string(b, services)?;
            put_string(b, regexp)?;
            put_name(b, replacement, canonical);
        }
        Rdata::Ds {
            key_tag,
            algorithm,
            digest_type,
            digest,
        } => {
            b.extend_from_slice(&key_tag.to_be_bytes());
            b.push(*algorithm);
            b.push(*digest_type);
            b.extend_from_slice(digest);
        }
        Rdata::Sshfp {
            algorithm,
            fp_type,
            fingerprint,
        } => {
            b.push(*algorithm);
            b.push(*fp_type);
            b.extend_from_slice(fingerprint);
        }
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
            b.extend_from_slice(&covered.to_be_bytes());
            b.push(*algorithm);
            b.push(*labels);
            b.extend_from_slice(&original_ttl.to_be_bytes());
            b.extend_from_slice(&expiration.to_be_bytes());
            b.extend_from_slice(&inception.to_be_bytes());
            b.extend_from_slice(&key_tag.to_be_bytes());
            put_name(b, signer, canonical);
            b.extend_from_slice(signature);
        }
        Rdata::Nsec { next, types } => {
            put_name(b, next, canonical);
            put_bitmap(b, types);
        }
        Rdata::Dnskey {
            flags,
            protocol,
            algorithm,
            key,
        } => {
            b.extend_from_slice(&flags.to_be_bytes());
            b.push(*protocol);
            b.push(*algorithm);
            b.extend_from_slice(key);
        }
        Rdata::Nsec3 {
            algorithm,
            flags,
            iterations,
            salt,
            next,
            types,
        } => {
            b.push(*algorithm);
            b.push(*flags);
            b.extend_from_slice(&iterations.to_be_bytes());
            put_string(b, salt)?;
            put_string(b, next)?;
            put_bitmap(b, types);
        }
        Rdata::Nsec3param {
            algorithm,
            flags,
            iterations,
            salt,
        } => {
            b.push(*algorithm);
            b.push(*flags);
            b.extend_from_slice(&iterations.to_be_bytes());
            put_string(b, salt)?;
        }
        Rdata::Tlsa {
            usage,
            selector,
            matching,
            data,
        } => {
            b.extend_from_slice(&[*usage, *selector, *matching]);
            b.extend_from_slice(data);
        }
        Rdata::Caa { flags, tag, value } => {
            b.push(*flags);
            put_string(b, tag)?;
            b.extend_from_slice(value);
        }
        Rdata::Uri {
            priority,
            weight,
            target,
        } => {
            b.extend_from_slice(&priority.to_be_bytes());
            b.extend_from_slice(&weight.to_be_bytes());
            b.extend_from_slice(target);
        }
        Rdata::Tsig(t) => {
            t.algorithm.put_canonical(b);
            b.extend_from_slice(&t.time.to_be_bytes()[2..]);
            b.extend_from_slice(&t.fudge.to_be_bytes());
            b.extend_from_slice(
                &u16::try_from(t.mac.len())
                    .map_err(|_| WireError::TooLong)?
                    .to_be_bytes(),
            );
            b.extend_from_slice(&t.mac);
            b.extend_from_slice(&t.original_id.to_be_bytes());
            b.extend_from_slice(&t.error.to_be_bytes());
            b.extend_from_slice(
                &u16::try_from(t.other.len())
                    .map_err(|_| WireError::TooLong)?
                    .to_be_bytes(),
            );
            b.extend_from_slice(&t.other);
        }
        Rdata::Opt(opts) => {
            for (code, data) in opts {
                b.extend_from_slice(&code.to_be_bytes());
                b.extend_from_slice(
                    &u16::try_from(data.len())
                        .map_err(|_| WireError::TooLong)?
                        .to_be_bytes(),
                );
                b.extend_from_slice(data);
            }
        }
        Rdata::Unknown(v) => b.extend_from_slice(v),
    }
    Ok(())
}

fn put_bitmap(b: &mut Vec<u8>, types: &[u16]) {
    let mut sorted = types.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut i = 0;
    while i < sorted.len() {
        let window = sorted[i] >> 8;
        let mut bits = [0u8; 32];
        let mut len = 0;
        while i < sorted.len() && sorted[i] >> 8 == window {
            let low = usize::from(sorted[i] & 0xff);
            bits[low / 8] |= 0x80 >> (low % 8);
            len = len.max(low / 8 + 1);
            i += 1;
        }
        b.push(u8::try_from(window).unwrap_or(0));
        b.push(u8::try_from(len).unwrap_or(32));
        b.extend_from_slice(&bits[..len]);
    }
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> R<&[u8]> {
        let end = self.at.checked_add(n).ok_or(WireError::Truncated)?;
        let s = self.b.get(self.at..end).ok_or(WireError::Truncated)?;
        self.at = end;
        Ok(s)
    }

    fn u8(&mut self) -> R<u8> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> R<u16> {
        let s = self.take(2)?;
        Ok(u16::from_be_bytes([s[0], s[1]]))
    }

    fn u32(&mut self) -> R<u32> {
        let s = self.take(4)?;
        Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }

    fn header(&mut self) -> R<Header> {
        let id = self.u16()?;
        let f1 = self.u8()?;
        let f2 = self.u8()?;
        Ok(Header {
            id,
            qr: f1 & 0x80 != 0,
            opcode: (f1 >> 3) & 0x0f,
            aa: f1 & 0x04 != 0,
            tc: f1 & 0x02 != 0,
            rd: f1 & 0x01 != 0,
            ra: f2 & 0x80 != 0,
            z: f2 & 0x40 != 0,
            ad: f2 & 0x20 != 0,
            cd: f2 & 0x10 != 0,
            rcode: f2 & 0x0f,
        })
    }

    fn counts(&mut self) -> R<[u16; 4]> {
        Ok([self.u16()?, self.u16()?, self.u16()?, self.u16()?])
    }

    /// A name at the cursor, following pointers backwards only.
    fn name(&mut self) -> R<Name> {
        let (n, end) = read_name(self.b, self.at)?;
        self.at = end;
        Ok(n)
    }

    fn question(&mut self) -> R<Question> {
        Ok(Question {
            name: self.name()?,
            qtype: self.u16()?,
            qclass: self.u16()?,
        })
    }

    fn record(&mut self) -> R<Record> {
        let name = self.name()?;
        let rtype = self.u16()?;
        let class = self.u16()?;
        let ttl = self.u32()?;
        let len = usize::from(self.u16()?);
        let start = self.at;
        let end = start.checked_add(len).ok_or(WireError::Truncated)?;
        if end > self.b.len() {
            return Err(WireError::Truncated);
        }
        let data = if len == 0 && rtype != rtype::OPT {
            // Update deletions carry no data.
            Rdata::Unknown(Vec::new())
        } else {
            let mut sub = Reader {
                b: &self.b[..end],
                at: start,
            };
            let d = sub.rdata(rtype, len)?;
            if sub.at != end {
                return Err(WireError::BadRdata(rtype::name(rtype)));
            }
            d
        };
        self.at = end;
        Ok(Record {
            name,
            rtype,
            class,
            ttl,
            data,
        })
    }

    fn rest(&mut self) -> Vec<u8> {
        let v = self.b[self.at..].to_vec();
        self.at = self.b.len();
        v
    }

    fn string(&mut self) -> R<Vec<u8>> {
        let n = usize::from(self.u8()?);
        Ok(self.take(n)?.to_vec())
    }

    fn bitmap(&mut self) -> R<Vec<u16>> {
        let mut types = Vec::new();
        let mut last: Option<u8> = None;
        while self.at < self.b.len() {
            let window = self.u8()?;
            let len = usize::from(self.u8()?);
            if len == 0 || len > 32 || last.is_some_and(|l| window <= l) {
                return Err(WireError::BadRdata("NSEC".into()));
            }
            last = Some(window);
            let bits = self.take(len)?.to_vec();
            for (i, byte) in bits.iter().enumerate() {
                for bit in 0..8u16 {
                    if byte & (0x80 >> bit) != 0 {
                        let low = u16::try_from(i).unwrap_or(0) * 8 + bit;
                        types.push((u16::from(window) << 8) | low);
                    }
                }
            }
        }
        Ok(types)
    }

    #[allow(clippy::too_many_lines)]
    fn rdata(&mut self, t: u16, len: usize) -> R<Rdata> {
        let bad = || WireError::BadRdata(rtype::name(t));
        Ok(match t {
            rtype::A => {
                let s = self.take(4).map_err(|_| bad())?;
                if len != 4 {
                    return Err(bad());
                }
                Rdata::A(Ipv4Addr::new(s[0], s[1], s[2], s[3]))
            }
            rtype::AAAA => {
                if len != 16 {
                    return Err(bad());
                }
                let s = self.take(16)?;
                let mut o = [0u8; 16];
                o.copy_from_slice(s);
                Rdata::Aaaa(Ipv6Addr::from(o))
            }
            rtype::NS | rtype::CNAME | rtype::PTR | rtype::DNAME => Rdata::Name(self.name()?),
            rtype::SOA => Rdata::Soa {
                mname: self.name()?,
                rname: self.name()?,
                serial: self.u32()?,
                refresh: self.u32()?,
                retry: self.u32()?,
                expire: self.u32()?,
                minimum: self.u32()?,
            },
            rtype::MX | rtype::KX | rtype::AFSDB => Rdata::NumName(self.u16()?, self.name()?),
            rtype::RP => Rdata::TwoNames(self.name()?, self.name()?),
            rtype::TXT | rtype::SPF | rtype::HINFO => {
                let mut v = Vec::new();
                while self.at < self.b.len() {
                    v.push(self.string()?);
                }
                if t == rtype::HINFO && v.len() != 2 {
                    return Err(bad());
                }
                Rdata::Strings(v)
            }
            rtype::SRV => Rdata::Srv {
                priority: self.u16()?,
                weight: self.u16()?,
                port: self.u16()?,
                target: self.name()?,
            },
            rtype::NAPTR => Rdata::Naptr {
                order: self.u16()?,
                preference: self.u16()?,
                flags: self.string()?,
                services: self.string()?,
                regexp: self.string()?,
                replacement: self.name()?,
            },
            rtype::DS | rtype::CDS => Rdata::Ds {
                key_tag: self.u16()?,
                algorithm: self.u8()?,
                digest_type: self.u8()?,
                digest: self.rest(),
            },
            rtype::SSHFP => Rdata::Sshfp {
                algorithm: self.u8()?,
                fp_type: self.u8()?,
                fingerprint: self.rest(),
            },
            rtype::RRSIG => Rdata::Rrsig {
                covered: self.u16()?,
                algorithm: self.u8()?,
                labels: self.u8()?,
                original_ttl: self.u32()?,
                expiration: self.u32()?,
                inception: self.u32()?,
                key_tag: self.u16()?,
                signer: self.name()?,
                signature: self.rest(),
            },
            rtype::NSEC => Rdata::Nsec {
                next: self.name()?,
                types: self.bitmap()?,
            },
            rtype::DNSKEY | rtype::CDNSKEY => Rdata::Dnskey {
                flags: self.u16()?,
                protocol: self.u8()?,
                algorithm: self.u8()?,
                key: self.rest(),
            },
            rtype::NSEC3 => Rdata::Nsec3 {
                algorithm: self.u8()?,
                flags: self.u8()?,
                iterations: self.u16()?,
                salt: self.string()?,
                next: self.string()?,
                types: self.bitmap()?,
            },
            rtype::NSEC3PARAM => Rdata::Nsec3param {
                algorithm: self.u8()?,
                flags: self.u8()?,
                iterations: self.u16()?,
                salt: self.string()?,
            },
            rtype::TLSA => Rdata::Tlsa {
                usage: self.u8()?,
                selector: self.u8()?,
                matching: self.u8()?,
                data: self.rest(),
            },
            rtype::CAA => {
                let flags = self.u8()?;
                let tag = self.string()?;
                if tag.is_empty() {
                    return Err(bad());
                }
                Rdata::Caa {
                    flags,
                    tag,
                    value: self.rest(),
                }
            }
            rtype::URI => Rdata::Uri {
                priority: self.u16()?,
                weight: self.u16()?,
                target: self.rest(),
            },
            rtype::TSIG => {
                let algorithm = self.name()?;
                let hi = self.u16()?;
                let lo = self.u32()?;
                let fudge = self.u16()?;
                let n = usize::from(self.u16()?);
                let mac = self.take(n)?.to_vec();
                let original_id = self.u16()?;
                let error = self.u16()?;
                let n = usize::from(self.u16()?);
                let other = self.take(n)?.to_vec();
                Rdata::Tsig(Tsig {
                    algorithm,
                    time: (u64::from(hi) << 32) | u64::from(lo),
                    fudge,
                    mac,
                    original_id,
                    error,
                    other,
                })
            }
            rtype::OPT => {
                let mut opts = Vec::new();
                while self.at < self.b.len() {
                    let code = self.u16()?;
                    let n = usize::from(self.u16()?);
                    opts.push((code, self.take(n)?.to_vec()));
                }
                Rdata::Opt(opts)
            }
            _ => Rdata::Unknown(self.rest()),
        })
    }
}

/// A name at `at` in `b`: the name and the offset after it in place
/// (a pointer counts two bytes).
pub fn read_name(b: &[u8], at: usize) -> R<(Name, usize)> {
    let mut labels = Vec::new();
    let mut pos = at;
    let mut end = None;
    let mut wire = 1usize;
    let mut jumps = 0;
    loop {
        let len = *b.get(pos).ok_or(WireError::Truncated)?;
        match len & 0xc0 {
            0x00 => {
                if len == 0 {
                    pos += 1;
                    break;
                }
                let l = usize::from(len);
                let label = b.get(pos + 1..pos + 1 + l).ok_or(WireError::Truncated)?;
                wire += l + 1;
                if wire > MAX_WIRE {
                    return Err(WireError::BadName);
                }
                labels.push(label.to_vec());
                pos += 1 + l;
            }
            0xc0 => {
                let lo = *b.get(pos + 1).ok_or(WireError::Truncated)?;
                let target = (usize::from(len & 0x3f) << 8) | usize::from(lo);
                if target >= pos {
                    return Err(WireError::PointerLoop);
                }
                jumps += 1;
                if jumps > 127 {
                    return Err(WireError::PointerLoop);
                }
                if end.is_none() {
                    end = Some(pos + 2);
                }
                pos = target;
            }
            _ => return Err(WireError::BadName),
        }
    }
    let name = Name::from_labels(labels)?;
    Ok((name, end.unwrap_or(pos)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dns::types::rcode;

    fn n(s: &str) -> Name {
        Name::parse(s).unwrap()
    }

    #[test]
    fn a_query_encodes_as_rfc1035_says() {
        let q = Message::query(0x1234, n("a.bc"), rtype::A, class::IN, true);
        let b = q.encode().unwrap();
        assert_eq!(
            b,
            [
                0x12, 0x34, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0, 1, b'a', 2, b'b', b'c', 0, 0, 1, 0,
                1
            ]
        );
        assert_eq!(Message::parse(&b).unwrap(), q);
    }

    #[test]
    fn every_type_round_trips() {
        let owner = n("x.example.com");
        let datas = vec![
            (rtype::A, Rdata::A(Ipv4Addr::new(10, 0, 0, 1))),
            (rtype::AAAA, Rdata::Aaaa("2001:db8::1".parse().unwrap())),
            (rtype::NS, Rdata::Name(n("ns1.example.com"))),
            (
                rtype::SOA,
                Rdata::Soa {
                    mname: n("ns1.example.com"),
                    rname: n("hostmaster.example.com"),
                    serial: 1,
                    refresh: 2,
                    retry: 3,
                    expire: 4,
                    minimum: 5,
                },
            ),
            (rtype::MX, Rdata::NumName(10, n("mail.example.com"))),
            (
                rtype::TXT,
                Rdata::Strings(vec![b"v=spf1 -all".to_vec(), Vec::new()]),
            ),
            (
                rtype::HINFO,
                Rdata::Strings(vec![b"cpu".to_vec(), b"os".to_vec()]),
            ),
            (
                rtype::SRV,
                Rdata::Srv {
                    priority: 0,
                    weight: 5,
                    port: 389,
                    target: n("ldap.example.com"),
                },
            ),
            (
                rtype::NAPTR,
                Rdata::Naptr {
                    order: 1,
                    preference: 2,
                    flags: b"S".to_vec(),
                    services: b"SIP+D2U".to_vec(),
                    regexp: Vec::new(),
                    replacement: n("_sip._udp.example.com"),
                },
            ),
            (
                rtype::DS,
                Rdata::Ds {
                    key_tag: 1,
                    algorithm: 8,
                    digest_type: 2,
                    digest: vec![0xab; 32],
                },
            ),
            (
                rtype::NSEC,
                Rdata::Nsec {
                    next: n("y.example.com"),
                    types: vec![rtype::A, rtype::RRSIG, rtype::NSEC, rtype::CAA],
                },
            ),
            (
                rtype::CAA,
                Rdata::Caa {
                    flags: 0,
                    tag: b"issue".to_vec(),
                    value: b"ca.example.net".to_vec(),
                },
            ),
            (65280, Rdata::Unknown(vec![1, 2, 3])),
        ];
        for (t, d) in datas {
            let mut m = Message::default();
            m.header.qr = true;
            m.answers.push(Record::new(owner.clone(), t, 300, d));
            let b = m.encode().unwrap();
            assert_eq!(Message::parse(&b).unwrap(), m, "{}", rtype::name(t));
        }
    }

    #[test]
    fn edns_and_rcode() {
        let mut m = Message::default();
        m.header.rcode = 0;
        m.additional.push(
            Edns {
                udp_size: 1232,
                ext_rcode: 1,
                version: 0,
                dnssec_ok: true,
                flags: 0,
                options: vec![(3, Vec::new())],
            }
            .record(),
        );
        let b = m.encode().unwrap();
        let back = Message::parse(&b).unwrap();
        let e = back.edns().unwrap();
        assert_eq!(e.udp_size, 1232);
        assert!(e.dnssec_ok);
        assert_eq!(back.rcode(), rcode::BADVERS);
    }

    #[test]
    fn compressed_names_decode_and_loops_fail() {
        // Header, question www.example.com A, answer at a pointer.
        let mut b = vec![0, 1, 0x81, 0x80, 0, 1, 0, 1, 0, 0, 0, 0];
        b.extend_from_slice(b"\x03www\x07example\x03com\x00\x00\x01\x00\x01");
        b.extend_from_slice(&[0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 10, 0, 0, 1]);
        let m = Message::parse(&b).unwrap();
        assert_eq!(m.answers[0].name.to_string(), "www.example.com.");
        let mut bad = vec![0, 1, 0x81, 0x80, 0, 1, 0, 0, 0, 0, 0, 0];
        bad.extend_from_slice(&[0xc0, 12, 0, 1, 0, 1]);
        assert_eq!(Message::parse(&bad), Err(WireError::PointerLoop));
        assert_eq!(Message::parse(&[0; 5]), Err(WireError::Truncated));
    }

    #[test]
    fn best_effort_keeps_what_reads() {
        let mut m = Message::default();
        m.answers.push(Record::new(
            n("a"),
            rtype::A,
            1,
            Rdata::A(Ipv4Addr::LOCALHOST),
        ));
        m.answers.push(Record::new(
            n("b"),
            rtype::A,
            1,
            Rdata::A(Ipv4Addr::LOCALHOST),
        ));
        let mut b = m.encode().unwrap();
        b.truncate(b.len() - 2);
        assert!(Message::parse(&b).is_err());
        let (part, err) = Message::parse_best_effort(&b).unwrap();
        assert_eq!(part.answers.len(), 1);
        assert!(err.is_some());
    }
}
