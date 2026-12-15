// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The numbers of the protocol by name: record types, classes, response
//! codes, operation codes and the DNSSEC algorithms, with the mnemonics
//! the tools print (`A`, `IN`, `NXDOMAIN`).

/// Record types.
pub mod rtype {
    /// An IPv4 address.
    pub const A: u16 = 1;
    /// A name server.
    pub const NS: u16 = 2;
    /// A canonical name.
    pub const CNAME: u16 = 5;
    /// The start of a zone of authority.
    pub const SOA: u16 = 6;
    /// A domain name pointer.
    pub const PTR: u16 = 12;
    /// Host information.
    pub const HINFO: u16 = 13;
    /// A mail exchanger.
    pub const MX: u16 = 15;
    /// Text.
    pub const TXT: u16 = 16;
    /// A responsible person.
    pub const RP: u16 = 17;
    /// An AFS database.
    pub const AFSDB: u16 = 18;
    /// An IPv6 address.
    pub const AAAA: u16 = 28;
    /// A location.
    pub const LOC: u16 = 29;
    /// A service location.
    pub const SRV: u16 = 33;
    /// A naming authority pointer.
    pub const NAPTR: u16 = 35;
    /// A key exchanger.
    pub const KX: u16 = 36;
    /// A certificate.
    pub const CERT: u16 = 37;
    /// A delegation name.
    pub const DNAME: u16 = 39;
    /// The EDNS pseudo-record.
    pub const OPT: u16 = 41;
    /// A delegation signer.
    pub const DS: u16 = 43;
    /// An SSH key fingerprint.
    pub const SSHFP: u16 = 44;
    /// A signature over a record set.
    pub const RRSIG: u16 = 46;
    /// The next secure name.
    pub const NSEC: u16 = 47;
    /// A zone key.
    pub const DNSKEY: u16 = 48;
    /// The next secure name, hashed.
    pub const NSEC3: u16 = 50;
    /// The hashing parameters of `NSEC3`.
    pub const NSEC3PARAM: u16 = 51;
    /// A TLS certificate association.
    pub const TLSA: u16 = 52;
    /// A child's copy of its `DS`.
    pub const CDS: u16 = 59;
    /// A child's copy of its `DNSKEY`.
    pub const CDNSKEY: u16 = 60;
    /// A service binding.
    pub const SVCB: u16 = 64;
    /// An HTTPS service binding.
    pub const HTTPS: u16 = 65;
    /// The sender policy framework (as text).
    pub const SPF: u16 = 99;
    /// A transaction signature.
    pub const TSIG: u16 = 250;
    /// An incremental zone transfer.
    pub const IXFR: u16 = 251;
    /// A whole zone transfer.
    pub const AXFR: u16 = 252;
    /// Every type.
    pub const ANY: u16 = 255;
    /// A uniform resource identifier.
    pub const URI: u16 = 256;
    /// A certification authority authorization.
    pub const CAA: u16 = 257;

    /// Types by mnemonic.
    pub const NAMES: &[(&str, u16)] = &[
        ("A", A),
        ("NS", NS),
        ("CNAME", CNAME),
        ("SOA", SOA),
        ("PTR", PTR),
        ("HINFO", HINFO),
        ("MX", MX),
        ("TXT", TXT),
        ("RP", RP),
        ("AFSDB", AFSDB),
        ("AAAA", AAAA),
        ("LOC", LOC),
        ("SRV", SRV),
        ("NAPTR", NAPTR),
        ("KX", KX),
        ("CERT", CERT),
        ("DNAME", DNAME),
        ("OPT", OPT),
        ("DS", DS),
        ("SSHFP", SSHFP),
        ("RRSIG", RRSIG),
        ("NSEC", NSEC),
        ("DNSKEY", DNSKEY),
        ("NSEC3", NSEC3),
        ("NSEC3PARAM", NSEC3PARAM),
        ("TLSA", TLSA),
        ("CDS", CDS),
        ("CDNSKEY", CDNSKEY),
        ("SVCB", SVCB),
        ("HTTPS", HTTPS),
        ("SPF", SPF),
        ("TSIG", TSIG),
        ("IXFR", IXFR),
        ("AXFR", AXFR),
        ("ANY", ANY),
        ("URI", URI),
        ("CAA", CAA),
    ];

    /// The mnemonic of a type (`TYPEn` when it has none).
    #[must_use]
    pub fn name(t: u16) -> String {
        NAMES
            .iter()
            .find(|(_, n)| *n == t)
            .map_or_else(|| format!("TYPE{t}"), |(s, _)| (*s).to_string())
    }

    /// The type of a mnemonic, in any case (`TYPEn` too).
    #[must_use]
    pub fn parse(s: &str) -> Option<u16> {
        let up = s.to_ascii_uppercase();
        if let Some(n) = up.strip_prefix("TYPE")
            && !n.is_empty()
        {
            return n.parse().ok();
        }
        NAMES.iter().find(|(n, _)| *n == up).map(|(_, t)| *t)
    }
}

/// Classes.
pub mod class {
    /// The internet.
    pub const IN: u16 = 1;
    /// Chaos.
    pub const CH: u16 = 3;
    /// Hesiod.
    pub const HS: u16 = 4;
    /// `NONE` (updates: delete one record).
    pub const NONE: u16 = 254;
    /// `ANY` (questions; updates: delete a set).
    pub const ANY: u16 = 255;

    /// Classes by mnemonic.
    pub const NAMES: &[(&str, u16)] = &[
        ("IN", IN),
        ("CH", CH),
        ("HS", HS),
        ("NONE", NONE),
        ("ANY", ANY),
    ];

    /// The mnemonic of a class (`CLASSn` when it has none).
    #[must_use]
    pub fn name(c: u16) -> String {
        NAMES
            .iter()
            .find(|(_, n)| *n == c)
            .map_or_else(|| format!("CLASS{c}"), |(s, _)| (*s).to_string())
    }

    /// The class of a mnemonic, in any case (`CLASSn` too).
    #[must_use]
    pub fn parse(s: &str) -> Option<u16> {
        let up = s.to_ascii_uppercase();
        if let Some(n) = up.strip_prefix("CLASS")
            && !n.is_empty()
        {
            return n.parse().ok();
        }
        if up == "CHAOS" {
            return Some(CH);
        }
        if up == "HESIOD" {
            return Some(HS);
        }
        NAMES.iter().find(|(n, _)| *n == up).map(|(_, c)| *c)
    }
}

/// Response codes, the extended ones (EDNS, TSIG) too.
pub mod rcode {
    /// No error.
    pub const NOERROR: u16 = 0;
    /// The server could not parse the query.
    pub const FORMERR: u16 = 1;
    /// The server failed.
    pub const SERVFAIL: u16 = 2;
    /// The name does not exist.
    pub const NXDOMAIN: u16 = 3;
    /// Not implemented.
    pub const NOTIMP: u16 = 4;
    /// Refused.
    pub const REFUSED: u16 = 5;
    /// A name exists that should not (update prerequisite).
    pub const YXDOMAIN: u16 = 6;
    /// A record set exists that should not.
    pub const YXRRSET: u16 = 7;
    /// A record set does not exist that should.
    pub const NXRRSET: u16 = 8;
    /// Not authoritative for the zone.
    pub const NOTAUTH: u16 = 9;
    /// A name is not in the zone.
    pub const NOTZONE: u16 = 10;
    /// A bad EDNS version, or (TSIG) a bad signature.
    pub const BADVERS: u16 = 16;
    /// TSIG: the key is not known.
    pub const BADKEY: u16 = 17;
    /// TSIG: the signature's time is out of the window.
    pub const BADTIME: u16 = 18;
    /// TSIG: the signature is truncated too far.
    pub const BADTRUNC: u16 = 22;
    /// A bad or missing server cookie.
    pub const BADCOOKIE: u16 = 23;

    /// The mnemonic of a code.
    #[must_use]
    pub fn name(c: u16) -> String {
        match c {
            NOERROR => "NOERROR",
            FORMERR => "FORMERR",
            SERVFAIL => "SERVFAIL",
            NXDOMAIN => "NXDOMAIN",
            NOTIMP => "NOTIMP",
            REFUSED => "REFUSED",
            YXDOMAIN => "YXDOMAIN",
            YXRRSET => "YXRRSET",
            NXRRSET => "NXRRSET",
            NOTAUTH => "NOTAUTH",
            NOTZONE => "NOTZONE",
            BADVERS => "BADVERS",
            BADKEY => "BADKEY",
            BADTIME => "BADTIME",
            BADTRUNC => "BADTRUNC",
            BADCOOKIE => "BADCOOKIE",
            n => return format!("RCODE{n}"),
        }
        .to_string()
    }

    /// The mnemonic of a TSIG error field (16 is `BADSIG` there).
    #[must_use]
    pub fn tsig_name(c: u16) -> String {
        if c == BADVERS {
            return "BADSIG".to_string();
        }
        name(c)
    }
}

/// Operation codes.
pub mod opcode {
    /// A standard query.
    pub const QUERY: u8 = 0;
    /// An inverse query (obsolete).
    pub const IQUERY: u8 = 1;
    /// A server status request.
    pub const STATUS: u8 = 2;
    /// A zone change notice.
    pub const NOTIFY: u8 = 4;
    /// A dynamic update.
    pub const UPDATE: u8 = 5;

    /// The mnemonic of an operation.
    #[must_use]
    pub fn name(o: u8) -> String {
        match o {
            QUERY => "QUERY",
            IQUERY => "IQUERY",
            STATUS => "STATUS",
            NOTIFY => "NOTIFY",
            UPDATE => "UPDATE",
            n => return format!("RESERVED{n}"),
        }
        .to_string()
    }
}

/// EDNS option codes.
pub mod ednsopt {
    /// The name server identifier.
    pub const NSID: u16 = 3;
    /// The client subnet.
    pub const ECS: u16 = 8;
    /// A cookie.
    pub const COOKIE: u16 = 10;
    /// Padding.
    pub const PADDING: u16 = 12;
    /// An extended error.
    pub const EDE: u16 = 15;
}
