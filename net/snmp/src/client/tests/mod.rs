// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The client end to end over UDP on loopback, against [`responder`].

mod responder;

use std::net::UdpSocket;
use std::time::{Duration, Instant};

use responder::{MD5_DES, PLAIN, Responder, SHA_AES};

use super::*;
use crate::engine::EngineId;
use crate::pdu::{ErrorStatus, PduType};
use crate::usm::{AuthProtocol, PrivProtocol};
use crate::value::Value;

fn oid(s: &str) -> Oid {
    s.parse().unwrap()
}

fn fast() -> Options {
    Options {
        timeout: Duration::from_millis(300),
        retries: 2,
        ..Options::default()
    }
}

fn community(r: &Responder, version: Version, c: &str) -> Client {
    Client::new(
        r.addr,
        Security::Community {
            version,
            community: c.as_bytes().to_vec(),
        },
        fast(),
    )
    .unwrap()
}

fn creds(name: &[u8], wrong: bool) -> UsmCredentials {
    let pw = |s: &str| {
        KeySource::Password(if wrong {
            b"nottheone".to_vec()
        } else {
            s.into()
        })
    };
    match name {
        MD5_DES => UsmCredentials {
            name: name.to_vec(),
            auth: Some((AuthProtocol::Md5, pw("md5password"))),
            privacy: Some((PrivProtocol::Des, pw("despassword"))),
        },
        SHA_AES => UsmCredentials {
            name: name.to_vec(),
            auth: Some((AuthProtocol::Sha256, pw("shapassword"))),
            privacy: Some((PrivProtocol::Aes256, pw("aespassword"))),
        },
        _ => UsmCredentials {
            name: name.to_vec(),
            auth: None,
            privacy: None,
        },
    }
}

fn usm(r: &Responder, name: &[u8], level: SecurityLevel, wrong: bool) -> Client {
    Client::new(
        r.addr,
        Security::Usm {
            user: creds(name, wrong),
            level,
            context_name: Vec::new(),
            context_engine_id: None,
        },
        fast(),
    )
    .unwrap()
}

#[test]
fn v2c_requests_and_walks() {
    let r = Responder::start("127.0.0.1:0").unwrap();
    let mut c = community(&r, Version::V2c, "public");
    let p = c
        .get(&[oid("1.3.6.1.2.1.1.5.0"), oid("1.3.6.1.2.1.1.9.0")])
        .unwrap();
    assert_eq!(p.varbinds[0].value, Value::text("qs400"));
    assert_eq!(p.varbinds[1].value, Value::NoSuchObject);
    let p = c.get_next(&[oid("1.3.6.1.2.1.1")]).unwrap();
    assert_eq!(p.varbinds[0].oid, oid("1.3.6.1.2.1.1.1.0"));
    let p = c
        .get_bulk(
            1,
            3,
            &[oid("1.3.6.1.2.1.1.1.0"), oid("1.3.6.1.2.1.2.2.1.1")],
        )
        .unwrap();
    assert_eq!(p.varbinds.len(), 4);
    let mut seen = Vec::new();
    let n = c
        .walk(&oid("1.3.6.1.2.1.2.2.1.10"), None, |vb| {
            seen.push(vb.clone());
            true
        })
        .unwrap();
    assert_eq!(n, 20);
    assert_eq!(seen[19].value, Value::Counter32(20_000));
    assert_eq!(
        c.walk(&oid("1.3.6.1.2.1.2"), Some(7), |_| true).unwrap(),
        40
    );
    // To the end of the table: endOfMibView stops the walk.
    assert_eq!(c.walk(&oid("1.3.6.1.2.1"), Some(10), |_| true).unwrap(), 47);
    // The callback stops it early.
    assert_eq!(c.walk(&oid("1.3.6.1.2.1"), Some(10), |_| false).unwrap(), 1);
    // Set through the write community; refused through the read one.
    let contact = VarBind::new(oid("1.3.6.1.2.1.1.4.0"), Value::text("noc"));
    let p = c.set(vec![contact.clone()]).unwrap();
    assert_eq!(p.status(), Some(ErrorStatus::NoAccess));
    let mut w = community(&r, Version::V2c, "private");
    assert_eq!(
        w.set(vec![contact]).unwrap().status(),
        Some(ErrorStatus::NoError)
    );
    assert_eq!(
        c.get(&[oid("1.3.6.1.2.1.1.4.0")]).unwrap().varbinds[0].value,
        Value::text("noc")
    );
}

#[test]
fn v1_walk_ends_at_no_such_name() {
    let r = Responder::start("127.0.0.1:0").unwrap();
    let mut c = community(&r, Version::V1, "public");
    assert_eq!(
        c.walk(&oid("1.3.6.1.2.1.2.2.1.10"), Some(5), |_| true)
            .unwrap(),
        20
    );
    assert!(matches!(
        c.get_bulk(0, 5, &[oid("1.3.6")]),
        Err(ClientError::Request(_))
    ));
    let p = c.get(&[oid("1.3.6.1.2.1.1.9.0")]).unwrap();
    assert_eq!(p.status(), Some(ErrorStatus::NoSuchName));
}

#[test]
fn v3_every_user_and_level() {
    let r = Responder::start("127.0.0.1:0").unwrap();
    for (name, levels) in [
        (PLAIN, &[SecurityLevel::NoAuthNoPriv][..]),
        (
            MD5_DES,
            &[
                SecurityLevel::NoAuthNoPriv,
                SecurityLevel::AuthNoPriv,
                SecurityLevel::AuthPriv,
            ][..],
        ),
        (
            SHA_AES,
            &[SecurityLevel::AuthNoPriv, SecurityLevel::AuthPriv][..],
        ),
    ] {
        for &level in levels {
            let mut c = usm(&r, name, level, false);
            let p = c.get(&[oid("1.3.6.1.2.1.1.1.0")]).unwrap();
            assert_eq!(p.varbinds[0].value, Value::text("QS/400 test responder"));
            assert_eq!(c.engine_id(), Some(EngineId::qs400("TEST01").as_bytes()));
            assert_eq!(c.walk(&oid("1.3.6.1.2.1.1"), Some(4), |_| true).unwrap(), 7);
        }
    }
}

#[test]
fn v3_refusals_come_back_as_errors() {
    let r = Responder::start("127.0.0.1:0").unwrap();
    let mut c = usm(&r, SHA_AES, SecurityLevel::AuthPriv, true);
    assert!(matches!(
        c.get(&[oid("1.3.6.1.2.1.1.1.0")]),
        Err(ClientError::Usm(UsmError::WrongDigest))
    ));
    let mut c = usm(&r, b"nobody", SecurityLevel::NoAuthNoPriv, false);
    assert!(matches!(
        c.get(&[oid("1.3.6.1.2.1.1.1.0")]),
        Err(ClientError::Usm(UsmError::UnknownUserName))
    ));
    let mut c = usm(&r, PLAIN, SecurityLevel::AuthNoPriv, false);
    assert!(matches!(
        c.get(&[oid("1.3.6.1.2.1.1.1.0")]),
        Err(ClientError::Request(_))
    ));
    let s = r.state.lock().unwrap().stats;
    // unknownEngineIDs from discoveries; one wrong digest, one unknown user.
    assert_eq!((s[2], s[4]), (1, 1));
    assert!(s[3] >= 2);
}

#[test]
fn v3_time_resync_after_a_reboot() {
    let r = Responder::start("127.0.0.1:0").unwrap();
    let mut c = usm(&r, MD5_DES, SecurityLevel::AuthPriv, false);
    c.get(&[oid("1.3.6.1.2.1.1.3.0")]).unwrap();
    r.reboot();
    let p = c.get(&[oid("1.3.6.1.2.1.1.3.0")]).unwrap();
    assert_eq!(p.varbinds[0].value, Value::TimeTicks(4200));
    assert_eq!(r.state.lock().unwrap().stats[1], 1);
}

#[test]
fn retries_and_timeouts() {
    let r = Responder::start("127.0.0.1:0").unwrap();
    r.state.lock().unwrap().drop = 2;
    let mut c = community(&r, Version::V2c, "public");
    assert!(c.get(&[oid("1.3.6.1.2.1.1.1.0")]).is_ok());
    // A peer that never answers.
    let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
    let mut c = Client::new(
        silent.local_addr().unwrap(),
        Security::Community {
            version: Version::V2c,
            community: b"public".to_vec(),
        },
        Options {
            timeout: Duration::from_millis(100),
            retries: 1,
            ..Options::default()
        },
    )
    .unwrap();
    let t = Instant::now();
    assert!(matches!(c.get(&[oid("1.3.6")]), Err(ClientError::Timeout)));
    assert!(t.elapsed() >= Duration::from_millis(200));
    // The same request was sent twice.
    silent
        .set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    let mut buf = [0u8; 1500];
    assert!(silent.recv(&mut buf).is_ok());
    assert!(silent.recv(&mut buf).is_ok());
}

#[test]
fn traps_and_informs() {
    let r = Responder::start("127.0.0.1:0").unwrap();
    let up = VarBind::new(oid("1.3.6.1.2.1.1.3.0"), Value::TimeTicks(1));
    let what = VarBind::new(
        oid("1.3.6.1.6.3.1.1.4.1.0"),
        Value::ObjectId(oid("1.3.6.1.6.3.1.1.5.1")),
    );
    let mut c = community(&r, Version::V2c, "public");
    c.trap(vec![up.clone(), what.clone()]).unwrap();
    let p = c.inform(vec![up.clone(), what.clone()]).unwrap();
    assert_eq!(p.varbinds.len(), 2);
    let mut v1 = community(&r, Version::V1, "public");
    v1.trap_v1(crate::pdu::TrapV1 {
        enterprise: Oid::from_slice(crate::oid::arcs::QS400),
        agent_addr: [127, 0, 0, 1],
        generic: 0,
        specific: 0,
        time_stamp: 5,
        varbinds: Vec::new(),
    })
    .unwrap();
    // v3: an inform to the receiver's engine, a trap from our own.
    let mut u = usm(&r, SHA_AES, SecurityLevel::AuthPriv, false);
    u.inform(vec![up.clone(), what.clone()]).unwrap();
    assert!(matches!(u.trap(vec![]), Err(ClientError::Request(_))));
    let mut u = Client::new(
        r.addr,
        Security::Usm {
            user: creds(SHA_AES, false),
            level: SecurityLevel::AuthPriv,
            context_name: Vec::new(),
            context_engine_id: None,
        },
        Options {
            local_engine: Some(crate::engine::Engine::new(EngineId::qs400("SENDER"), 9).state()),
            ..fast()
        },
    )
    .unwrap();
    u.trap(vec![up, what]).unwrap();
    // Wait for the datagrams to land.
    let end = Instant::now() + Duration::from_secs(5);
    let kinds = loop {
        let k: Vec<PduType> = r
            .state
            .lock()
            .unwrap()
            .received
            .iter()
            .map(AnyPdu::kind)
            .collect();
        if k.len() >= 5 || Instant::now() > end {
            break k;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    for k in [PduType::TrapV2, PduType::Inform, PduType::TrapV1] {
        assert!(kinds.contains(&k), "{kinds:?}");
    }
    assert_eq!(kinds.len(), 5, "{kinds:?}");
}

#[test]
fn ipv6_loopback() {
    // Skipped where the host has no IPv6 loopback.
    let Some(r) = Responder::start("[::1]:0") else {
        return;
    };
    let mut c = community(&r, Version::V2c, "public");
    let p = c.get(&[oid("1.3.6.1.2.1.1.5.0")]).unwrap();
    assert_eq!(p.varbinds[0].value, Value::text("qs400"));
}
