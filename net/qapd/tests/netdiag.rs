// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Version 15 (draft): the `NetDiag` service against the test system's
//! diagnostics in memory: each tool's run, polling and cancel, the
//! checks, the tables, the trace's authority, the exit point, and
//! version 14 without it.

mod common;

use qap_proto::ops::connection::HelloReply;
use qap_proto::ops::netdiag::{
    NetDiagConnFilter, NetDiagConnections, NetDiagDump, NetDiagField, NetDiagLineRef,
    NetDiagNeighbours, NetDiagRef, NetDiagRun, NetDiagRuns, NetDiagStart, NetDiagTraceStart,
    NetDiagTraces,
};
use qap_proto::{Envelope, Op, Service, Status};
use qapd::manage::ExitRequest;

use common::{Run, cfg, start};

fn signed_on(user: &str, password: &str) -> Run {
    let mut r = start(cfg());
    let h: HelloReply = r.client.hello_range(1, 15).body_as().unwrap();
    assert!(h.services.contains(&Service::NetDiag));
    r.client.sign_on(user, password);
    r
}

fn id(e: &Envelope) -> String {
    e.message.as_ref().map(|m| m.id.clone()).unwrap_or_default()
}

fn form(kind: &str, fields: &[(&str, &str)]) -> NetDiagStart {
    NetDiagStart {
        kind: kind.into(),
        fields: fields
            .iter()
            .map(|(n, v)| NetDiagField {
                name: (*n).into(),
                value: (*v).into(),
            })
            .collect(),
    }
}

#[test]
fn each_tool_runs_and_is_polled() {
    let mut r = signed_on("BOB", "SECRET1");
    let ping: NetDiagRun = r
        .client
        .call(
            Op::StartDiagnostic,
            &form("ping", &[("host", "router.example")]),
        )
        .body_as()
        .unwrap();
    assert_eq!(ping.kind, "ping");
    assert_eq!(ping.owner, "BOB");
    assert!(
        ping.command.starts_with("PING RMTSYS(ROUTER.EXAMPLE)"),
        "{}",
        ping.command
    );
    assert!(!ping.lines.is_empty());
    let route: NetDiagRun = r
        .client
        .call(
            Op::StartDiagnostic,
            &form("route", &[("host", "10.0.10.1")]),
        )
        .body_as()
        .unwrap();
    assert_eq!(route.hops.len(), 3);
    let dns: NetDiagRun = r
        .client
        .call(
            Op::StartDiagnostic,
            &form("lookup", &[("name", "router.example"), ("type", "A")]),
        )
        .body_as()
        .unwrap();
    assert!(!dns.text.is_empty());
    let tls: NetDiagRun = r
        .client
        .call(
            Op::StartDiagnostic,
            &form(
                "connect",
                &[("host", "router.example"), ("port", "443"), ("tls", "1")],
            ),
        )
        .body_as()
        .unwrap();
    assert!(tls.facts.iter().any(|f| f.label == "TLS protocol"));
    let again: NetDiagRun = r
        .client
        .call(Op::GetDiagnostic, &NetDiagRef { id: ping.id })
        .body_as()
        .unwrap();
    assert_eq!(again, ping);
    let all: NetDiagRuns = r.client.call(Op::ListDiagnostics, &()).body_as().unwrap();
    assert_eq!(all.runs.len(), 4);
    assert_eq!(all.runs[0].id, tls.id);
}

#[test]
fn a_slow_run_is_cancelled_and_others_are_bounded() {
    let mut r = signed_on("BOB", "SECRET1");
    let slow: NetDiagRun = r
        .client
        .call(
            Op::StartDiagnostic,
            &form("ping", &[("host", "slow.example")]),
        )
        .body_as()
        .unwrap();
    assert_eq!(slow.state, "running");
    let second = r.client.call(
        Op::StartDiagnostic,
        &form("route", &[("host", "slow.example")]),
    );
    assert_eq!(second.status, Status::Ok);
    let third = r.client.call(
        Op::StartDiagnostic,
        &form("ping", &[("host", "slow.example")]),
    );
    assert_eq!(
        (third.status, id(&third).as_str()),
        (Status::Busy, "TCP1D21")
    );
    let done: NetDiagRun = r
        .client
        .call(Op::CancelDiagnostic, &NetDiagRef { id: slow.id })
        .body_as()
        .unwrap();
    assert_eq!(done.state, "cancelled");
    assert_eq!(done.lines.last().unwrap().id, "TCP1D23");
    // Another profile does not see it.
    let mut q = signed_on("SECOFR", "SECPW01");
    let no = q
        .client
        .call(Op::GetDiagnostic, &NetDiagRef { id: slow.id });
    assert_eq!((no.status, id(&no).as_str()), (Status::NotFound, "TCP1D22"));
}

#[test]
fn the_form_is_checked() {
    let mut r = signed_on("BOB", "SECRET1");
    let no = r.client.call(Op::StartDiagnostic, &form("ping", &[]));
    assert_eq!(
        (no.status, id(&no).as_str()),
        (Status::InvalidRequest, "CPD0015")
    );
    let no = r.client.call(
        Op::StartDiagnostic,
        &form("ping", &[("host", "a.example"), ("packets", "5000")]),
    );
    assert_eq!(
        (no.status, id(&no).as_str()),
        (Status::InvalidRequest, "CPD0093")
    );
    let no = r.client.call(
        Op::StartDiagnostic,
        &form("ping", &[("host", "a.example; rm -rf /")]),
    );
    assert_eq!(no.status, Status::InvalidRequest);
    let no = r.client.call(Op::StartDiagnostic, &form("shell", &[]));
    assert_eq!(no.status, Status::InvalidRequest);
    let no = r.client.call(
        Op::StartDiagnostic,
        &form("ping", &[("host", "nowhere.example")]),
    );
    let run: NetDiagRun = no.body_as().unwrap();
    assert_eq!(run.state, "failed");
    assert_eq!(run.lines.last().unwrap().id, "TCP3202");
}

#[test]
fn connections_and_neighbours() {
    let mut r = signed_on("BOB", "SECRET1");
    let all: NetDiagConnections = r
        .client
        .call(Op::ListConnections, &NetDiagConnFilter::default())
        .body_as()
        .unwrap();
    assert!(all.connections.len() > 2);
    let listen: NetDiagConnections = r
        .client
        .call(
            Op::ListConnections,
            &NetDiagConnFilter {
                state: "listen".into(),
                ..NetDiagConnFilter::default()
            },
        )
        .body_as()
        .unwrap();
    assert!(
        listen
            .connections
            .iter()
            .all(|c| c.state == "Listen" || c.state == "*UDP")
    );
    assert!(listen.connections.len() < all.connections.len());
    let bad = NetDiagConnFilter {
        remote: "10.0.0.1'".into(),
        ..NetDiagConnFilter::default()
    };
    assert_eq!(
        r.client.call(Op::ListConnections, &bad).status,
        Status::InvalidRequest
    );
    let n: NetDiagNeighbours = r
        .client
        .call(
            Op::ListNeighbours,
            &NetDiagLineRef {
                line: "*ALL".into(),
            },
        )
        .body_as()
        .unwrap();
    assert_eq!(n.lines, ["ETHLIN01", "ETHLIN02"]);
    assert!(!n.neighbours.is_empty());
    let no = r.client.call(
        Op::ListNeighbours,
        &NetDiagLineRef {
            line: "NOSUCH".into(),
        },
    );
    assert_eq!((no.status, id(&no).as_str()), (Status::NotFound, "TCP9509"));
}

#[test]
fn the_trace_needs_service() {
    let mut r = signed_on("BOB", "SECRET1");
    let no = r.client.call(Op::ListTraces, &());
    assert_eq!(
        (no.status, id(&no).as_str()),
        (Status::NotAuthorized, "CPF39A8")
    );
    let start = NetDiagTraceStart {
        line: "ETHLIN01".into(),
        size: "1M".into(),
        wrap: true,
    };
    assert_eq!(
        r.client.call(Op::StartTrace, &start).status,
        Status::NotAuthorized
    );

    let mut r = signed_on("SECOFR", "SECPW01");
    let ok = r.client.call(Op::StartTrace, &start);
    assert_eq!((ok.status, id(&ok).as_str()), (Status::Ok, "CPF39A0"));
    let again = r.client.call(Op::StartTrace, &start);
    assert_eq!(id(&again), "CPF39AA");
    let t: NetDiagTraces = r.client.call(Op::ListTraces, &()).body_as().unwrap();
    assert_eq!(t.traces.len(), 2);
    let line = NetDiagLineRef {
        line: "ETHLIN01".into(),
    };
    let ok = r.client.call(Op::EndTrace, &line);
    assert_eq!((ok.status, id(&ok).as_str()), (Status::Ok, "CPF39A1"));
    let dump = r.client.call(Op::DumpTrace, &line);
    assert_eq!((dump.status, id(&dump).as_str()), (Status::Ok, "CPC3929"));
    let d: NetDiagDump = dump.body_as().unwrap();
    assert_eq!(d.path, "/tmp/qsdiag-secofr-ethlin01.pcap");
    let ok = r.client.call(Op::DeleteTrace, &line);
    assert_eq!((ok.status, id(&ok).as_str()), (Status::Ok, "CPF39A2"));
    let no = r.client.call(Op::EndTrace, &line);
    assert_eq!((no.status, id(&no).as_str()), (Status::NotFound, "CPF39B1"));
}

#[test]
fn the_exit_point_sees_each_request() {
    let mut r = signed_on("BOB", "SECRET1");
    r.c.manage.lock().unwrap().exit_refuses = Some(Box::new(|x: &ExitRequest| {
        x.server == qapd::netdiag::SERVER && x.op == 1 && x.target == "blocked.example"
    }));
    let no = r.client.call(
        Op::StartDiagnostic,
        &form("connect", &[("host", "blocked.example"), ("port", "22")]),
    );
    assert_eq!(
        (no.status, id(&no).as_str()),
        (Status::NotAuthorized, "TCP1A5E")
    );
    let ok = r.client.call(
        Op::StartDiagnostic,
        &form("connect", &[("host", "router.example"), ("port", "22")]),
    );
    assert_eq!(ok.status, Status::Ok);
}

#[test]
fn version_14_has_no_netdiag() {
    let mut r = start(cfg());
    let h: HelloReply = r.client.hello_range(1, 14).body_as().unwrap();
    assert!(!h.services.contains(&Service::NetDiag));
}
