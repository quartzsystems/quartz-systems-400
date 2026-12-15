// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Diagnostics: the pages against their approved renderings
//! (`tests/golden/nav/netdiag*.html`; `QS400_UPDATE_GOLDEN=1` rewrites
//! them after a deliberate change), and each form over the fixture's
//! diagnostics: a run started and followed, cancel, the checks, the
//! rate limit, the tables, and the trace's `*SERVICE`.

#![allow(clippy::many_single_char_names)]

mod common;

use common::{Browser, golden};
use navigator::env::Audit;
use navigator::env::netdiag::Diag as _;
use qsweb::golden::{Normalize, diff};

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

/// Start `kind` with `fields`: the run's route.
fn start(b: &mut Browser, kind: &str, fields: &[(&str, &str)]) -> String {
    let mut f = vec![("run", "Run")];
    f.extend_from_slice(fields);
    let r = b.post(&format!("/tcp/diag/run/{kind}"), &f);
    assert_eq!(r.status, 303, "{}", r.text());
    r.header("Location").unwrap().to_string()
}

#[test]
fn pages_are_the_approved_ones() {
    let mut b = Browser::signed_on();
    let t = ok(&mut b, "/tcp/diag");
    approved(&b, &t, "nav/netdiag.html");
    let ping = start(&mut b, "ping", &[("host", "router.example")]);
    let t = ok(&mut b, &ping);
    approved(&b, &t, "nav/netdiag-ping.html");
    let route = start(&mut b, "route", &[("host", "10.0.10.1"), ("lookup", "*NO")]);
    let t = ok(&mut b, &route);
    approved(&b, &t, "nav/netdiag-route.html");
    let dns = start(
        &mut b,
        "lookup",
        &[("name", "router.example"), ("type", "A")],
    );
    let t = ok(&mut b, &dns);
    approved(&b, &t, "nav/netdiag-lookup.html");
    let tls = start(
        &mut b,
        "connect",
        &[("host", "router.example"), ("port", "443"), ("tls", "on")],
    );
    let t = ok(&mut b, &tls);
    approved(&b, &t, "nav/netdiag-connect.html");
    let slow = start(&mut b, "ping", &[("host", "slow.example")]);
    let t = ok(&mut b, &slow);
    approved(&b, &t, "nav/netdiag-running.html");
    // The page with every section's latest run.
    let t = ok(&mut b, "/tcp/diag");
    approved(&b, &t, "nav/netdiag-results.html");
    for key in ["netdiag", "netdiagrun"] {
        assert!(
            navigator::help::TOPICS.iter().any(|t| t.key == key),
            "help {key}"
        );
    }
    assert_eq!(b.get("/tcp/diag/nosuch").status, 404);
}

#[test]
fn a_running_diagnostic_reloads_and_is_cancelled() {
    let mut b = Browser::as_user("QPGMR");
    let run = start(&mut b, "ping", &[("host", "slow.example")]);
    let t = ok(&mut b, &run);
    assert!(t.contains("http-equiv=\"refresh\""), "{t}");
    assert!(t.contains("Running") && t.contains("value=\"Cancel\""));
    let r = b.post(&format!("{run}/cancel"), &[("cancel", "Cancel")]);
    assert_eq!(r.header("Location"), Some(run.as_str()));
    let t = ok(&mut b, &run);
    assert!(!t.contains("http-equiv=\"refresh\""));
    assert!(t.contains("TCP1D23") && t.contains("Cancelled"), "{t}");
    // Another profile does not see it.
    let mut q = Browser::as_user("QSYSOPR");
    let r = q.get(&run);
    assert_eq!(r.header("Location"), Some("/qs400/navigator/tcp/diag"));
    assert!(ok(&mut q, "/tcp/diag").contains("TCP1D22"));
}

#[test]
fn a_failed_run_shows_its_message() {
    let mut b = Browser::signed_on();
    let run = start(&mut b, "ping", &[("host", "nowhere.example")]);
    let t = ok(&mut b, &run);
    assert!(t.contains("TCP3202") && t.contains("Failed"), "{t}");
    assert!(t.contains("/msg/TCP3202"), "the ID links to its help");
}

#[test]
fn the_forms_are_checked_before_anything_runs() {
    let mut b = Browser::signed_on();
    for (kind, fields, id) in [
        ("ping", vec![("host", "")], "CPD0015"),
        (
            "ping",
            vec![("host", "a.example"), ("packets", "500")],
            "CPD0093",
        ),
        ("ping", vec![("host", "a.example; ls")], "CPD0084"),
        (
            "route",
            vec![("host", "a.example"), ("probe", "*TCP")],
            "CPD0084",
        ),
        (
            "lookup",
            vec![("name", "a.example"), ("type", "AXFR")],
            "CPD0084",
        ),
        ("connect", vec![("host", "a.example")], "CPD0015"),
        (
            "connect",
            vec![("host", "a.example"), ("port", "70000")],
            "CPD0093",
        ),
    ] {
        let mut f = vec![("run", "Run")];
        f.extend(fields.iter().copied());
        let r = b.post(&format!("/tcp/diag/run/{kind}"), &f);
        assert_eq!(r.status, 200, "{kind} {fields:?}");
        let t = r.text();
        assert!(t.contains(id), "{kind} {fields:?}: {id}");
        // The form keeps what was typed.
        if let Some((_, v)) = fields.iter().find(|(n, _)| *n == "packets") {
            assert!(t.contains(&format!("value=\"{v}\"")));
        }
    }
    assert!(b.fx.diag.runs("QSECOFR").is_empty());
    // A GET of a tool's action only goes back to the page.
    assert_eq!(
        b.get("/tcp/diag/run/ping").header("Location"),
        Some("/qs400/navigator/tcp/diag")
    );
    // No CSRF token, no run.
    let r = b.post_raw("/tcp/diag/run/ping", &[("host", "router.example")]);
    assert_eq!(r.status, 403);
}

#[test]
fn starts_are_rate_limited_by_session() {
    let mut b = Browser::signed_on();
    let limit = netdiag::check::LIMITS.per_minute;
    for _ in 0..limit {
        start(
            &mut b,
            "connect",
            &[("host", "router.example"), ("port", "22")],
        );
    }
    let r = b.post(
        "/tcp/diag/run/connect",
        &[("run", "Run"), ("host", "router.example"), ("port", "22")],
    );
    assert_eq!(r.status, 200);
    assert!(r.text().contains("TCP1D20"));
}

#[test]
fn connections_and_neighbours_filter() {
    let mut b = Browser::signed_on();
    let all = ok(&mut b, "/tcp/diag");
    assert!(all.contains("/job/123381/QTCP/QTVTELNET/general"));
    let t = ok(&mut b, "/tcp/diag?port=23&remote=&state=All");
    assert!(t.contains("QTVTELNET") && !t.contains("QTSSHD"));
    let t = ok(&mut b, "/tcp/diag?state=Connected");
    assert!(!t.contains(">Listen<"), "{t}");
    let t = ok(&mut b, "/tcp/diag?remote=10.0'");
    assert!(t.contains("CPD0084"));
    let t = ok(&mut b, "/tcp/diag?line=ETHLIN02");
    assert!(t.contains("2001:db8:10::1") && !t.contains("10.0.10.77"));
    let t = ok(&mut b, "/tcp/diag?line=NOSUCH");
    assert!(t.contains("TCP9509"));
}

#[test]
fn the_trace_needs_service() {
    let mut b = Browser::as_user("QPGMR");
    let t = ok(&mut b, "/tcp/diag");
    assert!(t.contains("needs *SERVICE") && !t.contains("value=\"Start\""));
    let r = b.post(
        "/tcp/diag/trace",
        &[("start", "Start"), ("line", "ETHLIN01")],
    );
    assert_eq!(r.status, 403);
    assert!(r.text().contains("*SERVICE"));
    assert_eq!(b.get("/tcp/diag/trace/ETHLIN02/dump").status, 403);
    let audit = b.fx.system.audit.lock().unwrap().clone();
    assert!(audit.iter().any(
        |a| matches!(a, Audit::Refused { object, need, .. } if object == "STRCMNTRC" && need == "*SERVICE")
    ));
    assert_eq!(b.fx.diag.traces("QSECOFR").unwrap().len(), 1);

    let mut s = Browser::signed_on();
    let t = ok(&mut s, "/tcp/diag");
    assert!(t.contains("value=\"Start\"") && t.contains("ETHLIN02"));
    let r = s.post(
        "/tcp/diag/trace",
        &[
            ("start", "Start"),
            ("line", "ETHLIN01"),
            ("size", "4M"),
            ("full", "*STOPTRC"),
        ],
    );
    assert_eq!(r.header("Location"), Some("/qs400/navigator/tcp/diag"));
    assert!(ok(&mut s, "/tcp/diag").contains("CPF39A0"));
    let r = s.post(
        "/tcp/diag/trace",
        &[("start", "Start"), ("line", "ETHLIN01")],
    );
    assert_eq!(r.status, 303);
    assert!(ok(&mut s, "/tcp/diag").contains("CPF39AA"));
    s.post("/tcp/diag/trace", &[("end", "End"), ("line", "ETHLIN01")]);
    assert!(ok(&mut s, "/tcp/diag").contains("CPF39A1"));
    let d = s.get("/tcp/diag/trace/ETHLIN01/dump");
    assert_eq!(d.status, 200);
    assert_eq!(&d.bytes()[..4], &[0xd4, 0xc3, 0xb2, 0xa1]);
    assert!(
        d.header("Content-Disposition")
            .unwrap()
            .contains("ethlin01.pcap")
    );
    s.post(
        "/tcp/diag/trace",
        &[("delete", "Delete"), ("line", "ETHLIN01")],
    );
    assert!(ok(&mut s, "/tcp/diag").contains("CPF39A2"));
    let r = s.post("/tcp/diag/trace", &[("end", "End"), ("line", "ETHLIN01")]);
    assert_eq!(r.status, 303);
    assert!(ok(&mut s, "/tcp/diag").contains("CPF39B1"));
    let r = s.post("/tcp/diag/trace", &[("end", "End"), ("line", "bad name!")]);
    assert_eq!(r.status, 303);
    assert!(ok(&mut s, "/tcp/diag").contains("CPD0078"));
}
