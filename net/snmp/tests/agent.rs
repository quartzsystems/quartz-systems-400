// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The agent end to end over loopback UDP: the crate's client against
//! the agent over `MemHost::sample()`, every version.

#![allow(clippy::many_single_char_names)]

use std::net::SocketAddr;
use std::time::Duration;

use snmp::agent::state::Count;
use snmp::agent::testing::{Running, config};
use snmp::agent::trap::Notification;
use snmp::client::{Client, ClientError, KeySource, Options, Security, UsmCredentials};
use snmp::mib::modules::snmp::Counter;
use snmp::msg::Version;
use snmp::pdu::ErrorStatus;
use snmp::usm::{AuthProtocol, PrivProtocol, SecurityLevel, UsmError};
use snmp::value::VarBind;
use snmp::{Oid, Value};

fn o(s: &str) -> Oid {
    s.parse().unwrap()
}

fn opts() -> Options {
    Options {
        timeout: Duration::from_millis(1500),
        retries: 1,
        ..Options::default()
    }
}

fn community(addr: SocketAddr, v: Version, c: &str) -> Client {
    Client::new(
        addr,
        Security::Community {
            version: v,
            community: c.as_bytes().to_vec(),
        },
        opts(),
    )
    .unwrap()
}

fn v3(
    addr: SocketAddr,
    name: &str,
    auth: Option<(AuthProtocol, &str)>,
    privacy: Option<(PrivProtocol, &str)>,
    level: SecurityLevel,
) -> Client {
    Client::new(
        addr,
        Security::Usm {
            user: UsmCredentials {
                name: name.as_bytes().to_vec(),
                auth: auth.map(|(p, s)| (p, KeySource::Password(s.as_bytes().to_vec()))),
                privacy: privacy.map(|(p, s)| (p, KeySource::Password(s.as_bytes().to_vec()))),
            },
            level,
            context_name: Vec::new(),
            context_engine_id: None,
        },
        opts(),
    )
    .unwrap()
}

fn reader(addr: SocketAddr) -> Client {
    v3(
        addr,
        "reader",
        Some((AuthProtocol::Sha1, "readerauth")),
        Some((PrivProtocol::Aes128, "readerpriv")),
        SecurityLevel::AuthPriv,
    )
}

const SYS_DESCR: &str = "1.3.6.1.2.1.1.1.0";
const SYS_CONTACT: &str = "1.3.6.1.2.1.1.4.0";
const SYS_LOCATION: &str = "1.3.6.1.2.1.1.6.0";
const IF_NUMBER: &str = "1.3.6.1.2.1.2.1.0";
const IF_HC_IN: &str = "1.3.6.1.2.1.31.1.1.1.6";
const SERIAL: &str = "1.3.6.1.6.3.1.1.6.1.0";

#[test]
fn v2c_get_next_and_exceptions() {
    let a = Running::start(config(), None, 0);
    let mut c = community(a.addr, Version::V2c, "public");
    let p = c
        .get(&[
            o(SYS_DESCR),
            o(SYS_CONTACT),
            o("1.3.6.1.2.1.1.1.1"),
            o("1.3.6.1.2.1.99.1.0"),
        ])
        .unwrap();
    assert_eq!(p.error_status, 0);
    assert!(matches!(&p.varbinds[0].value, Value::OctetString(b) if !b.is_empty()));
    assert_eq!(p.varbinds[1].value, Value::text("Operations"));
    assert_eq!(p.varbinds[2].value, Value::NoSuchInstance);
    assert_eq!(p.varbinds[3].value, Value::NoSuchObject);
    let n = c.get_next(&[o("1.3.6.1.2.1.1")]).unwrap();
    assert_eq!(n.varbinds[0].oid, o(SYS_DESCR));
    // The whole system group by GetNext and by GetBulk agree.
    let (mut a1, mut a2) = (Vec::new(), Vec::new());
    c.walk(&o("1.3.6.1.2.1.1"), None, |vb| {
        a1.push(vb.oid.clone());
        true
    })
    .unwrap();
    c.walk(&o("1.3.6.1.2.1.1"), Some(7), |vb| {
        a2.push(vb.oid.clone());
        true
    })
    .unwrap();
    assert!(a1.len() > 8);
    assert_eq!(a1, a2);
    // Past the end.
    let e = c.get_next(&[o("2.9")]).unwrap();
    assert_eq!(e.varbinds[0].value, Value::EndOfMibView);
    assert!(a.state.stats.get(Counter::InGetRequests) >= 1);
    assert!(a.state.stats.get(Counter::InGetNexts) >= 2);
}

#[test]
fn getbulk_repeats_and_counts() {
    let a = Running::start(config(), None, 0);
    let mut c = community(a.addr, Version::V2c, "public");
    let p = c
        .get_bulk(1, 3, &[o("1.3.6.1.2.1.1.1"), o("1.3.6.1.2.1.1.2")])
        .unwrap();
    assert_eq!(p.varbinds.len(), 4);
    assert_eq!(p.varbinds[0].oid, o(SYS_DESCR));
    assert_eq!(p.varbinds[1].oid, o("1.3.6.1.2.1.1.2.0"));
    assert_eq!(p.varbinds[2].oid, o("1.3.6.1.2.1.1.3.0"));
    let zero = c.get_bulk(0, 0, &[o("1.3.6.1.2.1.1")]).unwrap();
    assert!(zero.varbinds.is_empty());
    let more = c.get_bulk(5, 10, &[o("1.3.6.1.2.1.1")]).unwrap();
    assert_eq!(more.varbinds.len(), 1);
}

#[test]
fn v1_hides_counter64_and_maps_errors() {
    let a = Running::start(config(), None, 0);
    let mut c1 = community(a.addr, Version::V1, "public");
    let p = c1
        .get(&[o(SYS_DESCR), o(&format!("{IF_HC_IN}.1"))])
        .unwrap();
    assert_eq!(p.status(), Some(ErrorStatus::NoSuchName));
    assert_eq!(p.error_index, 2);
    let p = c1.get(&[o("1.3.6.1.2.1.1.1.5")]).unwrap();
    assert_eq!(p.status(), Some(ErrorStatus::NoSuchName));
    // A walk of ifXEntry passes over the Counter64 columns.
    let mut v1 = Vec::new();
    c1.walk(&o("1.3.6.1.2.1.31.1.1.1"), None, |vb| {
        v1.push(vb.clone());
        true
    })
    .unwrap();
    assert!(!v1.is_empty());
    assert!(v1.iter().all(|vb| !matches!(vb.value, Value::Counter64(_))));
    let mut c2 = community(a.addr, Version::V2c, "public");
    let mut v2 = 0;
    let mut c64 = 0;
    c2.walk(&o("1.3.6.1.2.1.31.1.1.1"), Some(20), |vb| {
        v2 += 1;
        if matches!(vb.value, Value::Counter64(_)) {
            c64 += 1;
        }
        true
    })
    .unwrap();
    assert!(c64 > 0);
    assert_eq!(v1.len() + c64, v2);
    // A v1 set of a read-only object is noSuchName.
    let mut w1 = community(a.addr, Version::V1, "private");
    let s = w1
        .set(vec![VarBind::new(o(SYS_DESCR), Value::text("x"))])
        .unwrap();
    assert_eq!(s.status(), Some(ErrorStatus::NoSuchName));
    assert_eq!(s.error_index, 1);
}

#[test]
fn sets_by_community() {
    let a = Running::start(config(), None, 0);
    let mut w = community(a.addr, Version::V2c, "private");
    let p = w
        .set(vec![
            VarBind::new(o(SYS_CONTACT), Value::text("Night desk")),
            VarBind::new(o(SYS_LOCATION), Value::text("Rack 4")),
        ])
        .unwrap();
    assert_eq!(p.error_status, 0, "{p:?}");
    let mut r = community(a.addr, Version::V2c, "public");
    let g = r.get(&[o(SYS_CONTACT), o(SYS_LOCATION)]).unwrap();
    assert_eq!(g.varbinds[0].value, Value::text("Night desk"));
    assert_eq!(g.varbinds[1].value, Value::text("Rack 4"));
    assert_eq!(a.kept.0.lock().unwrap().len(), 2);
    // The read community may not write.
    let p = r
        .set(vec![VarBind::new(o(SYS_CONTACT), Value::text("no"))])
        .unwrap();
    assert_eq!(p.status(), Some(ErrorStatus::AuthorizationError));
    assert!(a.state.stats.get(Counter::InBadCommunityUses) >= 1);
    // Read-only, wrong type, too long, one bad binding refuses all.
    let p = w
        .set(vec![VarBind::new(o(SYS_DESCR), Value::text("x"))])
        .unwrap();
    assert_eq!(p.status(), Some(ErrorStatus::NotWritable));
    let p = w
        .set(vec![
            VarBind::new(o(SYS_CONTACT), Value::text("changed")),
            VarBind::new(o(SYS_LOCATION), Value::Integer(4)),
        ])
        .unwrap();
    assert_eq!(p.status(), Some(ErrorStatus::WrongType));
    assert_eq!(p.error_index, 2);
    let p = w
        .set(vec![VarBind::new(
            o(SYS_LOCATION),
            Value::OctetString(vec![b'x'; 256]),
        )])
        .unwrap();
    assert_eq!(p.status(), Some(ErrorStatus::WrongLength));
    let g = r.get(&[o(SYS_CONTACT)]).unwrap();
    assert_eq!(g.varbinds[0].value, Value::text("Night desk"));
    // snmpSetSerialNo: TestAndIncr.
    let s0 = r.get(&[o(SERIAL)]).unwrap().varbinds[0].value.clone();
    let p = w.set(vec![VarBind::new(o(SERIAL), s0.clone())]).unwrap();
    assert_eq!(p.error_status, 0);
    let p = w.set(vec![VarBind::new(o(SERIAL), s0)]).unwrap();
    assert_eq!(p.status(), Some(ErrorStatus::InconsistentValue));
}

#[test]
fn bad_community_is_dropped_counted_and_trapped() {
    let a = Running::start(config(), None, 0);
    let mut c = Client::new(
        a.addr,
        Security::Community {
            version: Version::V2c,
            community: b"nobody".to_vec(),
        },
        Options {
            timeout: Duration::from_millis(300),
            retries: 0,
            ..Options::default()
        },
    )
    .unwrap();
    assert!(matches!(c.get(&[o(SYS_DESCR)]), Err(ClientError::Timeout)));
    assert_eq!(a.state.stats.get(Counter::InBadCommunityNames), 1);
    let notes = a.notes.0.lock().unwrap().clone();
    assert_eq!(notes.first(), Some(&Notification::ColdStart));
    assert!(notes.contains(&Notification::AuthenticationFailure));
    // A community limited to another manager is a bad name from here.
    let mut cfg = config();
    cfg.communities[1].managers = Some(vec![snmp::agent::config::AddressRule {
        addr: "192.0.2.1".parse().unwrap(),
        mask: None,
    }]);
    let b = Running::start(cfg, None, 0);
    let mut w = Client::new(
        b.addr,
        Security::Community {
            version: Version::V2c,
            community: b"private".to_vec(),
        },
        Options {
            timeout: Duration::from_millis(300),
            retries: 0,
            ..Options::default()
        },
    )
    .unwrap();
    assert!(matches!(w.get(&[o(SYS_DESCR)]), Err(ClientError::Timeout)));
    assert_eq!(b.state.stats.get(Counter::InBadCommunityNames), 1);
}

#[test]
fn v3_levels_reports_and_engine() {
    let a = Running::start(config(), None, 0);
    let mut c = reader(a.addr);
    let p = c.get(&[o(SYS_DESCR), o("1.3.6.1.6.3.10.2.1.1.0")]).unwrap();
    assert_eq!(p.error_status, 0);
    assert_eq!(
        p.varbinds[1].value,
        Value::OctetString(c.engine_id().unwrap().to_vec())
    );
    let mut n = v3(
        a.addr,
        "nopriv",
        Some((AuthProtocol::Md5, "noprivauth")),
        None,
        SecurityLevel::AuthNoPriv,
    );
    assert_eq!(n.get(&[o(SYS_DESCR)]).unwrap().error_status, 0);
    let mut z = v3(a.addr, "noauth", None, None, SecurityLevel::NoAuthNoPriv);
    assert_eq!(z.get(&[o(SYS_DESCR)]).unwrap().error_status, 0);
    // Unknown user, wrong password, a level above the user's.
    let mut u = v3(a.addr, "stranger", None, None, SecurityLevel::NoAuthNoPriv);
    assert!(matches!(
        u.get(&[o(SYS_DESCR)]),
        Err(ClientError::Usm(UsmError::UnknownUserName))
    ));
    let mut d = v3(
        a.addr,
        "nopriv",
        Some((AuthProtocol::Md5, "wrongpassword")),
        None,
        SecurityLevel::AuthNoPriv,
    );
    assert!(matches!(
        d.get(&[o(SYS_DESCR)]),
        Err(ClientError::Usm(UsmError::WrongDigest))
    ));
    let mut l = v3(
        a.addr,
        "nopriv",
        Some((AuthProtocol::Md5, "noprivauth")),
        Some((PrivProtocol::Des, "noprivpriv")),
        SecurityLevel::AuthPriv,
    );
    assert!(matches!(
        l.get(&[o(SYS_DESCR)]),
        Err(ClientError::Usm(UsmError::UnsupportedSecLevel))
    ));
    assert_eq!(
        a.state.get(Count::Usm(UsmError::UnknownUserName)),
        1,
        "unknown user"
    );
    assert!(a.state.get(Count::Usm(UsmError::UnknownEngineId)) >= 1);
    // usmStats are served.
    let p = c.get(&[o("1.3.6.1.6.3.15.1.1.3.0")]).unwrap();
    assert_eq!(p.varbinds[0].value, Value::Counter32(1));
}

#[test]
fn v3_disallowed_is_a_bad_version() {
    let mut cfg = config();
    cfg.attrs.allow_v3 = false;
    let a = Running::start(cfg, None, 0);
    let mut c = Client::new(
        a.addr,
        Security::Usm {
            user: UsmCredentials {
                name: b"noauth".to_vec(),
                auth: None,
                privacy: None,
            },
            level: SecurityLevel::NoAuthNoPriv,
            context_name: Vec::new(),
            context_engine_id: None,
        },
        Options {
            timeout: Duration::from_millis(300),
            retries: 0,
            ..Options::default()
        },
    )
    .unwrap();
    assert!(c.get(&[o(SYS_DESCR)]).is_err());
    assert_eq!(a.state.stats.get(Counter::InBadVersions), 1);
}

#[test]
fn vacm_rules() {
    let a = Running::start(config(), None, 0);
    let mut l = v3(
        a.addr,
        "limited",
        Some((AuthProtocol::Sha256, "limitedauth")),
        Some((PrivProtocol::Aes128, "limitedpriv")),
        SecurityLevel::AuthPriv,
    );
    let p = l.get(&[o(IF_NUMBER), o(SYS_DESCR)]).unwrap();
    assert_eq!(p.varbinds[0].value, Value::NoSuchObject);
    assert!(matches!(p.varbinds[1].value, Value::OctetString(_)));
    // GetNext passes over the interfaces group.
    let n = l.get_next(&[o("1.3.6.1.2.1.2")]).unwrap();
    assert!(!n.varbinds[0].oid.starts_with(&o("1.3.6.1.2.1.2")));
    assert!(n.varbinds[0].oid > o("1.3.6.1.2.1.2"));
    // A user writes only what its include rules give it.
    let mut r = reader(a.addr);
    let p = r
        .set(vec![VarBind::new(o(SYS_CONTACT), Value::text("x"))])
        .unwrap();
    assert_eq!(p.status(), Some(ErrorStatus::AuthorizationError));
    let mut w = v3(
        a.addr,
        "writer",
        Some((AuthProtocol::Sha1, "writerauth")),
        None,
        SecurityLevel::AuthNoPriv,
    );
    let p = w
        .set(vec![VarBind::new(o(SYS_CONTACT), Value::text("v3 desk"))])
        .unwrap();
    assert_eq!(p.error_status, 0);
    let p = w
        .set(vec![VarBind::new(o(SERIAL), Value::Integer(0))])
        .unwrap();
    assert_eq!(p.status(), Some(ErrorStatus::NoAccess));
    // The VACM tables show the rules.
    let mut seen = 0;
    r.walk(&o("1.3.6.1.6.3.16.1.5.2.1.4"), Some(20), |_| {
        seen += 1;
        true
    })
    .unwrap();
    assert!(seen >= 4, "{seen}");
}

#[test]
fn too_big() {
    let mut cfg = config();
    cfg.attrs.max_message = 484;
    let a = Running::start(cfg, None, 0);
    let mut c = community(a.addr, Version::V2c, "public");
    let many: Vec<Oid> = (0..40).map(|_| o(SYS_DESCR)).collect();
    let p = c.get(&many).unwrap();
    assert_eq!(p.status(), Some(ErrorStatus::TooBig));
    assert_eq!(p.error_index, 0);
    assert!(p.varbinds.is_empty());
    let b = c.get_bulk(0, 100, &[o("1.3.6.1.2.1.2")]).unwrap();
    assert_eq!(b.error_status, 0);
    assert!(!b.varbinds.is_empty() && b.varbinds.len() < 100);
    // v1 echoes the request's bindings (RFC 1157 §4.1.2).
    let mut c1 = community(a.addr, Version::V1, "public");
    let p = c1.get(&many[..20]).unwrap();
    assert_eq!(p.status(), Some(ErrorStatus::TooBig));
    assert_eq!(p.varbinds.len(), 20);
    // A request whose echo would not fit either is dropped.
    assert!(c1.get(&many).is_err());
    assert!(a.state.stats.get(Counter::SilentDrops) >= 1);
    assert!(a.state.stats.get(Counter::OutTooBigs) >= 1);
}

#[test]
fn malformed_is_counted() {
    let a = Running::start(config(), None, 0);
    let s = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    s.send_to(&[0x30, 0x03, 0x02, 0x01], a.addr).unwrap();
    s.send_to(&[0x30, 0x03, 0x02, 0x01, 0x02], a.addr).unwrap();
    let mut c = community(a.addr, Version::V2c, "public");
    assert_eq!(c.get(&[o(SYS_DESCR)]).unwrap().error_status, 0);
    assert_eq!(a.state.stats.get(Counter::InAsnParseErrs), 1);
    assert_eq!(a.state.stats.get(Counter::InBadVersions), 1);
}
