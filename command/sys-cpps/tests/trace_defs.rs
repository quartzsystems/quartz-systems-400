// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The trace commands against the primary (V7R1M0): `TRCCNN`,
//! `TRCTCPAPP` and `DMPCMNTRC` have the keywords, minimums, maximums,
//! defaults and special values of the `QCDRCMDD` capture
//! (`tools/conformance/oracle/netdiag/command-definitions-71.txt`), the
//! authorities of its `DSPOBJAUT` (`commands.txt`), and their prompts
//! show the captured displays (`tools/conformance/golden/netdiag/`)
//! character for character on rows 1 to 23 (row 24 is IBM's text
//! there and ours here: only whether a message shows is compared).
//! `prompt-trctcpapp-httpsvr*` are not compared: the oracle showed the
//! value `*HTTPSVR`, which the definition does not have, with its error.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use cmd::analyze::{Env, MemSource, analyze};
use cmd::prompt::{PAGE_DOWN, Prompter};

const COMMANDS: &[&str] = &["TRCCNN", "TRCTCPAPP", "DMPCMNTRC"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/conformance")
}

/// `(keyword, min, max, default, special values)` per command.
type Captured = BTreeMap<String, Vec<(String, u16, u16, Option<String>, Vec<String>)>>;

fn captured() -> Captured {
    let path = root().join("oracle/netdiag/command-definitions-71.txt");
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
            .filter_map(|w| {
                w.strip_prefix("spc:")
                    .or_else(|| w.strip_prefix("sng:"))
                    .or_else(|| w.strip_prefix("val:"))
            })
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

#[test]
fn definitions_match_the_capture() {
    let cap = captured();
    let mut bad = Vec::new();
    for name in COMMANDS {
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
            if p.dft.as_deref() != dft.as_deref() {
                bad.push(format!("{name} {kwd}: DFT {:?} against {dft:?}", p.dft));
            }
            let ours: Vec<String> = p
                .spcval
                .iter()
                .chain(&p.sngval)
                .map(|s| s.from.clone())
                .chain(p.values.iter().cloned())
                .collect();
            for s in spc {
                if !ours.iter().any(|o| o.eq_ignore_ascii_case(s)) {
                    bad.push(format!("{name} {kwd}: special value {s} missing"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// `*PUBLIC *EXCLUDE` and the private `*USE` grants of the capture, on
/// these commands and the communications trace's.
#[test]
fn authorities_match_the_capture() {
    let path = root().join("oracle/netdiag/commands.txt");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let traces = [
        "TRCCNN",
        "TRCTCPAPP",
        "DMPCMNTRC",
        "STRCMNTRC",
        "ENDCMNTRC",
        "PRTCMNTRC",
        "DLTCMNTRC",
        "CHKCMNTRC",
    ];
    let mut private = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('|').collect();
        let [cmd, user, auth] = f.as_slice() else {
            continue;
        };
        if !traces.contains(cmd) {
            continue;
        }
        match (*user, *auth) {
            ("*PUBLIC", "*EXCLUDE") => assert!(
                sys_cpps::inventory::PUBLIC_EXCLUDE.contains(cmd),
                "{cmd} is not shipped *PUBLIC *EXCLUDE"
            ),
            ("*PUBLIC", a) => panic!("{cmd}: *PUBLIC {a} not expected"),
            ("QSYS", _) => {}
            (u, "*USE") => private.push(((*cmd).to_string(), u.to_string())),
            (u, a) => panic!("{cmd}: {u} {a} not expected"),
        }
    }
    let mut ours: Vec<(String, String)> = sys_cpps::inventory::PRIVATE_USE
        .iter()
        .filter(|(c, _)| traces.contains(c))
        .map(|(c, u)| ((*c).to_string(), (*u).to_string()))
        .collect();
    private.sort();
    ours.sort();
    assert_eq!(ours, private);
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

const PD: u8 = PAGE_DOWN;

/// The captures compared: name, the command typed before F4, the keys.
type Case = (&'static str, &'static str, &'static [u8]);

fn compare(cases: &[Case]) {
    let mut bad = Vec::new();
    for (name, text, keys) in cases {
        let want = golden(name);
        let got = ours(text, keys);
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
            bad.push(format!("{name} ({text} {keys:?}):\n{}", diffs.join("\n")));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} differ:\n{}",
        bad.len(),
        cases.len(),
        bad.join("\n\n")
    );
}

#[test]
fn prompts() {
    compare(&[
        ("prompt-trccnn", "?TRCCNN", &[]),
        ("prompt-trccnn-f10", "?TRCCNN", &[10]),
        ("prompt-trccnn-f10-2", "?TRCCNN", &[10, PD]),
        (
            "prompt-trctcpapp-ftp-off",
            "?TRCTCPAPP APP(*FTP) SET(*OFF)",
            &[],
        ),
        (
            "prompt-trctcpapp-ftp-off-f10",
            "?TRCTCPAPP APP(*FTP) SET(*OFF)",
            &[10],
        ),
        ("prompt-dmpcmntrc", "?DMPCMNTRC", &[]),
        ("prompt-dmpcmntrc-f10", "?DMPCMNTRC", &[10]),
        ("prompt-dmpcmntrc-f10-2", "?DMPCMNTRC", &[10, PD]),
        ("prompt-dmpcmntrc-pcap", "?DMPCMNTRC FORMAT(*PCAP)", &[]),
        (
            "prompt-dmpcmntrc-pcap-f10",
            "?DMPCMNTRC FORMAT(*PCAP)",
            &[10],
        ),
        (
            "prompt-dmpcmntrc-pcap-f10-2",
            "?DMPCMNTRC FORMAT(*PCAP)",
            &[10, PD],
        ),
    ]);
}

/// The captures that settled the prompter's rules (`docs/CMD.md` §5):
/// a `PMTCTL` condition compared with the controlling parameter's
/// mapped value and only once it is specified, the entry rows of a
/// short list, a long label without leader dots, `F11`'s keyword
/// column, the choices of a long field, inherited single values and a
/// qualifier's range, and `F9`'s check of the required parameters.
#[test]
fn prompts_after_the_prompter_rules() {
    compare(&[
        ("prompt-trccnn-f11", "?TRCCNN", &[11]),
        ("prompt-trccnn-f9", "?TRCCNN", &[9]),
        ("prompt-trccnn-f9-2", "?TRCCNN", &[9, PD]),
        ("prompt-trccnn-f9-3", "?TRCCNN", &[9, PD, PD]),
        ("prompt-trccnn-f9-4", "?TRCCNN", &[9, PD, PD, PD]),
        ("prompt-trccnn-f9-5", "?TRCCNN", &[9, PD, PD, PD, PD]),
        ("prompt-trccnn-on", "?TRCCNN SET(*ON)", &[]),
        ("prompt-trccnn-on-f10", "?TRCCNN SET(*ON)", &[10]),
        ("prompt-trccnn-on-f10-2", "?TRCCNN SET(*ON)", &[10, PD]),
        ("prompt-trccnn-on-f10-3", "?TRCCNN SET(*ON)", &[10, PD, PD]),
        ("prompt-trccnn-off", "?TRCCNN SET(*OFF)", &[]),
        ("prompt-trccnn-off-f10", "?TRCCNN SET(*OFF)", &[10]),
        ("prompt-trccnn-format", "?TRCCNN SET(*FORMAT)", &[]),
        ("prompt-trccnn-format-f10", "?TRCCNN SET(*FORMAT)", &[10]),
        ("prompt-trccnn-end", "?TRCCNN SET(*END)", &[]),
        ("prompt-trccnn-end-f10", "?TRCCNN SET(*END)", &[10]),
        ("prompt-trctcpapp", "?TRCTCPAPP", &[]),
        ("prompt-trctcpapp-f11", "?TRCTCPAPP", &[11]),
        ("prompt-trctcpapp-f10", "?TRCTCPAPP", &[10]),
        ("prompt-trctcpapp-f10-2", "?TRCTCPAPP", &[10, PD]),
        ("prompt-trctcpapp-f9", "?TRCTCPAPP", &[9]),
        ("prompt-trctcpapp-f9-2", "?TRCTCPAPP", &[9, PD]),
        ("prompt-trctcpapp-f9-3", "?TRCTCPAPP", &[9, PD, PD]),
        ("prompt-trctcpapp-f9-4", "?TRCTCPAPP", &[9, PD, PD, PD]),
        ("prompt-trctcpapp-f9-5", "?TRCTCPAPP", &[9, PD, PD, PD, PD]),
        (
            "prompt-trctcpapp-f9-6",
            "?TRCTCPAPP",
            &[9, PD, PD, PD, PD, PD],
        ),
        (
            "prompt-trctcpapp-f9-7",
            "?TRCTCPAPP",
            &[9, PD, PD, PD, PD, PD, PD],
        ),
        ("prompt-trctcpapp-ftp", "?TRCTCPAPP APP(*FTP)", &[]),
        ("prompt-trctcpapp-ftp-f10", "?TRCTCPAPP APP(*FTP)", &[10]),
        ("prompt-trctcpapp-ddm", "?TRCTCPAPP APP(*DDM)", &[]),
        ("prompt-trctcpapp-ddm-f10", "?TRCTCPAPP APP(*DDM)", &[10]),
        ("prompt-dmpcmntrc-f11", "?DMPCMNTRC", &[11]),
        ("prompt-dmpcmntrc-f9", "?DMPCMNTRC", &[9]),
    ]);
}

/// The values `lic/slic/src/cpp/trccmd.rs` reads, as the analyzer binds
/// them.
#[test]
fn trace_values_as_bound() {
    let bound = |name: &str, text: &str| {
        let mut src = cmd::analyze::MemSource::default();
        src.put(sys_cpps::install::object(name, 0).unwrap().def);
        let mut env = cmd::analyze::Env::new(&mut src);
        let r = cmd::analyze(&mut env, text).unwrap_or_else(|e| panic!("{text}: {e}"));
        cmd::block::Parms::from_bound(&r.def, r.parms.clone())
    };
    let p = bound("TRCCNN", "TRCCNN SET(*ON) TRCTYPE(*IP)");
    let show = |p: &cmd::block::Parms, k: &str| format!("{k}={:?}", p.get(k));
    for k in [
        "SET", "TRCTYPE", "SIZE", "TRCFULL", "TRCTBL", "TCPDTA", "RUNPTY", "WCHTIMO",
    ] {
        println!("{}", show(&p, k));
    }
    assert_eq!(p.name("SET"), "ON");
    assert_eq!(p.name("TRCFULL"), "W");
    let p = bound(
        "TRCCNN",
        "TRCCNN SET(*OFF) OUTPUT(*STMF) TOSTMF('/tmp/x' *YES)",
    );
    for k in ["SET", "OUTPUT", "TOSTMF", "FMTDTA", "CCSID"] {
        println!("{}", show(&p, k));
    }
    let p = bound("TRCTCPAPP", "TRCTCPAPP APP(*FTP)");
    for k in [
        "APP",
        "SET",
        "MAXSTG",
        "TRCFULL",
        "TITLE",
        "USER",
        "RMTNETADR",
        "ADLTRC",
        "TRCPGM",
    ] {
        println!("{}", show(&p, k));
    }
    assert_eq!(p.int("APP"), Some(1));
    assert!(!p.specified("USER"));
    let p = bound(
        "DMPCMNTRC",
        "DMPCMNTRC CFGOBJ(ETH0) CFGTYPE(*LIN) TOSTMF('/tmp/x')",
    );
    for k in ["CFGTYPE", "REPLACE", "FORMAT", "TOSTMF"] {
        println!("{}", show(&p, k));
    }
    assert_eq!(p.name("CFGTYPE"), "1");
    assert_eq!(p.name("FORMAT"), "C");
}
