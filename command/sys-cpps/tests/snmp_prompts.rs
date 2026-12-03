// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The SNMP commands (docs/SNMP.md section 3): each definition against
//! `QCDRCMDD`'s XML (V7R5M0's from pub400 in
//! `tools/conformance/oracle/snmp/cmdd75/`, the trap manager's from the
//! primary in `cmdd71/`), and the prompts against
//! `tools/conformance/golden/snmp/` on rows 1 to 23 (row 24, the message
//! line, is IBM's text there and ours here: only whether a message shows
//! is compared). pub400's captures show keywords (F11); they are compared
//! with ours after F11. A V7R1M0 capture is compared where its command
//! is the same at V7R5M0.

use std::path::{Path, PathBuf};

use cmd::analyze::{Env, MemSource, analyze};
use cmd::def::{CmdDef, Parm, PmtCtlRef};
use cmd::prompt::{PAGE_DOWN, Prompter};

fn source() -> MemSource {
    let mut s = MemSource::default();
    for (name, _) in sys_cpps::defs::DEFS {
        let o = sys_cpps::install::object(name, 0).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        s.put(o.def);
    }
    s
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/conformance")
}

fn golden(name: &str) -> Vec<String> {
    let p = root().join("golden/snmp").join(format!("{name}.txt"));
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

/// pub400's attributes, as `QSPMTOVR` gives them for `CHGSNMPA`'s
/// prompt (the values its capture shows).
const PUB400_ATTRS: &str = "?CHGSNMPA SYSD(*NONE) SYSCONTACT(*NONE) SYSLOC(*NONE) \
     SNDAUTTRP(*YES) AUTOSTART(*NO) OBJACC(*READ) LOGSET(*NO) LOGGET(*NO) LOGTRP(*NO) \
     TRPMGR(*NONE) LCLTRPMGR(*NO *NO *NONE *NONE) ALWSNMPV3(*NO) DFTTIMEOUT(5) \
     MAXTIMEOUT(60) SNMPENGB(61) BLKSIZE(*DFT *DFT) ADLINF(*DFT) STCTIMITV(30) \
     ALWDUPID(*NO)";

/// pub400's captures, in its keyword view (F11). Ours lays that view
/// out differently (the keyword after the value, not before it), so
/// these are compared in the choices view, row by row in order: the
/// prompt text, and every value the capture shows on the row. Ours may
/// also show `+ for more values` under a list IBM shows whole (`MAX(2)`)
/// and `>` before a value the prompt override gave.
const LOOSE: &[(&str, &str, &[u8])] = &[
    ("prompt-addusrsnmp-75", "?ADDUSRSNMP", &[]),
    ("prompt-chgusrsnmp-75", "?CHGUSRSNMP", &[]),
    ("prompt-chgusrsnmp-75-f10", "?CHGUSRSNMP", &[10]),
    ("prompt-addvacsnmp-75", "?ADDVACSNMP", &[]),
    ("prompt-chgvacsnmp-75", "?CHGVACSNMP", &[]),
    ("prompt-chgvacsnmp-75-f10", "?CHGVACSNMP", &[10]),
    ("prompt-rmvvacsnmp-75", "?RMVVACSNMP", &[]),
    ("prompt-chgsnmpa-75", PUB400_ATTRS, &[]),
    ("prompt-chgsnmpa-75-f10-2", PUB400_ATTRS, &[10, PAGE_DOWN]),
    (
        "prompt-chgsnmpa-75-f10-3",
        PUB400_ATTRS,
        &[10, PAGE_DOWN, PAGE_DOWN],
    ),
];

/// A row's prompt text: what is left of column 33, dot leaders aside.
fn label(r: &str) -> String {
    if r.trim() == "+ for more values" {
        return r.trim().to_string();
    }
    r.chars()
        .take(33)
        .collect::<String>()
        .trim_end_matches(['.', ' '])
        .trim()
        .to_string()
}

/// The rows of a capture or of ours between the heading and the
/// `More...`/`Bottom` line, blank ones aside.
fn body(v: &[String]) -> Vec<String> {
    v.iter()
        .take(20)
        .skip(4)
        .filter(|r| !r.trim().is_empty())
        .cloned()
        .collect()
}

#[test]
fn keyword_view_captures_match() {
    let mut bad = Vec::new();
    for (name, text, keys) in LOOSE {
        let want = body(&golden(name));
        let got = body(&ours(text, keys));
        let mut at = 0;
        for w in &want {
            let wl = label(w);
            // pub400's value column starts at 49.
            let values: Vec<&str> = w.get(48..).unwrap_or("").split_whitespace().collect();
            let mut found = false;
            while let Some(g) = got.get(at) {
                at += 1;
                if label(g) == wl {
                    let tail = g.get(33..).unwrap_or("");
                    if !values.iter().all(|v| tail.contains(v)) {
                        bad.push(format!("{name}: {w:?}\n  got {g:?}"));
                    }
                    found = true;
                    break;
                }
                if label(g) != "+ for more values" {
                    bad.push(format!("{name}: {g:?} where {w:?} is"));
                    break;
                }
            }
            if !found {
                bad.push(format!("{name}: {w:?} not shown"));
                break;
            }
        }
        if let Some(extra) = got.get(at..).filter(|r| !r.is_empty()) {
            bad.push(format!("{name}: more rows than the capture {extra:?}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Every capture compared exactly: its name, the command typed before
/// F4 and the keys. V7R1M0's where the command is the same at V7R5M0.
const CASES: &[(&str, &str, &[u8])] = &[
    ("prompt-addcomsnmp", "?ADDCOMSNMP", &[]),
    ("prompt-chgcomsnmp", "?CHGCOMSNMP", &[]),
    ("prompt-chgcomsnmp-f10", "?CHGCOMSNMP", &[10]),
    ("prompt-rmvcomsnmp", "?RMVCOMSNMP", &[]),
    ("prompt-chgusrsnmp", "?CHGUSRSNMP", &[]),
    ("prompt-rmvusrsnmp", "?RMVUSRSNMP", &[]),
    ("prompt-strtrpmgr", "?STRTRPMGR", &[]),
    ("prompt-endtrpmgr", "?ENDTRPMGR", &[]),
    ("prompt-strtcpsvr-snmp", "?STRTCPSVR SERVER(*SNMP)", &[]),
    ("prompt-endtcpsvr-snmp", "?ENDTCPSVR SERVER(*SNMP)", &[]),
];

#[test]
fn prompts_match_the_captures() {
    let mut bad = Vec::new();
    for (name, text, keys) in CASES {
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
            bad.push(format!("{name} ({keys:?}):\n{}", diffs.join("\n")));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} differ:\n{}",
        bad.len(),
        CASES.len(),
        bad.join("\n\n")
    );
}

/// An XML element's attributes as pairs.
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

fn def(name: &str) -> CmdDef {
    let src = sys_cpps::defs::source(name).unwrap_or_else(|| panic!("{name} has no definition"));
    cmd::source::compile(name, src).unwrap_or_else(|e| panic!("{name}: {e:?}"))
}

/// The scalar a parameter (or element) is, as the XML names it.
fn xml_type(p: &Parm) -> String {
    use cmd::def::ParmType as T;
    match &p.ty {
        T::Elem { .. } => "ELEM".into(),
        t => t.text().trim_start_matches('*').to_string(),
    }
}

/// The values of an XML block (`SngVal`, `SpcVal`, `Values`) in order,
/// with their mapped values; an unmapped value maps to itself.
fn values(x: &str, tag: &str) -> Vec<(String, String)> {
    x.split(&format!("<{tag}>"))
        .nth(1)
        .and_then(|s| s.split(&format!("</{tag}>")).next())
        .map(|s| {
            s.split("<Value ")
                .skip(1)
                .map(|v| {
                    let va = attrs(v);
                    let val = get(&va, "Val").unwrap_or("").to_string();
                    let to = get(&va, "MapTo").map_or_else(|| val.clone(), str::to_string);
                    (val, to)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn ours_values(v: &[cmd::def::Special]) -> Vec<(String, String)> {
    v.iter()
        .map(|s| {
            let to = s.to.clone().unwrap_or_else(|| s.from.clone());
            // `(*NONE '')`: the empty string, as the XML writes it.
            let to = to
                .strip_prefix('\'')
                .and_then(|t| t.strip_suffix('\''))
                .map_or(to.clone(), str::to_string);
            (s.from.clone(), to)
        })
        .collect()
}

fn plain(v: &[String]) -> Vec<(String, String)> {
    v.iter().map(|s| (s.clone(), s.clone())).collect()
}

/// What differs from IBM on purpose: (command, keyword, check).
/// `*HEX` is no type of definitions here (CHGSNMPA.cmd says so).
const KNOWN: &[(&str, &str, &str)] = &[
    ("CHGSNMPA", "TRPMGR", "element Message type type"),
    ("CHGSNMPA", "TRPMGR", "element Message type length"),
];

/// One parameter or element against its XML: type, length, prompt,
/// default, how many, restricted, key, the values and `PMTCTL`.
fn check_one(what: &str, a: &[(String, String)], x: &str, p: &Parm, out: &mut Vec<String>) {
    let mut check = |c: &str, ok: bool| {
        if !ok {
            out.push(format!("{what} {c}"));
        }
    };
    check("type", get(a, "Type") == Some(xml_type(p).as_str()));
    check("prompt", get(a, "Prompt") == Some(p.prompt_text()));
    check(
        "min",
        get(a, "Min").and_then(|v| v.parse::<u16>().ok()) == Some(p.min),
    );
    check(
        "max",
        get(a, "Max").and_then(|v| v.parse::<u16>().ok()) == Some(p.max),
    );
    check("default", get(a, "Dft") == p.dft.as_deref());
    check("restricted", (get(a, "Rstd") == Some("YES")) == p.rstd);
    if let Some(k) = get(a, "KeyParm") {
        check("key", (k == "YES") == p.keyparm);
    }
    if let Some(len) = get(a, "Len") {
        check("length", p.length().len == len.parse::<u32>().unwrap_or(0));
    }
    if let (Some(lo), Some(hi)) = (get(a, "RangeMinVal"), get(a, "RangeMaxVal")) {
        check(
            "range",
            p.range.as_ref().map(|(l, h)| (l.as_str(), h.as_str())) == Some((lo, hi)),
        );
    }
    let label = matches!(p.pmtctl, Some(PmtCtlRef::Label { .. }));
    check("PMTCTL", (get(a, "PmtCtl") == Some("PMTCTL")) == label);
    // The blocks before the first element are the parameter's own.
    let own = &x[..x.find("<Elem ").unwrap_or(x.len())];
    let sng = ours_values(&p.sngval);
    check(
        &format!("single values {sng:?}"),
        values(own, "SngVal") == sng,
    );
    let spc = ours_values(&p.spcval);
    check(
        &format!("special values {spc:?}"),
        values(own, "SpcVal") == spc,
    );
    let v = plain(&p.values);
    check(&format!("values {v:?}"), values(own, "Values") == v);
}

/// A command against its XML; the differences, `KNOWN` aside.
fn check_cmd(name: &str, dir: &str) -> Vec<String> {
    let x = std::fs::read_to_string(root().join(format!("oracle/snmp/{dir}/{name}.xml")))
        .expect("the XML");
    let d = def(name);
    let mut bad = Vec::new();
    let ca = attrs(x.split("<Parm ").next().unwrap_or(""));
    if get(&ca, "Prompt") != Some(d.prompt.as_str()) {
        bad.push(format!("{name} prompt {:?}", d.prompt));
    }
    if get(&ca, "HlpPnlGrp") != d.hlppnlgrp.as_ref().map(|q| q.name.as_str()) {
        bad.push(format!("{name} HLPPNLGRP"));
    }
    if get(&ca, "HlpID") != d.hlpid.as_deref() {
        bad.push(format!("{name} HLPID {:?}", d.hlpid));
    }
    if get(&ca, "PmtOvrPgm") != d.pmtovrpgm.as_ref().map(|q| q.name.as_str()) {
        bad.push(format!("{name} PMTOVRPGM {:?}", d.pmtovrpgm));
    }
    if !d.parms.is_empty() {
        let maxpos = get(&ca, "MaxPos").and_then(|v| v.parse::<u8>().ok());
        if maxpos != d.maxpos {
            bad.push(format!("{name} MAXPOS {:?}", d.maxpos));
        }
    }
    let parms: Vec<&str> = x.split("<Parm ").skip(1).collect();
    if parms.len() != d.parms.len() {
        bad.push(format!("{name}: {} parameters", d.parms.len()));
        return bad;
    }
    for (px, p) in parms.iter().zip(&d.parms) {
        let px = px.split("</Parm>").next().unwrap_or(px);
        let a = attrs(px.split('>').next().unwrap_or(""));
        let kwd = get(&a, "Kwd").unwrap_or("");
        if p.kwd != kwd {
            bad.push(format!("{name}: {} where {kwd} is", p.kwd));
            continue;
        }
        let mut out = Vec::new();
        check_one("", &a, px, p, &mut out);
        let elems: Vec<&str> = px.split("<Elem ").skip(1).collect();
        if elems.len() != p.items.len() {
            out.push(format!(" {} elements", p.items.len()));
        }
        for (ex, e) in elems.iter().zip(&p.items) {
            let ex = ex.split("</Elem>").next().unwrap_or(ex);
            let ea = attrs(ex.split('>').next().unwrap_or(""));
            let what = format!("element {}", get(&ea, "Prompt").unwrap_or(""));
            check_one(&what, &ea, ex, e, &mut out);
        }
        for o in out {
            let o = o.trim().to_string();
            let known = KNOWN
                .iter()
                .any(|(c, k, w)| *c == name && *k == kwd && o.starts_with(w));
            if !known {
                bad.push(format!("{name} {kwd}: {o}"));
            }
        }
    }
    bad
}

/// Every SNMP command is V7R5M0's, parameter for parameter; the trap
/// manager's, which V7R5M0 no longer has, V7R1M0's.
#[test]
fn definitions_match_the_xml() {
    let mut bad = Vec::new();
    for name in [
        "CFGTCPSNMP",
        "CHGSNMPA",
        "ADDCOMSNMP",
        "CHGCOMSNMP",
        "RMVCOMSNMP",
        "ADDUSRSNMP",
        "CHGUSRSNMP",
        "RMVUSRSNMP",
        "ADDVACSNMP",
        "CHGVACSNMP",
        "RMVVACSNMP",
    ] {
        bad.extend(check_cmd(name, "cmdd75"));
    }
    for name in ["STRTRPMGR", "ENDTRPMGR"] {
        bad.extend(check_cmd(name, "cmdd71"));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The shipped attributes in keyword form are what `CHGSNMPA` takes.
#[test]
fn the_override_values_are_the_commands_keywords() {
    let form = snmp::config::Attributes::default().keyword_form();
    let mut src = source();
    let mut env = Env::new(&mut src);
    analyze(&mut env, &format!("CHGSNMPA {form}")).unwrap_or_else(|e| panic!("{form}: {e}"));
}

/// Where they run: the configuration in the service, the trap manager
/// refused.
#[test]
fn where_they_run() {
    use sys_cpps::Site;
    for c in [
        "CHGSNMPA",
        "ADDCOMSNMP",
        "CHGCOMSNMP",
        "RMVCOMSNMP",
        "ADDUSRSNMP",
        "CHGUSRSNMP",
        "RMVUSRSNMP",
        "ADDVACSNMP",
        "CHGVACSNMP",
        "RMVVACSNMP",
    ] {
        assert_eq!(
            sys_cpps::entry(c).map(|e| e.site),
            Some(Site::Service),
            "{c}"
        );
    }
    for c in ["STRTRPMGR", "ENDTRPMGR"] {
        let e = sys_cpps::entry(c).expect(c);
        assert_eq!(e.site, Site::Stub, "{c}");
        assert_eq!(e.stub.as_deref(), Some("CPD9D60"), "{c}");
    }
}
