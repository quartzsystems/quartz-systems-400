// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SNMP: the pages against their approved renderings
//! (`tests/golden/nav/snmp-*.html`; `QS400_UPDATE_GOLDEN=1` rewrites
//! them after a deliberate change), and the changes the forms make over
//! the fixture's agent.

#![allow(clippy::many_single_char_names)]

mod common;

use common::{Browser, golden};
use navigator::env::Audit;
use navigator::env::snmp::SnmpAdmin as _;
use qsweb::golden::{Normalize, diff};
use snmp::config::user::PrivProtocol;

/// The page at `route`, served with 200.
fn ok(b: &mut Browser, route: &str) -> String {
    let r = b.get(route);
    assert_eq!(r.status, 200, "{route}: {}", r.text());
    r.text()
}

/// Compare `served` with approved page `file`, or write it.
fn approved(b: &Browser, served: &str, file: &str) {
    let path = format!("{}/tests/golden/{file}", env!("CARGO_MANIFEST_DIR"));
    if std::env::var_os("QS400_UPDATE_GOLDEN").is_some() {
        let text = served.replace(&b.csrf, "CSRF");
        std::fs::write(&path, text).expect("writes the golden page");
        return;
    }
    let g = golden(file);
    if let Some(d) = diff(
        served,
        &g,
        &Normalize {
            url: &|_| None,
            script: Some(navigator::BRAND.nav_path),
        },
    ) {
        panic!("{file} differs from the served page at {d}");
    }
}

fn cfg(b: &Browser) -> snmp::config::Config {
    b.fx.snmp.read("QSECOFR").unwrap().config
}

const LOC: Option<&str> = Some("/qs400/navigator/snmp");

#[test]
fn pages_are_the_approved_ones() {
    let mut b = Browser::signed_on();
    for (route, file) in [
        ("/snmp", "nav/snmp.html"),
        ("/snmp/agent/confirm?op=end", "nav/snmp-end.html"),
        (
            "/snmp/trpmgr/confirm?op=start",
            "nav/snmp-trpmgr-start.html",
        ),
        ("/snmp/attrs", "nav/snmp-attrs.html"),
        ("/snmp/com", "nav/snmp-com.html"),
        ("/snmp/com/add", "nav/snmp-com-add.html"),
        ("/snmp/com/1", "nav/snmp-com-props.html"),
        ("/snmp/com/0/confirm", "nav/snmp-com-remove.html"),
        ("/snmp/usr", "nav/snmp-usr.html"),
        ("/snmp/usr/add", "nav/snmp-usr-add.html"),
        ("/snmp/usr/0", "nav/snmp-usr-props.html"),
        ("/snmp/vacm", "nav/snmp-vacm.html"),
        ("/snmp/vacm/0", "nav/snmp-vacm-props.html"),
        ("/snmp/trap", "nav/snmp-trap.html"),
        ("/snmp/trap/0", "nav/snmp-trap-props.html"),
        ("/snmp/trap/local", "nav/snmp-trap-local.html"),
    ] {
        let t = ok(&mut b, route);
        approved(&b, &t, file);
    }
    for key in [
        "snmp",
        "snmpattrs",
        "snmpcom",
        "snmpusr",
        "snmpvacm",
        "snmptrap",
    ] {
        assert!(
            navigator::help::TOPICS.iter().any(|t| t.key == key),
            "help {key}"
        );
    }
    assert_eq!(b.get("/snmp/com/9").status, 404);
}

#[test]
fn communities_are_added_changed_and_removed() {
    let mut b = Browser::signed_on();
    let fields = |extra: &[(&'static str, &'static str)]| {
        let mut f = vec![
            ("a0", "10.2.0.0"),
            ("m0", "255.255.0.0"),
            ("a1", "10.3.0.7"),
            ("m1", ""),
            ("objacc", "*READ"),
            ("logset", "*SNMPATR"),
            ("logget", "*NO"),
        ];
        f.extend_from_slice(extra);
        f
    };
    let r = b.post(
        "/snmp/com/add",
        &fields(&[("ok", "OK"), ("name", "branch"), ("ascii", "*YES")]),
    );
    assert_eq!(r.header("Location"), Some("/qs400/navigator/snmp/com"));
    let c = cfg(&b);
    let n = c.communities.iter().find(|c| c.name == "branch").unwrap();
    assert_eq!(n.managers.len(), 2);
    assert_eq!(n.managers[1].mask, "255.255.255.255");
    assert!(ok(&mut b, "/snmp/com").contains("TCP4051"));
    // The same name again is refused, on the form.
    let r = b.post(
        "/snmp/com/add",
        &fields(&[("ok", "OK"), ("name", "branch"), ("ascii", "*YES")]),
    );
    assert_eq!(r.status, 200);
    assert!(r.text().contains("TCP4008"), "{}", r.text());
    // Change: write access, Apply stays on the page.
    let mut f = fields(&[("apply", "Apply")]);
    f[4] = ("objacc", "*WRITE");
    let r = b.post("/snmp/com/2", &f);
    assert_eq!(r.header("Location"), Some("/qs400/navigator/snmp/com/2"));
    assert_eq!(
        cfg(&b).communities[2].access,
        snmp::config::community::ComAccess::Own(snmp::config::Access::Write)
    );
    // Remove public.
    let r = b.post("/snmp/com/0/confirm", &[("ok", "OK")]);
    assert_eq!(r.header("Location"), Some("/qs400/navigator/snmp/com"));
    assert!(!cfg(&b).communities.iter().any(|c| c.name == "public"));
}

#[test]
fn users_keep_their_keys_unless_given() {
    let mut b = Browser::signed_on();
    let r = b.post(
        "/snmp/usr/add",
        &[
            ("ok", "OK"),
            ("name", "nms01"),
            ("autpcl", "*HMACSHA256"),
            ("autpwd", "first-secret-1"),
            ("pvypcl", "*CFBAES"),
            ("pvypwd", "second-secret-2"),
            ("stgtype", "*NONVOLATILE"),
            ("logset", "*SNMPATR"),
            ("logget", "*SNMPATR"),
        ],
    );
    assert_eq!(r.header("Location"), Some("/qs400/navigator/snmp/usr"));
    // The form never shows a password.
    let t = ok(&mut b, "/snmp/usr/2");
    assert!(!t.contains("first-secret-1"), "{t}");
    // Privacy off, passwords left blank: the authentication key stays.
    let r = b.post(
        "/snmp/usr/2",
        &[
            ("ok", "OK"),
            ("autpcl", "*HMACSHA256"),
            ("autpwd", ""),
            ("pvypcl", "*NONE"),
            ("pvypwd", ""),
            ("stgtype", "*NONVOLATILE"),
            ("logset", "*SNMPATR"),
            ("logget", "*SNMPATR"),
        ],
    );
    assert_eq!(r.header("Location"), Some("/qs400/navigator/snmp/usr"));
    let u = cfg(&b)
        .users
        .into_iter()
        .find(|u| u.name == "nms01")
        .unwrap();
    assert_eq!(u.privacy, PrivProtocol::None);
    // A user with privacy but no password for it is refused on the form.
    let r = b.post(
        "/snmp/usr/add",
        &[
            ("ok", "OK"),
            ("name", "nms02"),
            ("autpcl", "*HMACSHA"),
            ("autpwd", "first-secret-1"),
            ("pvypcl", "*CFBAES"),
            ("pvypwd", ""),
            ("stgtype", "*NONVOLATILE"),
            ("logset", "*SNMPATR"),
            ("logget", "*SNMPATR"),
        ],
    );
    assert_eq!(r.status, 200);
    assert!(r.text().contains("value=\"nms02\""), "{}", r.text());
    let r = b.post("/snmp/usr/2/confirm", &[("ok", "OK")]);
    assert_eq!(r.header("Location"), Some("/qs400/navigator/snmp/usr"));
    assert_eq!(cfg(&b).users.len(), 2);
}

#[test]
fn rules_attributes_and_trap_managers() {
    let mut b = Browser::signed_on();
    let r = b.post(
        "/snmp/vacm/add",
        &[
            ("ok", "OK"),
            ("name", "tcpwrite"),
            ("acctype", "*INCLUDE"),
            ("viewtype", "*READ *WRITE"),
            ("objid", "*TCP 1.3.6.1.2.1.31"),
            ("usrname", "monitor"),
        ],
    );
    assert_eq!(r.header("Location"), Some("/qs400/navigator/snmp/vacm"));
    let rule = cfg(&b)
        .rules
        .into_iter()
        .find(|r| r.name == "TCPWRITE")
        .unwrap();
    assert_eq!(rule.objects.len(), 2);
    assert!(rule.views.write && !rule.views.notify);
    // A bad object ID is refused before anything is sent.
    let r = b.post(
        "/snmp/vacm/add",
        &[
            ("ok", "OK"),
            ("name", "bad"),
            ("acctype", "*INCLUDE"),
            ("viewtype", "*ALL"),
            ("objid", "1.x.3"),
            ("usrname", ""),
        ],
    );
    assert_eq!(r.status, 200);
    assert!(r.text().contains("TCP402D"), "{}", r.text());
    // Attributes: a default time-out over the maximum is refused.
    let attrs = |dft: &'static str| {
        vec![
            ("ok", "OK"),
            ("sysd", "*SYSGEN"),
            ("contact", "*CNTINF"),
            ("location", "Building 2"),
            ("autostart", "*YES"),
            ("v3", "*V3ONLY"),
            ("objacc", "*READ"),
            ("auttrp", "*NO"),
            ("engid", "*SYSGEN"),
            ("logset", "*YES"),
            ("logget", "*NO"),
            ("logtrp", "*NO"),
            ("dfttimeout", dft),
            ("maxtimeout", "60"),
            ("stcitv", "30"),
        ]
    };
    let r = b.post("/snmp/attrs", &attrs("90"));
    assert_eq!(r.status, 200);
    let r = b.post("/snmp/attrs", &attrs("10"));
    assert_eq!(r.header("Location"), LOC);
    let a = cfg(&b).attrs;
    assert_eq!(
        (a.default_timeout, a.v3.keyword(), a.auth_traps),
        (10, "*V3ONLY", false)
    );
    assert_eq!(a.trap_managers.len(), 1, "the trap managers stay");
    // A trap manager added, then the local trap manager.
    let r = b.post(
        "/snmp/trap/add",
        &[
            ("ok", "OK"),
            ("address", "10.1.20.6"),
            ("mask", ""),
            ("kind", "*INFORMV3"),
            ("name", "monitor"),
            ("ascii", "*YES"),
        ],
    );
    assert_eq!(r.header("Location"), Some("/qs400/navigator/snmp/trap"));
    let r = b.post(
        "/snmp/trap/local",
        &[
            ("ok", "OK"),
            ("start", "*YES"),
            ("forward", "*YES"),
            ("user", "monitor"),
            ("inform", ""),
        ],
    );
    assert_eq!(r.header("Location"), Some("/qs400/navigator/snmp/trap"));
    let a = cfg(&b).attrs;
    assert_eq!(a.trap_managers.len(), 2);
    assert_eq!(a.local_trap_manager.user.as_deref(), Some("monitor"));
    let r = b.post("/snmp/trap/0/confirm", &[("ok", "OK")]);
    assert_eq!(r.header("Location"), Some("/qs400/navigator/snmp/trap"));
    assert_eq!(cfg(&b).attrs.trap_managers[0].address, "10.1.20.6");
}

#[test]
fn the_agent_and_trap_manager_start_and_end() {
    let mut b = Browser::signed_on();
    let r = b.post(
        "/snmp/trpmgr/confirm?op=start",
        &[("ok", "OK"), ("fwdtrp", "*NO")],
    );
    assert_eq!(r.header("Location"), LOC);
    assert!(
        b.fx.snmp
            .read("QSECOFR")
            .unwrap()
            .status
            .trap_manager_active()
    );
    let t = ok(&mut b, "/snmp");
    assert!(t.contains("TCP1A07") && t.contains("QTMSNMPTRP"), "{t}");
    // Started already: refused.
    let r = b.post("/snmp/trpmgr/confirm?op=start", &[("ok", "OK")]);
    assert_eq!(r.header("Location"), LOC);
    assert!(ok(&mut b, "/snmp").contains("TCP1A08"));
    let r = b.post("/snmp/agent/confirm?op=end", &[("ok", "OK")]);
    assert_eq!(r.header("Location"), LOC);
    assert!(ok(&mut b, "/snmp").contains("TCP1A0A"));
}

#[test]
fn without_iosyscfg_nothing_is_read_or_changed() {
    let mut w = Browser::as_user("QPGMR");
    assert_eq!(w.get("/snmp").status, 403);
    assert_eq!(w.get("/snmp/com").status, 403);
    let r = w.post("/snmp/com/0/confirm", &[("ok", "OK")]);
    assert_eq!(r.status, 403);
    let r = w.post("/snmp/agent/confirm?op=end", &[("ok", "OK")]);
    assert_eq!(r.status, 403);
    assert_eq!(cfg(&w).communities.len(), 2);
    assert!(w.fx.snmp.read("QSECOFR").unwrap().status.agent_active());
    assert!(
        w.fx.system
            .audit
            .lock()
            .unwrap()
            .iter()
            .any(|a| matches!(a, Audit::Refused { need, .. } if need == "*IOSYSCFG"))
    );
}
