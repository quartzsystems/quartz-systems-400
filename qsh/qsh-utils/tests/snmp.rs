// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The SNMP tools against the fixture agent on the loopback
//! (`snmp::agent::testing`): gets, get-nexts and walks in v1, v2c and v3
//! with Net-SNMP's output and `-O` letters, sets, traps and informs to a
//! receiving socket, and the refusals.

#![allow(clippy::too_many_lines, clippy::many_single_char_names)]

mod common;

use std::net::{SocketAddr, UdpSocket};
use std::time::Duration;

use common::{run_on, sys};
use snmp::agent::testing::{Running, config};
use snmp::msg::{CommunityMessage, Message};
use snmp::pdu::{AnyPdu, ErrorStatus, Pdu, PduType};
use snmp::usm::UsmParams;
use snmp::value::Value;

fn agent() -> (Running, String) {
    let r = Running::start(config(), None, 0);
    let a = r.addr.to_string();
    (r, a)
}

const CONTACT: &str = ".1.3.6.1.2.1.1.4.0";
const LOCATION: &str = ".1.3.6.1.2.1.1.6.0";

#[test]
fn snmpget_prints_bindings_as_net_snmp_does() {
    let (_agent, a) = agent();
    let s = sys();
    let o = run_on(
        &s,
        &format!("snmpget -v2c -c public {a} 1.3.6.1.2.1.1.4.0 {LOCATION}"),
        "",
    );
    assert_eq!(o.status, 0, "{}", o.err);
    assert_eq!(
        o.out,
        format!("{CONTACT} = STRING: \"Operations\"\n{LOCATION} = STRING: \"Machine room\"\n")
    );
    let o = run_on(
        &s,
        &format!("snmpget -v 2c -c public -Oqv {a} {CONTACT}"),
        "",
    );
    assert_eq!(o.out, "\"Operations\"\n");
    let o = run_on(&s, &format!("snmpget -v2c -c public -OQ {a} {CONTACT}"), "");
    assert_eq!(o.out, format!("{CONTACT} = \"Operations\"\n"));
    let o = run_on(
        &s,
        &format!("snmpget -v2c -c public {a} .1.3.6.1.2.1.1.3.0"),
        "",
    );
    assert!(
        o.out.starts_with(".1.3.6.1.2.1.1.3.0 = Timeticks: ("),
        "{}",
        o.out
    );
    // v2c: an exception in the binding; v1: an error status.
    let o = run_on(
        &s,
        &format!("snmpget -v2c -c public {a} 1.3.6.1.2.1.1.99.0"),
        "",
    );
    assert_eq!(
        o.out,
        ".1.3.6.1.2.1.1.99.0 = No Such Object available on this agent at this OID\n"
    );
    assert_eq!(o.status, 0);
    let o = run_on(
        &s,
        &format!("snmpget -v1 -c public {a} {CONTACT} 1.3.6.1.2.1.1.99.0"),
        "",
    );
    assert_eq!(o.status, 2);
    assert_eq!(o.out, "");
    assert_eq!(
        o.err,
        "Error in packet\nReason: (noSuchName) the agent has no such object\nFailed object: .1.3.6.1.2.1.1.99.0\n"
    );
    let o = run_on(&s, &format!("snmpgetnext -v1 -c public {a} {CONTACT}"), "");
    assert_eq!(o.status, 0, "{}", o.err);
    assert!(
        o.out.starts_with(".1.3.6.1.2.1.1.5.0 = STRING: \""),
        "{}",
        o.out
    );
}

#[test]
fn version_3_as_each_kind_of_user() {
    let (_agent, a) = agent();
    let s = sys();
    for opts in [
        "-u reader -l authPriv -a SHA -A readerauth -x AES -X readerpriv",
        "-u nopriv -l authNoPriv -a MD5 -A noprivauth",
        "-u noauth",
        "-u STSHA256AES256 -l ap -a SHA-256 -A auth-stsha256aes256 -x AES-256 -X priv-stsha256aes256",
    ] {
        let o = run_on(&s, &format!("snmpget -v3 {opts} -Oqv {a} {CONTACT}"), "");
        assert_eq!(o.status, 0, "{opts}: {}", o.err);
        assert_eq!(o.out, "\"Operations\"\n", "{opts}");
    }
    // The wrong pass phrase; a context the agent does not have.
    let o = run_on(
        &s,
        &format!("snmpget -u nopriv -l authNoPriv -A wrongwrong -t 0.3 -r 0 {a} {CONTACT}"),
        "",
    );
    assert_eq!(o.status, 1);
    assert!(!o.err.is_empty());
    let o = run_on(&s, &format!("snmpget -u noauth -n other {a} {CONTACT}"), "");
    assert_eq!(o.status, 1);
    assert!(o.err.contains("snmpget: the agent reported"), "{}", o.err);
    // A pass phrase the USM will not take; a level without its phrase.
    let o = run_on(
        &s,
        &format!("snmpget -u nopriv -l anp -A short {a} {CONTACT}"),
        "",
    );
    assert_eq!(o.status, 1);
    assert!(o.err.contains("8 characters"), "{}", o.err);
    let o = run_on(
        &s,
        &format!("snmpget -u reader -l authPriv -A readerauth {a} {CONTACT}"),
        "",
    );
    assert_eq!(o.status, 1);
    assert!(o.err.contains("-X"), "{}", o.err);
}

/// A walk's output without `sysUpTime`, which moves between walks.
fn steady(s: &str) -> String {
    s.lines()
        .filter(|l| !l.starts_with(".1.3.6.1.2.1.1.3.0 "))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn walks_by_getnext_and_getbulk() {
    let (_agent, a) = agent();
    let s = sys();
    let walk = run_on(
        &s,
        &format!("snmpwalk -v2c -c public -Cp {a} .1.3.6.1.2.1.1"),
        "",
    );
    assert_eq!(walk.status, 0, "{}", walk.err);
    let lines: Vec<&str> = walk.out.lines().collect();
    let (last, objects) = lines.split_last().unwrap();
    assert!(objects.len() >= 7, "{}", walk.out);
    assert!(objects.iter().all(|l| l.starts_with(".1.3.6.1.2.1.1.")));
    assert_eq!(*last, format!("Variables found: {}", objects.len()));
    assert!(
        walk.out
            .contains(&format!("{CONTACT} = STRING: \"Operations\"\n"))
    );
    let bulk = run_on(
        &s,
        &format!("snmpbulkwalk -v2c -c public -Cr3 -Cp {a} .1.3.6.1.2.1.1"),
        "",
    );
    assert_eq!(steady(&bulk.out), steady(&walk.out));
    let v3 = run_on(
        &s,
        &format!("snmpbulkwalk -v3 -u nopriv -l authNoPriv -A noprivauth -Cp {a} 1.3.6.1.2.1.1"),
        "",
    );
    assert_eq!(steady(&v3.out), steady(&walk.out));
    let v1 = run_on(
        &s,
        &format!("snmpwalk -v1 -c public -Cp {a} .1.3.6.1.2.1.1"),
        "",
    );
    assert_eq!(steady(&v1.out), steady(&walk.out));
    // A leaf: nothing below it, so it is asked itself; -CI does not.
    let o = run_on(&s, &format!("snmpwalk -v2c -c public {a} {CONTACT}"), "");
    assert_eq!(o.out, format!("{CONTACT} = STRING: \"Operations\"\n"));
    let o = run_on(
        &s,
        &format!("snmpwalk -v2c -c public -CI {a} {CONTACT}"),
        "",
    );
    assert_eq!((o.status, o.out.as_str()), (0, ""));
    let o = run_on(
        &s,
        &format!("snmpwalk -v2c -c public -Ci -Cp {a} .1.3.6.1.2.1.1.5"),
        "",
    );
    assert!(o.out.ends_with("Variables found: 1\n"), "{}", o.out);
    let o = run_on(&s, &format!("snmpbulkwalk -v1 -c public {a}"), "");
    assert_eq!(o.status, 1);
    assert!(o.err.contains("version 1"), "{}", o.err);
    let o = run_on(&s, &format!("snmpwalk -v2c -c public -Cx {a}"), "");
    assert_eq!(o.status, 1);
}

#[test]
fn snmpset_sets_and_prints_the_answer() {
    let (agent, a) = agent();
    let s = sys();
    let o = run_on(
        &s,
        &format!("snmpset -v2c -c private {a} {LOCATION} s 'Rack 7'"),
        "",
    );
    assert_eq!(o.status, 0, "{}", o.err);
    assert_eq!(o.out, format!("{LOCATION} = STRING: \"Rack 7\"\n"));
    assert_eq!(agent.kept.0.lock().unwrap()[0].1, "Rack 7");
    let o = run_on(
        &s,
        &format!("snmpset -u writer -l authNoPriv -a SHA -A writerauth {a} {CONTACT} s Nights"),
        "",
    );
    assert_eq!(o.status, 0, "{}", o.err);
    let o = run_on(
        &s,
        &format!("snmpget -v2c -c public -Oqv {a} {CONTACT}"),
        "",
    );
    assert_eq!(o.out, "\"Nights\"\n");
    // Read-only community; a wrong type for the object; a bad triple.
    let o = run_on(
        &s,
        &format!("snmpset -v2c -c public {a} {LOCATION} s x"),
        "",
    );
    assert_eq!(o.status, 2, "{}", o.err);
    assert!(o.err.starts_with("Error in packet\nReason: ("), "{}", o.err);
    assert!(
        o.err.ends_with(&format!("Failed object: {LOCATION}\n")),
        "{}",
        o.err
    );
    let o = run_on(
        &s,
        &format!("snmpset -v2c -c private {a} {LOCATION} i 4"),
        "",
    );
    assert_eq!(o.status, 2);
    assert!(o.err.contains("(wrongType)"), "{}", o.err);
    let o = run_on(
        &s,
        &format!("snmpset -v2c -c private {a} {LOCATION} q 4"),
        "",
    );
    assert_eq!(o.status, 1);
    let o = run_on(&s, &format!("snmpset -v2c -c private {a} {LOCATION} s"), "");
    assert_eq!(o.status, 1);
}

fn receiver() -> (UdpSocket, String) {
    let r = UdpSocket::bind("127.0.0.1:0").unwrap();
    r.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let a = r.local_addr().unwrap().to_string();
    (r, a)
}

fn received(r: &UdpSocket) -> (Vec<u8>, SocketAddr) {
    let mut b = vec![0; 65_536];
    let (n, from) = r.recv_from(&mut b).unwrap();
    b.truncate(n);
    (b, from)
}

#[test]
fn snmptrap_sends_each_kind_of_notification() {
    let s = sys();
    let (r, at) = receiver();
    let o = run_on(
        &s,
        &format!("snmptrap -v2c -c public {at} '' 1.3.6.1.4.1.9999.0.1 1.3.6.1.2.1.1.5.0 s hello"),
        "",
    );
    assert_eq!(o.status, 0, "{}", o.err);
    let Message::Community(m) = Message::decode(&received(&r).0).unwrap() else {
        panic!("not v2c");
    };
    assert_eq!(m.community, b"public");
    let AnyPdu::Pdu(p) = m.pdu else { panic!() };
    assert_eq!(p.kind, PduType::TrapV2);
    assert_eq!(p.varbinds[0].value, Value::TimeTicks(0));
    assert_eq!(
        p.varbinds[1].value,
        Value::ObjectId("1.3.6.1.4.1.9999.0.1".parse().unwrap())
    );
    assert_eq!(p.varbinds[2].value, Value::text("hello"));
    // v1, everything defaulted.
    let o = run_on(
        &s,
        &format!("snmptrap -v 1 -c public {at} '' '' 6 17 1234"),
        "",
    );
    assert_eq!(o.status, 0, "{}", o.err);
    let Message::Community(m) = Message::decode(&received(&r).0).unwrap() else {
        panic!("not v1");
    };
    let AnyPdu::TrapV1(t) = m.pdu else { panic!() };
    assert_eq!(t.enterprise.arcs(), snmp::mib::AGENT_OID);
    assert_eq!(t.agent_addr, [127, 0, 0, 1]);
    assert_eq!((t.generic, t.specific, t.time_stamp), (6, 17, 1234));
    // v3 from the engine -e names.
    let o = run_on(
        &s,
        &format!(
            "snmptrap -v3 -u reader -l authNoPriv -a SHA -A readerauth -e 0x8000000001020304 {at} '' 1.3.6.1.4.1.9999.0.2"
        ),
        "",
    );
    assert_eq!(o.status, 0, "{}", o.err);
    let Message::V3(m) = Message::decode(&received(&r).0).unwrap() else {
        panic!("not v3");
    };
    let (u, _) = UsmParams::decode(&m.security_parameters, 0).unwrap();
    assert_eq!(u.engine_id, [0x80, 0, 0, 0, 1, 2, 3, 4]);
    assert_eq!(u.user_name, b"reader");
    assert_eq!(u.boots, 1);
    let o = run_on(
        &s,
        &format!("snmptrap -v3 -u reader {at} '' 1.3.6.1.4.1.9999.0.2"),
        "",
    );
    assert_eq!(o.status, 1);
    assert!(o.err.contains("-e"), "{}", o.err);
    let o = run_on(
        &s,
        &format!("snmptrap -v1 -c public -Ci {at} '' '' 6 1 ''"),
        "",
    );
    assert_eq!(o.status, 1);
}

#[test]
fn snmptrap_informs_wait_for_the_answer() {
    let s = sys();
    let (r, at) = receiver();
    let answer = std::thread::spawn(move || {
        let (b, from) = received(&r);
        let Message::Community(m) = Message::decode(&b).unwrap() else {
            panic!("not v2c");
        };
        let AnyPdu::Pdu(p) = m.pdu else { panic!() };
        assert_eq!(p.kind, PduType::Inform);
        let resp = Pdu::response(p.request_id, ErrorStatus::NoError, 0, p.varbinds);
        let back = CommunityMessage {
            version: m.version,
            community: m.community,
            pdu: resp.into(),
        };
        r.send_to(&back.encode(), from).unwrap();
    });
    let o = run_on(
        &s,
        &format!("snmptrap -v2c -c public -Ci {at} 5 1.3.6.1.4.1.9999.0.3"),
        "",
    );
    assert_eq!(o.status, 0, "{}", o.err);
    answer.join().unwrap();
    // No one answers: Net-SNMP's time-out line.
    let (_quiet, at) = receiver();
    let o = run_on(
        &s,
        &format!("snmptrap -v2c -c public -Ci -t 0.2 -r 0 {at} 5 1.3.6.1.4.1.9999.0.3"),
        "",
    );
    assert_eq!(o.status, 1);
    assert_eq!(o.err, format!("Timeout: No Response from {at}.\n"));
}

#[test]
fn what_the_tools_refuse() {
    let (_agent, a) = agent();
    let s = sys();
    let o = run_on(
        &s,
        &format!("snmpget -v2c -c nobody -t 0.3 -r 0 {a} {CONTACT}"),
        "",
    );
    assert_eq!(o.status, 1);
    assert_eq!(o.err, format!("Timeout: No Response from {a}.\n"));
    for (cmd, says) in [
        ("snmpget -m ALL -v2c -c public {a} 1.3", "MIB modules"),
        (
            "snmpget -v2c -c public {a} sysDescr.0",
            "Unknown Object Identifier",
        ),
        ("snmpget -v2c -c public tcp:{a} 1.3", "UDP"),
        ("snmpget -v2c -c public -Of {a} 1.3", "-Of"),
        ("snmpget -Dall -v2c -c public {a} 1.3", "debug"),
        ("snmpget -Le -v2c -c public {a} 1.3", "logging"),
        ("snmpget -v2c -c public {a}", "No object identifiers"),
        ("snmpget -v2c -c public", "No agent"),
        ("snmpget -v 5 -c public {a} 1.3", "version 5"),
        ("snmpget -v2c -c public -Cf {a} 1.3", "-Cf"),
        (
            "snmpget -v2c -c public unknown-host.invalid 1.3",
            "Unknown host",
        ),
        ("snmpset -v2c -c private {a} 1.3 b 1", "MIB module"),
        ("snmpwalk -q", "-q"),
    ] {
        let o = run_on(&s, &cmd.replace("{a}", &a), "");
        assert_eq!(o.status, 1, "{cmd}: {}", o.err);
        assert!(o.err.contains(says), "{cmd}: {}", o.err);
    }
    let o = run_on(&s, "snmpget -h", "");
    assert_eq!(o.status, 0);
    assert!(o.out.starts_with("usage: snmpget"));
    let o = run_on(&s, "snmpwalk -V", "");
    assert_eq!(o.status, 0);
    assert!(
        o.out.starts_with("snmpwalk: QS/400 SNMP tools"),
        "{}",
        o.out
    );
}
