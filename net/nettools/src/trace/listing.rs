// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The `TRCCNN SET(*OFF)` listing (132 columns), spooled to `QSYSPRT`
//! or written to the `TOSTMF` stream file: the table's attributes as
//! labelled values, then a line per record (number, sent or received,
//! length, time, what it is: the link of a frame, the job and the
//! addresses of TLS data) followed by a frame's decoded headers and the
//! data in hex with its characters in `CCSID`, cut to `FMTDTA` bytes.
//! No trace was run on an oracle, so the layout is QS/400's reading of
//! the shape of IBM's (NEEDS-CODY: a `TRCCNN SET(*OFF)` listing from
//! the primary to set it against).

use std::fmt::Write as _;

use super::cnn::{Kind, Rec, Status, Table};
use crate::cmntrc::frame;
use crate::cmntrc::report::{civil, frame_lines, hexs, label};

/// How the listing is made: `FMTDTA` (`None` is `*CALC`, every byte)
/// and `CCSID` of the characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    /// Bytes of each record's data shown.
    pub fmtdta: Option<u32>,
    /// The characters' CCSID.
    pub ccsid: u16,
}

impl Default for Format {
    fn default() -> Self {
        Self {
            fmtdta: None,
            ccsid: 37,
        }
    }
}

/// Whether the characters of `ccsid` can be shown: a single-byte
/// CCSID this system converts.
pub fn shows(ccsid: u16) -> bool {
    ccsid::conv::Codec::of(ccsid)
        .ok()
        .flatten()
        .is_some_and(|c| {
            !c.is_mixed()
                && ccsid::conv::to_string(ccsid, &[0x41]).is_ok_and(|s| s.chars().count() == 1)
        })
}

fn shown(b: u8, ccsid: u16) -> char {
    ccsid::conv::to_string(ccsid, &[b])
        .ok()
        .and_then(|s| s.chars().next())
        .filter(|c| !c.is_control() && *c != '\u{fffd}')
        .unwrap_or('.')
}

fn dump(out: &mut Vec<String>, b: &[u8], ccsid: u16) {
    for (i, chunk) in b.chunks(16).enumerate() {
        let mut words = String::new();
        for (j, w) in chunk.chunks(4).enumerate() {
            if j > 0 {
                words.push(' ');
            }
            words.push_str(&hexs(w));
        }
        let chars: String = chunk.iter().map(|x| shown(*x, ccsid)).collect();
        let head = if i == 0 { "Data" } else { "" };
        out.push(format!(
            "{:22}{head:<7}{:04X}  {words:<35}  *{chars}*",
            "",
            i * 16
        ));
    }
}

fn record(out: &mut Vec<String>, n: u64, r: &Rec, fmt: Format, offset: i64) {
    let (_, time) = civil(r.time, offset);
    let what = match &r.kind {
        Kind::Frame { link } => format!("IP   {link}"),
        Kind::Tls { job, local, remote } => format!("SSL  {job}  {local}  {remote}"),
    };
    out.push(
        format!(
            "{n:>7}  {:^3}  {:>6}  {time}  {what}",
            if r.sent { "S" } else { "R" },
            r.len
        )
        .trim_end()
        .to_string(),
    );
    let data: &[u8] = match &r.kind {
        Kind::Frame { .. } => match frame::parse(&r.data) {
            Some(f) => {
                frame_lines(out, &f);
                &r.data[f.payload.min(r.data.len())..]
            }
            None => &r.data,
        },
        Kind::Tls { .. } => &r.data,
    };
    let keep = fmt
        .fmtdta
        .map_or(data.len(), |n| data.len().min(n as usize));
    if keep > 0 {
        dump(out, &data[..keep], fmt.ccsid);
    }
}

/// The listing of table `t`; `offset` shifts times to local time.
pub fn listing(t: &Table, fmt: Format, offset: i64) -> Vec<String> {
    let (sd, st) = civil(t.started, offset);
    let end = t.ended.map_or_else(
        || "*ACTIVE".to_string(),
        |e| {
            let (d, t) = civil(e, offset);
            format!("{d} {t}")
        },
    );
    let types: Vec<&str> = t.types.iter().map(|x| x.name()).collect();
    let f = &t.filter;
    let ports = |p: Option<(u16, u16)>| match p {
        None => "*ALL".to_string(),
        Some((a, b)) if a == b => a.to_string(),
        Some((a, b)) => format!("{a}-{b}"),
    };
    let mut out = vec![
        format!("Trace Connection  {}", t.name),
        String::new(),
        label("Trace table", &t.name),
        label("Trace type", &types.join(" ")),
        label("Started by", &format!("{}  {}", t.user, t.job)),
        label("Start date/time", &format!("{sd} {st}")),
        label("End date/time", &end),
        label(
            "Status",
            match t.status {
                Status::Active => "Active",
                Status::Stopped => "Stopped when full",
                Status::Failed => "Failed",
            },
        ),
        label("Size (bytes)", &t.size.to_string()),
        label("Trace full", if t.wrap { "*WRAP" } else { "*STOPTRC" }),
        label("Protocol", f.protocol.map_or("*ALL", |p| p.name())),
        label("Local port", &ports(f.local_port)),
        label("Remote port", &ports(f.remote_port)),
        label(
            "Local IP address",
            &f.local.map_or_else(|| "*ALL".into(), |a| a.to_string()),
        ),
        label(
            "Remote IP address",
            &f.remote.map_or_else(|| "*ALL".into(), |a| a.to_string()),
        ),
        label("Line description", f.line.as_deref().unwrap_or("*ALL")),
        label(
            "Data formatted (bytes)",
            &fmt.fmtdta.map_or_else(|| "*CALC".into(), |n| n.to_string()),
        ),
        label("Coded character set", &fmt.ccsid.to_string()),
        label("Records kept", &t.records.len().to_string()),
        label("Records not selected", &t.dropped.to_string()),
    ];
    if let Some(why) = &t.failure {
        out.push(label("Failure", why));
    }
    out.push(String::new());
    let mut h = String::new();
    let _ = write!(
        h,
        "{:>7}  {:^3}  {:>6}  {:<15}  Type and source",
        "Record", "S/R", "Length", "Time"
    );
    out.push(h);
    let first = t.first_number();
    for (i, r) in t.records.iter().enumerate() {
        record(&mut out, first + i as u64, r, fmt, offset);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::cnn::{Table, TrcType};
    use crate::trace::filter::{Filter, tests::ipv4};

    fn table() -> Table {
        let mut t = Table::new(
            "T1",
            vec![TrcType::Ip, TrcType::Ssl],
            true,
            1 << 20,
            Filter::default(),
            "QSECOFR",
            "000123/QSECOFR/QPADEV0001",
            1_700_000_000_000_000,
        );
        let mut f = ipv4(6, [10, 0, 0, 1], 40000, [10, 0, 0, 2], 21);
        f.extend_from_slice(b"USER anonymous\r\n");
        let len = u32::try_from(f.len()).unwrap();
        t.frame(1_700_000_000_500_000, true, "eth0", None, &f, len);
        t.tls(
            1_700_000_001_000_000,
            false,
            "000200/QTCP/QTFTP00001",
            "10.0.0.1:990".parse().unwrap(),
            "10.0.0.2:50000".parse().unwrap(),
            b"PASS secret",
        );
        t.ended = Some(1_700_000_002_000_000);
        t
    }

    #[test]
    fn lists_frames_and_tls_data() {
        let l = listing(
            &table(),
            Format {
                fmtdta: None,
                ccsid: 819,
            },
            0,
        );
        assert!(l[0].starts_with("Trace Connection  T1"));
        assert!(l.iter().any(|x| x.contains("*IP *SSL")));
        let at = l.iter().position(|x| x.contains("IP   eth0")).unwrap();
        assert!(l[at].trim_start().starts_with("1   S"));
        assert!(l.iter().any(|x| x.contains("TCP    Source port: 40000")));
        assert!(l.iter().any(|x| x.contains("*USER anonymous..*")));
        assert!(
            l.iter()
                .any(|x| x.contains("SSL  000200/QTCP/QTFTP00001  10.0.0.1:990"))
        );
        assert!(l.iter().any(|x| x.contains("*PASS secret*")));
    }

    #[test]
    fn fmtdta_cuts_and_ccsid_reads() {
        let l = listing(
            &table(),
            Format {
                fmtdta: Some(4),
                ccsid: 819,
            },
            0,
        );
        assert!(l.iter().any(|x| x.contains("*USER*")));
        assert!(l.iter().any(|x| x.contains("*PASS*")));
        let l = listing(&table(), Format::default(), 0);
        assert!(!l.iter().any(|x| x.contains("*PASS secret*")));
        assert!(shows(37) && shows(819) && !shows(65535));
    }
}
