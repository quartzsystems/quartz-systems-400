// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The SNMP log's entries (docs/SNMP.md §7): journal `QUSRSYS/QSNMP`,
//! code `M`, type `SN`, the entry-specific data in `QATOSLOG`'s layout
//! after its heading; and the `DSPJRN` outfile records of the two model
//! files (`*TYPE1` to `*TYPE3` as `QATOSLOG`, `*TYPE4` and `*TYPE5` as
//! `QATOSLO4`).

use dds::{PfDefinition, RecordFormat};
use qsname::Name;

/// The journal.
pub const JOURNAL: &str = "QSNMP";
/// The first receiver; the next are `QSNMP0002` on.
pub const FIRST_RECEIVER: &str = "QSNMP0001";
/// The journal code.
pub const CODE: u8 = b'M';
/// The entry type.
pub const KIND: [u8; 2] = *b"SN";
/// `QATOSLOG`'s heading: the bytes before the entry-specific data.
pub const HEADING: usize = 125;
/// The entry-specific data's length.
pub const ESD: usize = 237;

/// What an entry records.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogType {
    /// A get, get-next or get-bulk (`LOGGET`).
    #[default]
    Get,
    /// A set (`LOGSET`).
    Set,
    /// A trap the agent sent (`LOGTRP`).
    TrapSent,
    /// A trap the trap manager received (`STRTRPMGR LOGTRP`).
    TrapReceived,
    /// A request that failed authentication.
    AuthFailure,
}

impl LogType {
    /// Its `SNTYPE` character.
    #[must_use]
    pub fn code(self) -> char {
        match self {
            Self::Get => 'G',
            Self::Set => 'S',
            Self::TrapSent => 'T',
            Self::TrapReceived => 'R',
            Self::AuthFailure => 'A',
        }
    }
}

/// One entry's fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogFields {
    /// `SNTYPE`.
    pub kind: LogType,
    /// `SNCOMM`: the community (v1, v2c).
    pub community: String,
    /// The peer's address (`SNIPAD` for IPv4, `SNFMTA` as text).
    pub address: Option<std::net::IpAddr>,
    /// `SNERST`: the response's `error-status`.
    pub error_status: i32,
    /// `SNERIX`: the response's `error-index`.
    pub error_index: i32,
    /// `SNTRAP`: a v1 generic trap.
    pub generic: Option<i32>,
    /// `SNSPTR`: a v1 specific trap.
    pub specific: Option<i32>,
    /// `SNOBDE`: the first object named (or the trap's OID), dotted.
    pub object: String,
    /// `SNV3US`: the v3 user.
    pub user: String,
    /// `SNSECLV`: `NONE`, `AUTH`, `PRIV` (v3).
    pub level: String,
    /// `SNMSGER`: why authentication failed (`USER`, `DGST`, `TIME`,
    /// `ENG`, `LVL`, `PRIV`, `COMM`).
    pub msg_error: String,
    /// `SNENGID`: the engine named (v3).
    pub engine_id: Vec<u8>,
}

fn compile(name: &str) -> Result<PfDefinition, String> {
    let src = super::MODELS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, s)| *s)
        .ok_or_else(|| format!("{name} is not an SNMP model file"))?;
    super::compile(name, src)
}

/// `QATOSLOG` (`four` false) or `QATOSLO4`, compiled.
///
/// # Errors
/// The DDS does not compile.
pub fn definition(four: bool) -> Result<PfDefinition, String> {
    compile(if four { "QATOSLO4" } else { "QATOSLOG" })
}

fn offset(fmt: &RecordFormat, field: &str) -> Result<usize, String> {
    let n = Name::parse(field).map_err(|e| e.to_string())?;
    fmt.field(&n)
        .and_then(|(_, f)| usize::try_from(f.offset).ok())
        .ok_or_else(|| format!("{field} is not in {}", fmt.name))
}

/// One character of `error-status`: `0` to `9`, then `A` on (its value
/// in base 36).
fn status_char(s: i32) -> char {
    u32::try_from(s)
        .ok()
        .and_then(|v| char::from_digit(v, 36))
        .map_or('?', |c| c.to_ascii_uppercase())
}

/// The entry-specific data of `f`.
///
/// # Errors
/// The model file does not compile or a field does not take its value.
pub fn entry_data(f: &LogFields) -> Result<Vec<u8>, String> {
    let def = definition(false)?;
    let ip = match f.address {
        Some(std::net::IpAddr::V4(a)) => {
            let o = a.octets();
            format!("{:03}{:03}{:03}{:03}", o[0], o[1], o[2], o[3])
        }
        _ => String::new(),
    };
    let row: acg::Row = vec![
        ("SNTYPE", f.kind.code().to_string()),
        ("SNCOMM", f.community.chars().take(20).collect()),
        ("SNIPAD", ip),
        ("SNERST", status_char(f.error_status).to_string()),
        ("SNERIX", format!("{:04}", f.error_index.clamp(0, 9999))),
        (
            "SNTRAP",
            f.generic
                .map(|g| status_char(g).to_string())
                .unwrap_or_default(),
        ),
        (
            "SNSPTR",
            f.specific
                .map(|s| format!("{:04}", s.clamp(0, 9999)))
                .unwrap_or_default(),
        ),
        ("SNOBDE", f.object.chars().take(75).collect()),
        (
            "SNFMTA",
            f.address.map(|a| a.to_string()).unwrap_or_default(),
        ),
        ("SNV3US", f.user.chars().take(32).collect()),
        ("SNSECLV", f.level.chars().take(4).collect()),
        ("SNMSGER", f.msg_error.chars().take(4).collect()),
        ("SNENGLN", f.engine_id.len().min(32).to_string()),
    ];
    let mut rec = acg::encode(&def.format, &row)?;
    // The engine ID is bytes, not text.
    let at = offset(&def.format, "SNENGID")?;
    let id = &f.engine_id[..f.engine_id.len().min(32)];
    rec[at..at + id.len()].copy_from_slice(id);
    rec[at + id.len()..at + 32].fill(0);
    Ok(rec.split_off(HEADING))
}

/// A journal entry's heading as the outfile shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Heading {
    /// The sequence number.
    pub seq: u64,
    /// The journal code.
    pub code: u8,
    /// The entry type.
    pub kind: [u8; 2],
    /// When, in local Unix seconds.
    pub at: i64,
    /// The job's date format (`*YMD`).
    pub datfmt: String,
}

/// A `DSPJRN` outfile record of `fmt` (`QATOSLOG` or `QATOSLO4`): the
/// heading, then `data` at `SNTYPE`.
///
/// # Errors
/// A field does not take its value.
pub fn outfile_record(fmt: &RecordFormat, h: &Heading, data: &[u8]) -> Result<Vec<u8>, String> {
    let at = offset(fmt, "SNTYPE")?;
    let four = offset(fmt, "SNTSTP").is_ok();
    let (y, m, d, hh, mi, ss) = acg::civil(h.at);
    let mut row: acg::Row = vec![
        ("SNENTL", (at + data.len()).min(99_999).to_string()),
        ("SNSEQN", (h.seq % 10_000_000_000).to_string()),
        ("SNCODE", char::from(h.code).to_string()),
        ("SNENTT", String::from_utf8_lossy(&h.kind).into_owned()),
    ];
    if four {
        row.push((
            "SNTSTP",
            format!("{y:04}-{m:02}-{d:02}-{hh:02}.{mi:02}.{ss:02}.000000"),
        ));
        row.push(("SNESDL", data.len().to_string()));
    } else {
        row.push(("SNDATE", acg::short_date(h.at, &h.datfmt)));
        row.push(("SNTIME", acg::hms(h.at)));
    }
    let mut rec = acg::encode(fmt, &row)?;
    let take = data.len().min(rec.len().saturating_sub(at));
    rec[at..at + take].copy_from_slice(&data[..take]);
    Ok(rec)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(b: &[u8]) -> String {
        ccsid::from_ebcdic(b)
    }

    #[test]
    fn entries_in_qatoslog_layout() {
        let f = LogFields {
            kind: LogType::Set,
            community: "private".into(),
            address: Some("192.0.2.17".parse().unwrap()),
            error_status: 17,
            error_index: 2,
            object: "1.3.6.1.2.1.1.4.0".into(),
            engine_id: vec![0x80, 0, 0x7e, 0xd9, 4, b'Q'],
            ..LogFields::default()
        };
        let d = entry_data(&f).unwrap();
        assert_eq!(d.len(), ESD);
        assert_eq!(text(&d[..1]), "S");
        assert_eq!(text(&d[1..21]).trim_end(), "private");
        assert_eq!(text(&d[21..33]), "192000002017");
        assert_eq!(text(&d[33..34]), "H");
        assert_eq!(text(&d[34..38]), "0002");
        assert_eq!(text(&d[118..163]).trim_end(), "192.0.2.17");
        assert_eq!(&d[203..205], &6u16.to_be_bytes());
        assert_eq!(&d[205..211], &[0x80, 0, 0x7e, 0xd9, 4, b'Q']);

        let h = Heading {
            seq: 42,
            code: CODE,
            kind: KIND,
            at: 1_800_000_000,
            datfmt: "*YMD".into(),
        };
        let def = definition(false).unwrap();
        let r = outfile_record(&def.format, &h, &d).unwrap();
        assert_eq!(r.len(), HEADING + ESD);
        assert_eq!(text(&r[..4]), "0036"); // zoned: the sign in the last byte
        assert_eq!(text(&r[15..18]), "MSN");
        assert_eq!(&r[125..], &d[..]);
        let def4 = definition(true).unwrap();
        let r4 = outfile_record(&def4.format, &h, &d).unwrap();
        let at = offset(&def4.format, "SNTYPE").unwrap();
        assert_eq!(&r4[at..at + ESD], &d[..]);
        assert!(text(&r4[18..44]).starts_with("2027-01-15-"));
    }
}
