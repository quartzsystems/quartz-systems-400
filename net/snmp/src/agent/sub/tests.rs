// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The channel in memory: frames, the subagent's answers, the agent
//! forwarding to it, a timeout and a disconnection.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::pipe::pipe;
use super::*;
use crate::agent::Agent;
use crate::agent::testing::{config, engine_id};
use crate::engine::Engine;
use crate::mib::host::MemHost;
use crate::msg::{CommunityMessage, Message, Version};
use crate::pdu::{AnyPdu, ErrorStatus, Pdu, PduType};
use crate::value::Value;

fn o(s: &str) -> Oid {
    s.parse().unwrap()
}

#[test]
fn frames_round_trip() {
    let msgs = [
        SubMsg::Register {
            timeout: 0,
            roots: vec![o("1.3.6.1.2.1.25"), o("1.3.6.1.4.1.32473.400")],
        },
        SubMsg::Registered { timeout: 5 },
        SubMsg::Refused { why: "no".into() },
        SubMsg::Get {
            id: 9,
            oid: o("1.3.6.1.2.1.25.1.1.0"),
        },
        SubMsg::Next {
            id: 10,
            root: o("1.3.6.1.2.1.25"),
            oid: o("1.3.6.1.2.1.1"),
        },
        SubMsg::Answer {
            id: 10,
            binds: vec![VarBind::new(o("1.3.6.1.2.1.25.1.1.0"), Value::TimeTicks(4))],
        },
        SubMsg::Answer {
            id: 11,
            binds: Vec::new(),
        },
        SubMsg::Failed {
            id: 12,
            why: "storage service".into(),
        },
    ];
    let mut buf = Vec::new();
    for m in &msgs {
        send(&mut buf, m).unwrap();
    }
    let mut r = buf.as_slice();
    for m in &msgs {
        assert_eq!(recv(&mut r).unwrap().as_ref(), Some(m));
    }
    assert!(recv(&mut r).unwrap().is_none());
    assert!(SubMsg::decode(&[0xaf, 0]).is_err());
}

#[test]
fn subagent_answers_from_its_roots() {
    let mut s = Subagent::new(Box::new(MemHost::sample())).unwrap();
    let hr = o("1.3.6.1.2.1.25");
    // Before the subtree: its first instance.
    let first = s.next(&hr, &o("1.3.6.1.2.1.1")).unwrap();
    assert!(first.oid.starts_with(&hr));
    // Within it: the next; past it: none.
    let second = s.next(&hr, &first.oid).unwrap();
    assert!(second.oid > first.oid);
    assert!(s.next(&hr, &o("1.3.6.1.2.1.26")).is_none());
    assert!(matches!(s.get(&first.oid), v if v == first.value));
    assert_eq!(s.get(&o("1.3.6.1.2.1.25.99.0")), Value::NoSuchObject);
}

fn ask(agent: &mut Agent, kind: PduType, oid: &str) -> Pdu {
    let peer: SocketAddr = "127.0.0.1:5000".parse().unwrap();
    let raw = CommunityMessage {
        version: Version::V2c,
        community: b"public".to_vec(),
        pdu: Pdu::new(kind, 1, vec![VarBind::null(o(oid))]).into(),
    }
    .encode();
    let out = agent.handle(&raw, peer).expect("an answer");
    match Message::decode(&out).unwrap() {
        Message::Community(CommunityMessage {
            pdu: AnyPdu::Pdu(p),
            ..
        }) => p,
        other => panic!("{other:?}"),
    }
}

fn agent() -> Agent {
    Agent::new(
        config(),
        Engine::new(engine_id(), 1),
        Box::new(MemHost::sample()),
    )
    .unwrap()
}

fn wait_for(hub: &Hub, connected: bool) {
    let t = Instant::now();
    while hub.connected() != connected {
        assert!(t.elapsed() < Duration::from_secs(5), "hub never changed");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn agent_forwards_to_the_subagent() {
    let mut a = agent();
    let hub = Hub::new(5, 60);
    a.attach(Arc::clone(&hub));
    // Without a subagent the host resources are not there.
    let p = ask(&mut a, PduType::Get, "1.3.6.1.2.1.25.1.1.0");
    assert_eq!(p.varbinds[0].value, Value::NoSuchObject);
    let (ours, theirs) = pipe();
    let sub = std::thread::spawn(move || {
        let mut s = Subagent::new(Box::new(MemHost::sample())).unwrap();
        s.serve(theirs, 0)
    });
    hub.accept(ours).unwrap();
    let p = ask(&mut a, PduType::Get, "1.3.6.1.2.1.25.1.1.0");
    assert!(matches!(p.varbinds[0].value, Value::TimeTicks(_)), "{p:?}");
    // A walk crosses from the agent's objects into the subagent's.
    let p = ask(&mut a, PduType::GetNext, "1.3.6.1.2.1.10");
    assert!(p.varbinds[0].oid.starts_with(&o("1.3.6.1.2.1")));
    let p = ask(&mut a, PduType::GetNext, "1.3.6.1.2.1.24");
    assert!(p.varbinds[0].oid.starts_with(&o("1.3.6.1.2.1.25")), "{p:?}");
    let p = ask(&mut a, PduType::GetNext, "1.3.6.1.4.1.32473.400");
    assert!(p.varbinds[0].oid.starts_with(&o("1.3.6.1.4.1.32473.400")));
    // A set below a forwarded subtree is not writable.
    let peer: SocketAddr = "127.0.0.1:5000".parse().unwrap();
    let raw = CommunityMessage {
        version: Version::V2c,
        community: b"private".to_vec(),
        pdu: Pdu::new(
            PduType::Set,
            2,
            vec![VarBind::new(o("1.3.6.1.2.1.25.1.1.0"), Value::TimeTicks(1))],
        )
        .into(),
    }
    .encode();
    let out = a.handle(&raw, peer).unwrap();
    let Message::Community(m) = Message::decode(&out).unwrap() else {
        panic!()
    };
    let AnyPdu::Pdu(p) = m.pdu else { panic!() };
    assert_eq!(p.status(), Some(ErrorStatus::NotWritable));
    // The subagent goes: its subtrees go with it.
    hub.disconnect();
    assert!(sub.join().unwrap().is_ok());
    assert!(!hub.connected());
    let p = ask(&mut a, PduType::Get, "1.3.6.1.2.1.25.1.1.0");
    assert_eq!(p.varbinds[0].value, Value::NoSuchObject);
}

#[test]
fn disconnection_and_timeout() {
    let mut a = agent();
    let hub = Hub::new(1, 2);
    a.attach(Arc::clone(&hub));
    // A subagent that registers and never answers.
    let (ours, mut theirs) = pipe();
    let mut reader = theirs.reader().unwrap();
    let silent = std::thread::spawn(move || {
        send(
            &mut theirs,
            &SubMsg::Register {
                timeout: 30,
                roots: vec![o("1.3.6.1.2.1.25")],
            },
        )
        .unwrap();
        let granted = recv(&mut *reader).unwrap();
        // Read one request, then hang up.
        let asked = recv(&mut *reader).unwrap();
        (granted, asked)
    });
    hub.accept(ours).unwrap();
    let t = Instant::now();
    let p = ask(&mut a, PduType::Get, "1.3.6.1.2.1.25.1.1.0");
    assert_eq!(p.status(), Some(ErrorStatus::GenErr));
    // MAXTIMEOUT 2 capped the 30 asked.
    assert!(t.elapsed() < Duration::from_secs(5));
    let (granted, asked) = silent.join().unwrap();
    assert_eq!(granted, Some(SubMsg::Registered { timeout: 2 }));
    assert!(matches!(asked, Some(SubMsg::Get { .. })));
    wait_for(&hub, false);
    let p = ask(&mut a, PduType::Get, "1.3.6.1.2.1.25.1.1.0");
    assert_eq!(p.varbinds[0].value, Value::NoSuchObject);
    let p = ask(&mut a, PduType::GetNext, "1.3.6.1.2.1.24");
    assert!(!p.varbinds[0].oid.starts_with(&o("1.3.6.1.2.1.25")));
}

#[test]
fn registration_is_checked() {
    let hub = Hub::new(5, 60);
    let (ours, mut theirs) = pipe();
    send(
        &mut theirs,
        &SubMsg::Register {
            timeout: 0,
            roots: Vec::new(),
        },
    )
    .unwrap();
    assert!(hub.accept(ours).is_err());
    let mut r = theirs.reader().unwrap();
    assert!(matches!(
        recv(&mut *r).unwrap(),
        Some(SubMsg::Refused { .. })
    ));
    assert!(!hub.connected());
}
