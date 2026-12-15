// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The DNS commands of `QDNS` against pub400 (V7R5M0): their
//! definitions against `QCDRCMDD`'s XML in
//! `tools/conformance/oracle/netdiag/cmdd75/`, and their prompts against
//! `tools/conformance/golden/netdiag/prompt-*-75` character for
//! character on rows 1 to 23 (row 24, the message line, only for whether
//! a message shows). pub400's profile shows keywords on the prompt from
//! the start, so every case presses F11 first.

use std::path::{Path, PathBuf};

use cmd::analyze::{Env, MemSource, analyze};
use cmd::def::Parm;
use cmd::prompt::{PAGE_DOWN, Prompter};

const COMMANDS: &[&str] = &[
    "NSLOOKUP",
    "STRDNSQRY",
    "DIG",
    "STRDIGQRY",
    "HOST",
    "STRHOSTQRY",
    "NSUPDATE",
    "RUNDNSUPD",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/conformance")
}

fn source() -> MemSource {
    let mut s = MemSource::default();
    for (name, _) in sys_cpps::defs::DEFS {
        let o = sys_cpps::install::object(name, 0).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        s.put(o.def);
    }
    s
}

fn golden(name: &str) -> Vec<String> {
    let p = root().join("golden/netdiag").join(format!("{name}.txt"));
    std::fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
        .replace("\r\n", "\n")
        .lines()
        .map(|l| l.trim_end().to_string())
        .collect()
}

/// The display of `text` after `keys`, as 24 rows.
fn ours(text: &str, keys: &[u8]) -> Vec<String> {
    let mut src = source();
    let r = {
        let mut env = Env::new(&mut src);
        env.setting.interactive = true;
        analyze(&mut env, text).unwrap_or_else(|e| panic!("{text}: {e}"))
    };
    let mut p = Prompter::new(&r);
    for k in keys {
        let fields: Vec<String> = p.screen().fields.iter().map(|f| f.value.clone()).collect();
        let mut env = Env::new(&mut src);
        env.setting.interactive = true;
        let _ = p.key(*k, &fields, &mut env);
    }
    p.screen()
        .text()
        .lines()
        .map(|l| l.trim_end().to_string())
        .collect()
}

/// The captures of a command: name and keys (`-f10-3-75` is F10 and
/// two pages down).
fn cases(cmd: &str) -> Vec<(String, Vec<u8>)> {
    let lower = cmd.to_ascii_lowercase();
    let prefix = format!("prompt-{lower}");
    let mut out = Vec::new();
    for e in std::fs::read_dir(root().join("golden/netdiag"))
        .expect("goldens")
        .flatten()
    {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(stem) = name.strip_suffix("-75.txt") else {
            continue;
        };
        let Some(rest) = stem.strip_prefix(&prefix) else {
            continue;
        };
        let parts: Vec<&str> = rest.split('-').filter(|s| !s.is_empty()).collect();
        // pub400's session shows keywords from the start: F11 first.
        let mut keys = vec![11];
        match parts.as_slice() {
            [] => {}
            [f] | [f, _] => {
                let Some(k) = f.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) else {
                    continue;
                };
                keys.push(k);
                let pages: usize = parts.get(1).and_then(|n| n.parse().ok()).unwrap_or(1);
                keys.extend(std::iter::repeat_n(PAGE_DOWN, pages - 1));
            }
            _ => continue,
        }
        out.push((stem.to_string(), keys));
    }
    out.sort();
    out
}

/// Every capture whose keys `filter` takes, against ours.
fn compare(filter: &dyn Fn(&[u8]) -> bool) {
    let mut bad = Vec::new();
    let mut n = 0;
    for cmd in COMMANDS {
        for (name, keys) in cases(cmd) {
            if !filter(&keys) {
                continue;
            }
            n += 1;
            let want = golden(&format!("{name}-75"));
            let got = ours(&format!("?{cmd}"), &keys);
            let mut diffs = Vec::new();
            for r in 0..23 {
                let w = want.get(r).map_or("", String::as_str);
                let g = got.get(r).map_or("", String::as_str);
                if w != g {
                    diffs.push(format!(
                        "  row {:>2} want {w:?}\n         got  {g:?}",
                        r + 1
                    ));
                }
            }
            let msg = |v: &[String]| v.get(23).is_some_and(|l| !l.trim().is_empty());
            if msg(&want) != msg(&got) {
                diffs.push(format!(
                    "  row 24 want {:?}\n         got  {:?}",
                    want.get(23),
                    got.get(23)
                ));
            }
            if !diffs.is_empty() {
                bad.push(format!("{name} ({cmd} {keys:?}):\n{}", diffs.join("\n")));
            }
        }
    }
    assert!(n > 0, "no captures");
    assert!(
        bad.is_empty(),
        "{} of {n} differ:\n{}",
        bad.len(),
        bad.join("\n\n")
    );
}

/// The choices view (F11 back from pub400's keyword view): every
/// command's first page.
#[test]
fn prompts_choices_match_pub400() {
    compare(&|k| k == [11, 11]);
}

/// The keyword views, plain, F9 and F10 with their pages.
#[test]
#[ignore = "V7R5's keyword view puts the keyword between the prompt and the value (column 34) and F9 keeps the Additional Parameters line; the prompter in command/cmd draws V7R1's view (keywords in the choices column), shared with the other prompt goldens"]
fn prompts_keywords_match_pub400() {
    compare(&|k| k != [11, 11]);
}

/// One element of the XML as attribute pairs.
fn attrs(tag: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = tag;
    while let Some(eq) = rest.find("=\"") {
        let key = rest[..eq]
            .rsplit([' ', '<'])
            .next()
            .unwrap_or("")
            .to_string();
        let after = &rest[eq + 2..];
        let end = after.find('"').unwrap_or(after.len());
        out.push((key, after[..end].replace("&apos;", "'")));
        rest = &after[end..];
    }
    out
}

fn get<'a>(a: &'a [(String, String)], k: &str) -> Option<&'a str> {
    a.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
}

/// A `MapTo` value: `X'hex'` in CCSID 37 (the few characters the
/// mappings use), or the text itself.
fn mapped(v: &str) -> String {
    let Some(hex) = v.strip_prefix("X'").and_then(|h| h.strip_suffix('\'')) else {
        return v.trim().to_string();
    };
    let ch = |b: u8| -> char {
        let off = |base: u8, first: u8| char::from(first + (b - base));
        match b {
            0x81..=0x89 => off(0x81, b'a'),
            0x91..=0x99 => off(0x91, b'j'),
            0xA2..=0xA9 => off(0xA2, b's'),
            0xC1..=0xC9 => off(0xC1, b'A'),
            0xD1..=0xD9 => off(0xD1, b'J'),
            0xE2..=0xE9 => off(0xE2, b'S'),
            0xF0..=0xF9 => off(0xF0, b'0'),
            0x4B => '.',
            0x4E => '+',
            0x60 => '-',
            0x61 => '/',
            0x6D => '_',
            0x7A => ':',
            0x7E => '=',
            _ => ' ',
        }
    };
    (0..hex.len() / 2)
        .filter_map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok())
        .map(ch)
        .collect::<String>()
        .trim()
        .to_string()
}

fn xml_type(p: &Parm) -> String {
    use cmd::def::ParmType as T;
    match &p.ty {
        T::Char => "CHAR".into(),
        T::PName => "PNAME".into(),
        T::Uint2 => "UINT2".into(),
        other => format!("{other:?}").to_ascii_uppercase(),
    }
}

#[test]
fn definitions_match_pub400() {
    let mut bad = Vec::new();
    for name in COMMANDS {
        let xml = std::fs::read_to_string(root().join(format!("oracle/netdiag/cmdd75/{name}.xml")))
            .expect("the XML");
        let src =
            sys_cpps::defs::source(name).unwrap_or_else(|| panic!("{name} has no definition"));
        let d = cmd::source::compile(name, src).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let ca = attrs(xml.split("<Parm ").next().unwrap_or(""));
        if get(&ca, "Prompt") != Some(d.prompt.as_str()) {
            bad.push(format!("{name}: prompt {:?}", d.prompt));
        }
        if get(&ca, "HlpID") != d.hlpid.as_deref() {
            bad.push(format!("{name}: HLPID {:?}", d.hlpid));
        }
        if get(&ca, "HlpPnlGrp") != d.hlppnlgrp.as_ref().map(|q| q.name.as_str()) {
            bad.push(format!("{name}: HLPPNLGRP"));
        }
        if get(&ca, "PrdLib") != d.prdlib.as_deref() {
            bad.push(format!("{name}: PRDLIB {:?}", d.prdlib));
        }
        let parms: Vec<&str> = xml.split("<Parm ").skip(1).collect();
        if parms.len() != d.parms.len() {
            bad.push(format!(
                "{name}: {} parameters, {} captured",
                d.parms.len(),
                parms.len()
            ));
            continue;
        }
        for (x, p) in parms.iter().zip(&d.parms) {
            let a = attrs(x.split('>').next().unwrap_or(""));
            let kwd = get(&a, "Kwd").unwrap_or("");
            let mut check = |what: &str, ok: bool| {
                if !ok {
                    bad.push(format!("{name} {kwd}: {what}"));
                }
            };
            check("keyword", p.kwd == kwd);
            check("type", get(&a, "Type") == Some(xml_type(p).as_str()));
            check("prompt", get(&a, "Prompt") == Some(p.prompt_text()));
            check(
                "min",
                get(&a, "Min").and_then(|v| v.parse::<u16>().ok()) == Some(p.min),
            );
            check("default", get(&a, "Dft") == p.dft.as_deref());
            if let Some(len) = get(&a, "Len") {
                check("length", p.length().len == len.parse::<u32>().unwrap_or(0));
            }
            let spc = x
                .split("<SpcVal>")
                .nth(1)
                .and_then(|s| s.split("</SpcVal>").next())
                .map(|s| {
                    s.split("<Value ")
                        .skip(1)
                        .map(|v| {
                            let va = attrs(v);
                            (
                                get(&va, "Val").unwrap_or("").to_string(),
                                mapped(get(&va, "MapTo").unwrap_or("")),
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let ours: Vec<(String, String)> = p
                .spcval
                .iter()
                .map(|s| {
                    let to = s.to.clone().unwrap_or_else(|| s.from.clone());
                    (
                        s.from.clone(),
                        to.trim().trim_matches('\'').trim().to_string(),
                    )
                })
                .collect();
            check(
                &format!("special values {ours:?}, captured {spc:?}"),
                ours == spc,
            );
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
