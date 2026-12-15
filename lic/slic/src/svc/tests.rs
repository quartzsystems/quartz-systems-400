// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A console word's failure is an escape through the bridge, in every
//! area; its success is none.

use std::sync::Arc;

use blockdev::{BlockDev, MemBlockDev};
use qsname::Name;
use stg::proto::CmdReply;
use store::obj::{CreateParams, ops, types};
use store::{FormatParams, Store, StoreConfig};

use crate::ipl::system::System;

const NOW: u64 = 1_767_225_600;

/// A system without an object store.
fn bare() -> System {
    System::new(
        crate::platform::console::Outputs::open(),
        crate::ipl::cmdline::Boot::parse(""),
    )
}

/// A system with QGPL, QUSRSYS, QSPL and the shipped work management
/// objects.
fn system() -> System {
    let d = Arc::new(MemBlockDev::with_seed(16384, 13));
    let params = FormatParams {
        asp_number: 1,
        asp_uuid: [4; 16],
        unit_uuids: vec![[5; 16]],
        unit_serials: Vec::new(),
        wal_pages: 128,
        now: NOW,
    };
    let mut store = Store::format(
        vec![Box::new(d) as Box<dyn BlockDev>],
        &params,
        StoreConfig::default(),
    )
    .unwrap();
    let mut t = store.begin().unwrap();
    let qsys = ops::bootstrap(&mut t, NOW, "QS400").unwrap();
    for lib in ["QGPL", "QUSRSYS", "QSPL"] {
        ops::create(
            &mut t,
            &CreateParams {
                library: qsys,
                name: Name::parse(lib).unwrap(),
                type_code: types::LIB,
                attribute: String::new(),
                text: String::new(),
                owner: "QSYS".into(),
                system: "QS400".into(),
                now: NOW,
                by_system: true,
            },
        )
        .unwrap();
    }
    let stamp = wm::obj::Stamp {
        owner: "QSYS".into(),
        system: "QS400".into(),
        now: NOW,
    };
    wm::obj::shipped::install(&mut t, qsys, &stamp).unwrap();
    t.commit().unwrap();
    let mut system = bare();
    system.storage = Some(crate::ipl::storage::Storage {
        store,
        qsys: Some(qsys),
        fresh: false,
        recovery: store::Recovery::default(),
        devices: Vec::new(),
        resume: None,
    });
    system.jobs.add(wm::table::JobInfo {
        name: "QPADEV0001".into(),
        user: "QSECOFR".into(),
        number: 123,
        handle: 123,
        ..wm::table::JobInfo::default()
    });
    system.current_job = 123;
    system
}

/// One command of each area the bridge reaches.
const AREAS: &[&str] = &[
    "CRTJOBD JOBD(QGPL/CFJOBD) TEXT('job description')",
    "CRTOUTQ OUTQ(QGPL/CFOUTQ)",
    "CRTSBSD SBSD(QGPL/CFSBS) POOLS((1 *BASE))",
    "CRTMSGQ MSGQ(QGPL/CFMSGQ)",
    "GRTOBJAUT OBJ(QGPL/CFMSGQ) OBJTYPE(*MSGQ) USER(*PUBLIC) AUT(*USE)",
];

fn first_id(r: &CmdReply) -> Option<String> {
    crate::cpp::leading_msgid(r.text.lines().next().unwrap_or("").trim())
        .filter(|id| !id.starts_with("CPC") && !id.starts_with("CPI"))
        .map(str::to_string)
}

/// The escape a failure gives: the identifier leading its text, else
/// the function check; never a completion.
fn assert_escape(cmd: &str, r: &CmdReply) {
    let e = r
        .escape
        .as_ref()
        .unwrap_or_else(|| panic!("{cmd}: no escape: {}", r.text));
    let want = first_id(r).unwrap_or_else(|| sys_cpps::check::ESCAPE.to_string());
    assert_eq!(e.msgid, want, "{cmd}: {}", r.text);
    assert!(
        r.messages.iter().all(|m| m.kind != 4),
        "{cmd}: a completion"
    );
}

/// Without a store each fails in plain text: `CPF9898`, the text kept.
#[test]
fn a_failure_in_plain_text_is_the_function_check() {
    let mut s = bare();
    for cmd in AREAS {
        let r = crate::cpp::run_cl(&mut s, cmd);
        let e = r
            .escape
            .as_ref()
            .unwrap_or_else(|| panic!("{cmd}: no escape: {}", r.text));
        assert_eq!(e.msgid, sys_cpps::check::ESCAPE, "{cmd}: {}", r.text);
        assert!(
            r.text.contains("object store not open"),
            "{cmd}: {}",
            r.text
        );
    }
}

/// With a store each works, without an escape; done again, each fails
/// with an escape.
#[test]
fn success_is_no_escape_and_a_repeat_fails() {
    let mut s = system();
    for cmd in AREAS {
        let r = crate::cpp::run_cl(&mut s, cmd);
        assert!(r.escape.is_none(), "{cmd}: {:?} {}", r.escape, r.text);
    }
    for cmd in &AREAS[..4] {
        let r = crate::cpp::run_cl(&mut s, cmd);
        assert_escape(cmd, &r);
    }
    let r = crate::cpp::run_cl(
        &mut s,
        "GRTOBJAUT OBJ(QGPL/NOSUCH) OBJTYPE(*MSGQ) USER(*PUBLIC) AUT(*USE)",
    );
    assert_escape("GRTOBJAUT", &r);
}

/// The console's own words: the objects, the IFS, an unknown word.
#[test]
fn console_words_report_their_failures() {
    let mut s = system();
    let run = |s: &mut System, line: &str| crate::stgsvc::exec::run_checked(s, line);
    let (text, failed) = run(&mut s, "obj crt *DTAARA QGPL/CFDTA");
    assert!(!failed, "{text}");
    let (text, failed) = run(&mut s, "obj crt *DTAARA QGPL/CFDTA");
    assert!(failed, "{text}");
    let (text, failed) = run(&mut s, "obj dlt *DTAARA QGPL/NOSUCH");
    assert!(failed, "{text}");
    let (text, failed) = run(&mut s, "dtaq snd QGPL/NOSUCH x");
    assert!(failed, "{text}");
    // No IFS here: a word on it fails, the bare report does not.
    let (text, failed) = run(&mut s, "ifs mkdir /cf");
    assert!(failed, "{text}");
    let (text, failed) = run(&mut s, "ifs");
    assert!(!failed, "{text}");
    let (text, failed) = run(&mut s, "sysdump show NOSUCH");
    assert!(failed, "{text}");
    let (text, failed) = run(&mut s, "nosuchword");
    assert!(failed, "{text}");
    // The flag does not outlive its line.
    let (text, failed) = run(&mut s, "wrksbs");
    assert!(!failed, "{text}");
}

/// A command the service runs over a console line: its failure is an
/// escape, not the completion message; its success the completion.
#[test]
fn a_direct_commands_failure_is_an_escape() {
    let mut s = system();
    let cmd = "DSPDTAARA DTAARA(QGPL/NOSUCH)";
    let r = crate::cpp::run_cl(&mut s, cmd);
    assert_escape(cmd, &r);
    let r = crate::cpp::run_cl(&mut s, "CRTDTAARA DTAARA(QGPL/CFDTA) TYPE(*CHAR) LEN(10)");
    assert!(r.escape.is_none(), "{:?} {}", r.escape, r.text);
    let r = crate::cpp::run_cl(&mut s, "DLTDTAARA DTAARA(QGPL/CFDTA)");
    assert!(r.escape.is_none(), "{:?} {}", r.escape, r.text);
    assert!(r.messages.iter().any(|m| m.kind == 4), "a completion");
}

/// `DLTDTAQ` and `DLTDTAARA` of what is not there: `CPF2105` for the
/// object, `CPF2110` for the library, not a function check.
#[test]
fn deleting_a_missing_queue_or_area_is_not_found() {
    let mut s = system();
    for (cmd, id) in [
        ("DLTDTAQ DTAQ(QGPL/NOSUCH)", "CPF2105"),
        ("DLTDTAARA DTAARA(QGPL/NOSUCH)", "CPF2105"),
        ("DLTDTAQ DTAQ(NOLIB/NOSUCH)", "CPF2110"),
        ("DLTDTAQ DTAQ(NOSUCH)", "CPF2105"),
    ] {
        let r = crate::cpp::run_cl(&mut s, cmd);
        let got = r.escape.as_ref().map(|m| m.msgid.as_str());
        assert_eq!(got, Some(id), "{cmd}: {}", r.text);
    }
    let r = crate::cpp::run_cl(&mut s, "CRTDTAQ DTAQ(QGPL/GONE) MAXLEN(10)");
    assert!(r.escape.is_none(), "{:?} {}", r.escape, r.text);
    let r = crate::cpp::run_cl(&mut s, "DLTDTAQ DTAQ(QGPL/GONE)");
    assert!(r.escape.is_none(), "{:?} {}", r.escape, r.text);
    assert!(r.messages.iter().any(|m| m.kind == 4), "a completion");
    // Through the library list.
    let r = crate::cpp::run_cl(&mut s, "CRTDTAQ DTAQ(QGPL/BYLIBL) MAXLEN(10)");
    assert!(r.escape.is_none(), "{:?} {}", r.escape, r.text);
    let r = crate::cpp::run_cl(&mut s, "DLTDTAQ DTAQ(BYLIBL)");
    assert!(r.escape.is_none(), "{:?} {}", r.escape, r.text);
    let r = crate::cpp::run_cl(&mut s, "DLTDTAQ DTAQ(QGPL/BYLIBL)");
    assert_eq!(r.escape.map(|m| m.msgid), Some("CPF2105".into()));
}

/// An install response file's `telnet-alwssl` and `security-audit`
/// over a store in memory: as `CHGTELNA` and `CHGSECAUD` set them.
#[test]
fn install_answers_telnet_tls_and_auditing() {
    use crate::stgsvc::tcp::store::{install_telnet_ssl, load};
    let mut s = system();
    let c = install_telnet_ssl(&mut s, "*ONLY").unwrap();
    assert_eq!(c.as_deref(), Some("CHGTELNA ALWSSL(*ONLY)"));
    let cfg = load(&mut s).unwrap();
    let telnet = cfg.servers.get("*TELNET").unwrap();
    assert_eq!(telnet.get("ALWSSL"), Some("*ONLY"));
    assert!(telnet.autostart);
    assert!(!cfg.servers.get("*FTP").unwrap().autostart);
    assert_eq!(install_telnet_ssl(&mut s, "*ONLY").unwrap(), None);

    s.sysvals = Some(sysval::SysVals::empty(&crate::ipl::sysvals::host_info()).unwrap());
    assert!(!crate::stgsvc::security::audit_journal_exists(&mut s));
    let out = crate::svc::security::install_auditing(&mut s).unwrap();
    assert!(out.contains("QAUDJRN"), "{out}");
    assert!(crate::stgsvc::security::audit_journal_exists(&mut s));
    let v = crate::svc::security::sysvals(&s);
    assert!(v["QAUDCTL"].contains("*AUDLVL"), "{v:?}");
    assert!(
        v["QAUDLVL"].contains("*AUTFAIL") && v["QAUDLVL"].contains("*SECURITY"),
        "{}",
        v["QAUDLVL"]
    );
}
