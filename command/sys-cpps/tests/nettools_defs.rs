// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The network tool commands against pub400 (V7R5M0): `NETSTAT`,
//! `PING`, `VFYTCPCNN`, `TRACEROUTE` and `TRCTCPRTE` have the keywords,
//! minimums, maximums, defaults and special values of the `QCDRCMDD`
//! capture, and their prompts show the rows of the captured prompt
//! displays (`golden/phase10/prompts`, rows 5 to 20: the prompt texts
//! and the values). The communications trace commands were refused to
//! the profile, so only their places are checked.
//!
//! The 2026-12-15 captures (`oracle/netdiag`, both releases, and
//! `golden/netdiag`) add `WRKTCPSTS`, the help identifiers, message
//! files and dependency checks, and the primary's prompts.

use std::collections::BTreeMap;
use std::path::Path;

use cmd::analyze::{Env, MemSource, analyze};
use cmd::prompt::{Prompter, Step};

/// `(keyword, min, max, default, special values)` per command.
type Captured = BTreeMap<String, Vec<(String, u16, u16, Option<String>, Vec<String>)>>;

fn captured() -> Captured {
    captured_from("net/pub400/command-definitions.txt")
}

fn captured_from(file: &str) -> Captured {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/conformance/oracle")
        .join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut out = Captured::new();
    let mut cur: Option<String> = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("CMD ") {
            let name = rest
                .split_whitespace()
                .next()
                .unwrap_or("")
                .rsplit('/')
                .next()
                .unwrap_or("")
                .to_string();
            out.entry(name.clone()).or_default();
            cur = Some(name);
            continue;
        }
        let Some(rest) = line.strip_prefix("  PARM ") else {
            continue;
        };
        let Some(c) = &cur else { continue };
        let kwd = rest.split_whitespace().next().unwrap_or("").to_string();
        let attr = |k: &str| {
            rest.split_whitespace()
                .find_map(|w| w.strip_prefix(&format!("{k}=")).map(str::to_string))
        };
        let spc: Vec<String> = rest
            .split_whitespace()
            .filter_map(|w| w.strip_prefix("spc:").or_else(|| w.strip_prefix("sng:")))
            .map(|w| w.split('=').next().unwrap_or("").to_string())
            .collect();
        out.get_mut(c).expect("entry").push((
            kwd,
            attr("Min").and_then(|v| v.parse().ok()).unwrap_or(0),
            attr("Max").and_then(|v| v.parse().ok()).unwrap_or(1),
            attr("Dft"),
            spc,
        ));
    }
    out
}

const COMMANDS: &[&str] = &["NETSTAT", "PING", "VFYTCPCNN", "TRACEROUTE", "TRCTCPRTE"];

#[test]
fn definitions_match_the_capture() {
    let bad = compare(&captured(), COMMANDS);
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// The commands of the 2026-12-15 captures that QS/400 has.
const NETDIAG: &[&str] = &[
    "NETSTAT",
    "WRKTCPSTS",
    "PING",
    "VFYTCPCNN",
    "TRACEROUTE",
    "TRCTCPRTE",
];

/// The `CMD` line's attributes and the `DEP` message identifiers of
/// each command in a capture.
fn heads(file: &str) -> BTreeMap<String, (String, Vec<String>)> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/conformance/oracle")
        .join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut out: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    let mut cur = String::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("CMD ") {
            cur = rest
                .split_whitespace()
                .next()
                .unwrap_or("")
                .rsplit('/')
                .next()
                .unwrap_or("")
                .to_string();
            out.insert(cur.clone(), (rest.to_string(), Vec::new()));
        } else if let Some(rest) = line.strip_prefix("  DEP ")
            && let Some(id) = rest
                .split_whitespace()
                .find_map(|w| w.strip_prefix("MsgID="))
            && let Some(e) = out.get_mut(&cur)
        {
            e.1.push(id.to_string());
        }
    }
    out
}

#[test]
fn netdiag_definitions_match_both_releases() {
    for file in [
        "netdiag/command-definitions-71.txt",
        "netdiag/command-definitions-75.txt",
    ] {
        let cap = captured_from(file);
        let names: Vec<&str> = NETDIAG
            .iter()
            .copied()
            .filter(|n| cap.contains_key(*n))
            .collect();
        let mut bad = compare(&cap, &names);
        for (name, (head, deps)) in heads(file) {
            if !names.contains(&name.as_str()) {
                continue;
            }
            let src = sys_cpps::defs::source(&name).expect("a definition");
            let def = cmd::source::compile(&name, src).expect("it compiles");
            let attr = |k: &str| {
                head.split_whitespace()
                    .find_map(|w| w.strip_prefix(&format!("{k}=")).map(str::to_string))
            };
            if def.hlpid != attr("HlpID") {
                bad.push(format!(
                    "{name}: HLPID {:?} against {:?}",
                    def.hlpid,
                    attr("HlpID")
                ));
            }
            if def.maxpos.map(|n| n.to_string()) != attr("MaxPos") {
                bad.push(format!(
                    "{name}: MAXPOS {:?} against {:?}",
                    def.maxpos,
                    attr("MaxPos")
                ));
            }
            if Some(def.msgf.name.clone()) != attr("MsgF") {
                bad.push(format!(
                    "{name}: MSGF {} against {:?}",
                    def.msgf.name,
                    attr("MsgF")
                ));
            }
            let ours: Vec<String> = def.deps.iter().filter_map(|d| d.msgid.clone()).collect();
            if ours != deps {
                bad.push(format!("{name}: DEP messages {ours:?} against {deps:?}"));
            }
        }
        assert!(bad.is_empty(), "{file}:\n{}", bad.join("\n"));
    }
}

/// Each command's keywords, MIN/MAX, defaults and special values
/// against a capture.
fn compare(cap: &Captured, names: &[&str]) -> Vec<String> {
    let mut bad = Vec::new();
    for name in names {
        let theirs = &cap[*name];
        let src =
            sys_cpps::defs::source(name).unwrap_or_else(|| panic!("{name} has no definition"));
        let def = cmd::source::compile(name, src).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let ours: Vec<&str> = def.parms.iter().map(|p| p.kwd.as_str()).collect();
        let want: Vec<&str> = theirs.iter().map(|p| p.0.as_str()).collect();
        if ours != want {
            bad.push(format!("{name}: keywords {ours:?}, captured {want:?}"));
            continue;
        }
        for (p, (kwd, min, max, dft, spc)) in def.parms.iter().zip(theirs) {
            if p.min != *min || p.max != *max {
                bad.push(format!(
                    "{name} {kwd}: MIN/MAX {}/{} against {min}/{max}",
                    p.min, p.max
                ));
            }
            if p.dft.as_deref() != dft.as_deref() && !(dft.is_none() && p.dft.is_none()) {
                bad.push(format!("{name} {kwd}: DFT {:?} against {dft:?}", p.dft));
            }
            let ours: Vec<String> = p
                .spcval
                .iter()
                .chain(&p.sngval)
                .map(|s| s.from.clone())
                .collect();
            for s in spc {
                if !ours.iter().any(|o| o.eq_ignore_ascii_case(s)) {
                    bad.push(format!("{name} {kwd}: special value {s} missing"));
                }
            }
        }
    }
    bad
}

#[test]
fn every_tool_has_a_place() {
    for name in COMMANDS.iter().chain(&[
        "STRCMNTRC",
        "ENDCMNTRC",
        "DLTCMNTRC",
        "CHKCMNTRC",
        "PRTCMNTRC",
    ]) {
        assert!(
            sys_cpps::entry(name).is_some(),
            "{name} is not in the inventory"
        );
    }
}

fn source() -> MemSource {
    let mut s = MemSource::default();
    for (name, _) in sys_cpps::defs::DEFS {
        let o = sys_cpps::install::object(name, 0).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        s.put(o.def);
    }
    s
}

fn golden_rows(name: &str) -> Vec<String> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/conformance/golden")
        .join(if name.contains('/') {
            format!("{name}.txt")
        } else {
            format!("phase10/prompts/{name}.txt")
        });
    std::fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
        .replace("\r\n", "\n")
        .lines()
        .map(|l| l.trim_end().to_string())
        .collect()
}

/// The prompt of `text` after `keys` (F10, Page Down), against golden
/// `name`: each parameter row's prompt text, and the values the
/// capture shows after the keyword.
fn check(name: &str, text: &str, keys: &[u8]) {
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
        assert_eq!(p.key(*k, &fields, &mut env), Step::Show, "{name}: key {k}");
    }
    let s = p.screen();
    let want = golden_rows(name);
    let label = |r: &str| {
        if r.trim() == "Additional Parameters" {
            return r.trim().to_string();
        }
        r.chars()
            .take(34)
            .collect::<String>()
            .trim_end_matches(['.', ' '])
            .trim_start()
            .to_string()
    };
    let rows = |v: &[String]| -> Vec<String> {
        v.iter()
            .take(20)
            .skip(4)
            .map(|r| r.trim_end().to_string())
            .filter(|r| !r.is_empty())
            .collect()
    };
    let ours = rows(&s.rows);
    let mut diffs = Vec::new();
    for (i, w) in rows(&want).iter().enumerate() {
        let got = ours.get(i).map_or("", String::as_str);
        let values: Vec<&str> = w
            .get(34..)
            .unwrap_or("")
            .split_whitespace()
            .filter(|t| {
                *t != ">"
                    && !t
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            })
            .collect();
        let tail = got.get(34..).unwrap_or("");
        if label(got) != label(w) || !values.iter().all(|v| tail.contains(v)) {
            diffs.push(format!("row {}:\n  want {w:?}\n  got  {got:?}", i + 1));
        }
    }
    assert!(diffs.is_empty(), "{name}:\n{}", diffs.join("\n"));
}

#[test]
fn netstat_prompt() {
    check("prompt-netstat", "?NETSTAT", &[]);
}

#[test]
fn ping_prompts() {
    check("prompt-ping", "?PING", &[]);
    check("prompt-vfytcpcnn", "?VFYTCPCNN", &[]);
}

/// F10 shows `INTNETADR` with `RMTSYS` blank: a condition whose
/// controlling parameter is empty is shown once F10 is pressed.
#[test]
fn ping_prompts_f10() {
    check("prompt-ping-f10", "?PING", &[10]);
    check("prompt-vfytcpcnn-f10", "?VFYTCPCNN", &[10]);
}

#[test]
fn traceroute_prompts() {
    check("prompt-traceroute", "?TRACEROUTE", &[]);
    check("prompt-traceroute-f10", "?TRACEROUTE", &[10]);
    check("prompt-trctcprte", "?TRCTCPRTE", &[]);
    check("prompt-trctcprte-f10", "?TRCTCPRTE", &[10]);
}

/// The primary's prompts (and pub400's, `-75`) of 2026-12-15: the
/// display, F11, F10 and F9 (pressed after F10, as the capture did)
/// and their pages. With `RMTSYS` blank the oracle refuses the first
/// Page Down (`-f10-2` is `-f10` with a message), so it is left out.
/// pub400's throttled session missed some F11 presses (its `-f11`
/// snaps the plain display, its `-f9` the keyword one), so a `-75`
/// golden passes in either keyword state.
#[test]
fn netdiag_prompts() {
    const PD: u8 = cmd::prompt::PAGE_DOWN;
    let mut cases: Vec<(String, String, Vec<u8>)> = Vec::new();
    for rel in ["", "-75"] {
        for (cmd, req) in [
            ("netstat", false),
            ("wrktcpsts", false),
            ("ping", true),
            ("vfytcpcnn", true),
            ("traceroute", true),
            ("trctcprte", true),
            ("ping-intnetadr", false),
            ("vfytcpcnn-intnetadr", false),
        ] {
            let text = match cmd.split_once('-') {
                Some((c, _)) => format!("?{} RMTSYS(*INTNETADR)", c.to_ascii_uppercase()),
                None => format!("?{}", cmd.to_ascii_uppercase()),
            };
            let mut keys: Vec<(&str, Vec<u8>)> = vec![
                ("", vec![]),
                ("-f11", vec![11]),
                ("-f10", vec![10]),
                ("-f9", vec![10, 9]),
                ("-f9-2", vec![10, 9, PD]),
            ];
            if req {
                keys.push(("-f10-3", vec![10, PD]));
            } else {
                keys.push(("-f10-2", vec![10, PD]));
            }
            for (suffix, keys) in keys {
                let name = format!("netdiag/prompt-{cmd}{suffix}{rel}");
                let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../tools/conformance/golden")
                    .join(format!("{name}.txt"));
                if path.exists() {
                    cases.push((name, text.clone(), keys));
                }
            }
        }
    }
    cases.push((
        "netdiag/prompt-netstat-cnn".into(),
        "?NETSTAT OPTION(*CNN)".into(),
        vec![],
    ));
    cases.push((
        "netdiag/prompt-netstat-cnn-f10".into(),
        "?NETSTAT OPTION(*CNN)".into(),
        vec![10],
    ));
    let mut failed = Vec::new();
    for (name, text, keys) in &cases {
        let run = |keys: &[u8]| std::panic::catch_unwind(|| check(name, text, keys));
        let mut r = run(keys);
        if r.is_err() && name.ends_with("-75") {
            let toggled: Vec<u8> = std::iter::once(11).chain(keys.iter().copied()).collect();
            r = run(&toggled);
        }
        if let Err(e) = r {
            let m = e
                .downcast_ref::<String>()
                .cloned()
                .unwrap_or_else(|| format!("{name}: failed"));
            failed.push(m);
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {} differ:\n{}",
        failed.len(),
        cases.len(),
        failed.join("\n")
    );
}
