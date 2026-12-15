// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! What `dig` prints of a message: the header lines, the `OPT`
//! pseudosection, the question and the record sections in master-file
//! form, the statistics. QSH's `dig` and `host -v` and the `DIG` and
//! `HOST` commands all print through here; [`Style`] says whether the
//! columns are BIND's tab stops (24, 32, 40, 48) or QSH's fixed tabs.

use std::fmt::Write as _;

use super::text::{Layout, rdata_with};
use super::types::{class, ednsopt, opcode, rcode, rtype};
use super::wire::{Message, Rdata, Record};

/// How record lines are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// QSH's `dig`: one tab between fields, two before the question's
    /// class.
    Fixed,
    /// BIND's: fields at tab stops; `+multiline` at closer stops.
    Columns,
}

/// One record as printed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// The owner, absolute.
    pub name: String,
    /// Time to live.
    pub ttl: u32,
    /// The class mnemonic.
    pub class: String,
    /// The type mnemonic.
    pub rtype: String,
    /// The data in presentation form.
    pub data: String,
}

/// The `OPT` pseudosection's lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OptView {
    /// The version.
    pub version: u8,
    /// `do` and other flags.
    pub flags: Vec<String>,
    /// The UDP size.
    pub udp: u16,
    /// The option lines (`; NSID: ...`).
    pub options: Vec<String>,
}

/// A message as `dig` prints it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    /// The operation's mnemonic.
    pub opcode: String,
    /// The response code's mnemonic.
    pub status: String,
    /// The identifier.
    pub id: u16,
    /// The flags set.
    pub flags: Vec<String>,
    /// The section counts.
    pub counts: [usize; 4],
    /// The `OPT` record.
    pub opt: Option<OptView>,
    /// The question: name (absolute), class, type.
    pub question: Vec<(String, String, String)>,
    /// The answer section.
    pub answer: Vec<Line>,
    /// The authority section.
    pub authority: Vec<Line>,
    /// The additional section, `OPT` left out.
    pub additional: Vec<Line>,
}

/// Which parts of a message to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Show {
    /// The `;;` comment lines (header, section titles).
    pub comments: bool,
    /// The question section.
    pub question: bool,
    /// The answer section.
    pub answer: bool,
    /// The authority section.
    pub authority: bool,
    /// The additional section.
    pub additional: bool,
    /// The class in record lines.
    pub class: bool,
    /// The TTL in record lines.
    pub ttl: bool,
    /// Long records over several lines.
    pub multiline: bool,
}

impl Show {
    /// Everything.
    #[must_use]
    pub fn all() -> Self {
        Self {
            comments: true,
            question: true,
            answer: true,
            authority: true,
            additional: true,
            class: true,
            ttl: true,
            multiline: false,
        }
    }
}

/// A record as a [`Line`].
#[must_use]
pub fn line_of(r: &Record, layout: Layout) -> Line {
    Line {
        name: r.name.to_string(),
        ttl: r.ttl,
        class: class::name(r.class),
        rtype: rtype::name(r.rtype),
        data: rdata_with(r.rtype, &r.data, layout),
    }
}

fn option_line(code: u16, data: &[u8]) -> String {
    let hexed = data
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ");
    match code {
        ednsopt::NSID => {
            let text: String = data
                .iter()
                .map(|&b| {
                    if (0x20..0x7f).contains(&b) {
                        char::from(b)
                    } else {
                        '.'
                    }
                })
                .collect();
            format!("; NSID: {hexed} (\"{text}\")")
        }
        ednsopt::COOKIE => format!(
            "; COOKIE: {}",
            data.iter().fold(String::new(), |mut s, b| {
                let _ = write!(s, "{b:02x}");
                s
            })
        ),
        ednsopt::PADDING => format!("; PAD ({} bytes)", data.len()),
        _ => format!("; OPT={code}: {hexed}"),
    }
}

/// A message as a [`View`].
#[must_use]
pub fn view_of(m: &Message, multiline: bool) -> View {
    let layout = Layout {
        split: 56,
        multiline,
    };
    let lines = |v: &[Record]| -> Vec<Line> {
        v.iter()
            .filter(|r| r.rtype != rtype::OPT)
            .map(|r| line_of(r, layout))
            .collect()
    };
    let opt = m.edns().map(|e| {
        let mut flags = Vec::new();
        if e.dnssec_ok {
            flags.push("do".to_string());
        }
        if e.flags != 0 {
            flags.push(format!("; MBZ: 0x{:04x}", e.flags));
        }
        OptView {
            version: e.version,
            flags,
            udp: e.udp_size,
            options: e.options.iter().map(|(c, d)| option_line(*c, d)).collect(),
        }
    });
    View {
        opcode: opcode::name(m.header.opcode),
        status: rcode::name(m.rcode()),
        id: m.header.id,
        flags: m
            .header
            .flag_names()
            .iter()
            .map(ToString::to_string)
            .collect(),
        counts: [
            m.questions.len(),
            m.answers.len(),
            m.authority.len(),
            m.additional.len(),
        ],
        opt,
        question: m
            .questions
            .iter()
            .map(|q| {
                (
                    q.name.to_string(),
                    class::name(q.qclass),
                    rtype::name(q.qtype),
                )
            })
            .collect(),
        answer: lines(&m.answers),
        authority: lines(&m.authority),
        additional: lines(&m.additional),
    }
}

/// BIND's indent: tabs to `to`, or one space past it.
fn indent(s: &mut String, col: &mut usize, to: usize) {
    if *col >= to {
        s.push(' ');
        *col += 1;
        return;
    }
    let tabs = to / 8 - *col / 8;
    if tabs > 0 {
        for _ in 0..tabs {
            s.push('\t');
        }
        let spaces = to % 8;
        s.push_str(&" ".repeat(spaces));
    } else {
        s.push_str(&" ".repeat(to - *col));
    }
    *col = to;
}

/// A record line.
#[must_use]
pub fn record_line(l: &Line, show: &Show, style: Style) -> String {
    match style {
        Style::Fixed => {
            let mut s = l.name.clone();
            if show.ttl {
                let _ = write!(s, "\t{}", l.ttl);
            }
            if show.class {
                let _ = write!(s, "\t{}", l.class);
            }
            let _ = write!(s, "\t{}\t{}", l.rtype, l.data);
            s
        }
        Style::Columns => {
            let (ttl_c, class_c, type_c, data_c) = if show.multiline {
                (24, 24, 24, 32)
            } else {
                (24, 32, 40, 48)
            };
            let mut s = l.name.clone();
            let mut col = s.chars().count();
            if show.ttl {
                indent(&mut s, &mut col, ttl_c);
                let t = l.ttl.to_string();
                col += t.len();
                s.push_str(&t);
            }
            if show.class {
                indent(&mut s, &mut col, class_c);
                col += l.class.len();
                s.push_str(&l.class);
            }
            indent(&mut s, &mut col, type_c);
            col += l.rtype.len();
            s.push_str(&l.rtype);
            indent(&mut s, &mut col, data_c);
            s.push_str(&l.data);
            s
        }
    }
}

fn question_line(q: &(String, String, String), show: Show, style: Style) -> String {
    match style {
        Style::Fixed => format!(";{}\t\t{}\t{}", q.0, q.1, q.2),
        Style::Columns => {
            let mut s = format!(";{}", q.0);
            let mut col = s.chars().count();
            let (class_c, type_c) = if show.multiline { (24, 24) } else { (32, 40) };
            if show.class {
                indent(&mut s, &mut col, class_c);
                col += q.1.len();
                s.push_str(&q.1);
            }
            indent(&mut s, &mut col, type_c);
            s.push_str(&q.2);
            s
        }
    }
}

/// The header lines (`;; ->>HEADER<<- ...` and `;; flags: ...`) and a
/// blank line.
#[must_use]
#[allow(clippy::many_single_char_names)]
pub fn header(v: &View) -> String {
    let mut s = format!(
        ";; ->>HEADER<<- opcode: {}, status: {}, id: {}\n",
        v.opcode, v.status, v.id
    );
    let (q, a, u, x) = if v.opcode == "UPDATE" {
        ("ZONE", "PREREQ", "UPDATE", "ADDITIONAL")
    } else {
        ("QUERY", "ANSWER", "AUTHORITY", "ADDITIONAL")
    };
    let _ = writeln!(
        s,
        ";; flags: {}; {q}: {}, {a}: {}, {u}: {}, {x}: {}\n",
        v.flags.join(" "),
        v.counts[0],
        v.counts[1],
        v.counts[2],
        v.counts[3]
    );
    s
}

/// The header (with comments) and the sections shown.
#[must_use]
pub fn sections(v: &View, show: &Show, style: Style) -> String {
    let mut s = String::new();
    if show.comments {
        s.push_str(&header(v));
        if let Some(o) = &v.opt {
            let _ = writeln!(
                s,
                ";; OPT PSEUDOSECTION:\n; EDNS: version: {}, flags:{}; udp: {}",
                o.version,
                o.flags.iter().fold(String::new(), |mut a, f| {
                    a.push(' ');
                    a.push_str(f);
                    a
                }),
                o.udp
            );
            for l in &o.options {
                let _ = writeln!(s, "{l}");
            }
        }
    }
    let update = v.opcode == "UPDATE";
    if show.question && !v.question.is_empty() {
        if show.comments {
            s.push_str(if update {
                ";; ZONE SECTION:\n"
            } else {
                ";; QUESTION SECTION:\n"
            });
        }
        for q in &v.question {
            s.push_str(&question_line(q, *show, style));
            s.push('\n');
        }
        if show.comments {
            s.push('\n');
        }
    }
    let titles = if update {
        ["PREREQUISITE", "UPDATE", "ADDITIONAL"]
    } else {
        ["ANSWER", "AUTHORITY", "ADDITIONAL"]
    };
    for (on, title, rs) in [
        (show.answer, titles[0], &v.answer),
        (show.authority, titles[1], &v.authority),
        (show.additional, titles[2], &v.additional),
    ] {
        if !on || rs.is_empty() {
            continue;
        }
        if show.comments {
            let _ = writeln!(s, ";; {title} SECTION:");
        }
        for r in rs {
            s.push_str(&record_line(r, show, style));
            s.push('\n');
        }
        if show.comments {
            s.push('\n');
        }
    }
    s
}

/// `+short`: the data of the answers, each on its line; with
/// `identify`, ` from server X in N ms.` after each.
#[must_use]
pub fn short(m: &Message, identify: Option<(&str, u128)>) -> String {
    let mut s = String::new();
    for r in &m.answers {
        s.push_str(&rdata_with(r.rtype, &r.data, Layout::default()));
        if let Some((server, ms)) = identify {
            let _ = write!(s, " from server {server} in {ms} ms.");
        }
        s.push('\n');
    }
    s
}

/// The data of a record (`+short` and `host` print it alone).
#[must_use]
pub fn data_of(r: &Record) -> String {
    match &r.data {
        Rdata::Opt(_) => String::new(),
        d => rdata_with(r.rtype, d, Layout::default()),
    }
}

/// The statistics lines.
#[must_use]
pub fn stats(ms: u128, server: &str, port: u16, when: &str, rcvd: usize) -> String {
    format!(
        ";; Query time: {ms} msec\n;; SERVER: {server}#{port}({server})\n;; WHEN: {when}\n;; MSG SIZE  rcvd: {rcvd}\n\n"
    )
}

/// The `;; WHEN:` text of `unix` seconds at `offset_min` minutes from
/// UTC, as `strftime("%a %b %e %H:%M:%S %Z %Y")` gives it; the zone is
/// `UTC` or its offset.
#[must_use]
pub fn when(unix: u64, offset_min: i32) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let t = i64::try_from(unix).unwrap_or(0) + i64::from(offset_min) * 60;
    let days = t.div_euclid(86_400);
    let secs = t.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let zone = if offset_min == 0 {
        "UTC".to_string()
    } else {
        let a = offset_min.unsigned_abs();
        let sign = if offset_min < 0 { '-' } else { '+' };
        format!("UTC{sign}{:02}:{:02}", a / 60, a % 60)
    };
    format!(
        "{} {} {day:>2} {:02}:{:02}:{:02} {zone} {year}",
        DAYS[usize::try_from(days.rem_euclid(7)).unwrap_or(0)],
        MONTHS[usize::try_from(month - 1).unwrap_or(0)],
        secs / 3600,
        secs / 60 % 60,
        secs % 60,
    )
}

/// The first lines `dig` prints (`+cmd`).
#[must_use]
pub fn banner(args: &str) -> String {
    format!(
        "\n; <<>> dig (QS/400 {}) <<>> {args}\n;; global options: +cmd\n",
        release::RELEASE
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dns::name::Name;

    #[test]
    fn when_text() {
        // 2026-12-15 12:00:00 UTC is a Tuesday.
        assert_eq!(when(1_797_336_000, 0), "Tue Dec 15 12:00:00 UTC 2026");
        assert_eq!(
            when(1_797_336_000, -300),
            "Tue Dec 15 07:00:00 UTC-05:00 2026"
        );
        assert_eq!(when(0, 0), "Thu Jan  1 00:00:00 UTC 1970");
    }
    use crate::dns::wire::Edns;

    #[test]
    fn bind_columns() {
        let l = Line {
            name: "example.com.".into(),
            ttl: 86400,
            class: "IN".into(),
            rtype: "A".into(),
            data: "93.184.216.34".into(),
        };
        let show = Show::all();
        assert_eq!(
            record_line(&l, &show, Style::Columns),
            "example.com.\t\t86400\tIN\tA\t93.184.216.34"
        );
        let long = Line {
            name: "a-very-long-host-name.example.com.".into(),
            ..l.clone()
        };
        assert_eq!(
            record_line(&long, &show, Style::Columns),
            "a-very-long-host-name.example.com. 86400 IN A\t93.184.216.34"
        );
        let ml = Show {
            multiline: true,
            ..show
        };
        assert_eq!(
            record_line(&l, &ml, Style::Columns),
            "example.com.\t\t86400 IN A 93.184.216.34"
        );
        assert_eq!(
            question_line(
                &("example.com.".into(), "IN".into(), "A".into()),
                show,
                Style::Columns
            ),
            ";example.com.\t\t\tIN\tA"
        );
    }

    #[test]
    fn a_whole_answer() {
        let mut m = Message::query(
            4567,
            Name::parse("www.example.test").unwrap(),
            rtype::A,
            1,
            true,
        );
        m.header.qr = true;
        m.header.ra = true;
        m.answers.push(Record::new(
            Name::parse("www.example.test").unwrap(),
            rtype::A,
            300,
            Rdata::A([192, 0, 2, 10].into()),
        ));
        m.additional.push(
            Edns {
                udp_size: 1232,
                ..Edns::default()
            }
            .record(),
        );
        let v = view_of(&m, false);
        let text = sections(&v, &Show::all(), Style::Columns);
        assert_eq!(
            text,
            ";; ->>HEADER<<- opcode: QUERY, status: NOERROR, id: 4567\n\
             ;; flags: qr rd ra; QUERY: 1, ANSWER: 1, AUTHORITY: 0, ADDITIONAL: 1\n\n\
             ;; OPT PSEUDOSECTION:\n\
             ; EDNS: version: 0, flags:; udp: 1232\n\
             ;; QUESTION SECTION:\n\
             ;www.example.test.\t\tIN\tA\n\n\
             ;; ANSWER SECTION:\n\
             www.example.test.\t300\tIN\tA\t192.0.2.10\n\n"
        );
    }
}
