// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `/SET` and `/RESTORE`: the defaults of the definitions that follow,
//! `CCSID(*CHAR:...)`, `CCSID(*UCS2:...)`, `DATFMT` and `TIMFMT`. Each
//! `/SET` of a keyword pushes a value, `/RESTORE` of it goes back to the
//! one before; what is not set is the control specification's.

use rpgfront::Diag;
use rpgfront::ast::Pos;
use rpgfront::reader::{Class, Directive, Read};

use crate::diag::ids;
use crate::types::{DatFmt, TimFmt};

/// What the directives set; `None` is the control specification's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// `DATFMT` and its separator.
    pub datfmt: Option<(DatFmt, char)>,
    /// `TIMFMT` and its separator.
    pub timfmt: Option<(TimFmt, char)>,
    /// `CCSID(*CHAR:...)` (`crate::ccsid`).
    pub char_ccsid: Option<u16>,
}

/// One keyword of a directive: its name and its parameters.
fn keywords(text: &str) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let end = rest.find(['(', ' ']).unwrap_or(rest.len());
        let name = rest[..end].to_ascii_uppercase();
        rest = rest[end..].trim_start();
        let mut parms = Vec::new();
        if let Some(r) = rest.strip_prefix('(') {
            let close = r.find(')').unwrap_or(r.len());
            parms = r[..close]
                .split(':')
                .map(|p| p.trim().to_ascii_uppercase())
                .collect();
            rest = r.get(close + 1..).unwrap_or("").trim_start();
        }
        if !name.is_empty() {
            out.push((name, parms));
        }
    }
    out
}

/// The settings in force from each `/SET` or `/RESTORE` line on, in
/// line order; the directives' errors go to `diags`.
pub fn collect(read: &Read, diags: &mut Vec<Diag>) -> Vec<(u32, Settings)> {
    let mut dat: Vec<(DatFmt, char)> = Vec::new();
    let mut tim: Vec<(TimFmt, char)> = Vec::new();
    let mut chr: Vec<u16> = Vec::new();
    let mut out = Vec::new();
    for l in &read.lines {
        let at = Pos { line: l.no, col: 8 };
        match &l.class {
            Class::Directive(Directive::Set(text)) => {
                for (k, p) in keywords(text) {
                    let first = p.first().map(String::as_str);
                    match (k.as_str(), first) {
                        ("DATFMT", _) => match first.and_then(crate::dtfmt::field_date) {
                            Some(f) => dat.push(f),
                            None => {
                                diags.push(Diag::new(ids::BAD_DATFMT, 20, at));
                                diags.push(Diag::new(ids::TEXT_SKIPPED, 0, at));
                            }
                        },
                        ("TIMFMT", _) => match first.and_then(crate::dtfmt::field_time) {
                            Some(f) => tim.push(f),
                            None => {
                                diags.push(Diag::new(ids::BAD_TIMFMT, 20, at));
                                diags.push(Diag::new(ids::TEXT_SKIPPED, 0, at));
                            }
                        },
                        ("CCSID", Some("*CHAR")) => {
                            let second = p.get(1).map(String::as_str);
                            let num = second.and_then(|s| s.parse::<i64>().ok());
                            match crate::ccsid::char_ccsid(second, num) {
                                Some(c) => chr.push(c),
                                None => {
                                    diags.push(Diag::new(ids::CCSID_SECOND, 20, at));
                                    diags.push(Diag::new(ids::TEXT_SKIPPED, 0, at));
                                }
                            }
                        }
                        // UCS-2 data of every UCS-2 CCSID is the same.
                        ("CCSID", Some("*UCS2")) => {
                            let second = p.get(1).map(String::as_str);
                            let num = second.and_then(|s| s.parse::<i64>().ok());
                            if !crate::ccsid::ucs2_ok(second, num) {
                                diags.push(Diag::new(ids::CCSID_SECOND, 20, at));
                                diags.push(Diag::new(ids::TEXT_SKIPPED, 0, at));
                            }
                        }
                        ("CCSID", Some("*GRAPH")) => {
                            diags.push(Diag::new(ids::GRAPH_CCSID_IGNORED, 20, at));
                        }
                        ("CCSID", _) => {
                            diags.push(Diag::new(ids::CCSID_FIRST, 20, at));
                            diags.push(Diag::new(rpgfront::diag::ids::UNEXPECTED_RPAREN, 20, at));
                        }
                        _ => diags.push(Diag::new(ids::NOT_FOR_SET, 20, at)),
                    }
                }
            }
            Class::Directive(Directive::Restore(text)) => {
                for (k, p) in keywords(text) {
                    match (k.as_str(), p.first().map(String::as_str)) {
                        ("DATFMT", _) => {
                            dat.pop();
                        }
                        ("TIMFMT", _) => {
                            tim.pop();
                        }
                        ("CCSID", Some("*CHAR")) => {
                            chr.pop();
                        }
                        ("CCSID", Some("*UCS2" | "*GRAPH")) => {}
                        _ => diags.push(Diag::new(ids::NOT_FOR_SET, 20, at)),
                    }
                }
            }
            _ => continue,
        }
        out.push((
            l.no,
            Settings {
                datfmt: dat.last().copied(),
                timfmt: tim.last().copied(),
                char_ccsid: chr.last().copied(),
            },
        ));
    }
    out
}

/// The settings in force at a line.
#[must_use]
pub fn at(sets: &[(u32, Settings)], line: u32) -> Settings {
    sets.iter()
        .take_while(|(l, _)| *l < line)
        .last()
        .map(|(_, s)| s.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keywords_split() {
        assert_eq!(
            keywords("ccsid(*char:*utf8) datfmt(*dmy)"),
            vec![
                ("CCSID".into(), vec!["*CHAR".into(), "*UTF8".into()]),
                ("DATFMT".into(), vec!["*DMY".into()])
            ]
        );
        assert_eq!(keywords("nosuch"), vec![("NOSUCH".into(), vec![])]);
    }
}
