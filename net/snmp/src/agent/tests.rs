// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The agent in memory: starts, link traps from the host's changes, the
//! log hook.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use super::log::{AgentLog, AuthFailure, LogEntry, LogKind};
use super::testing::{Recorder, config, engine_id};
use super::trap::Notification;
use super::{Agent, REFRESH};
use crate::engine::Engine;
use crate::mib::host::{Host, IfStatus, MemHost, Network, Snapshot, System};
use crate::msg::{CommunityMessage, Version};
use crate::pdu::{Pdu, PduType};
use crate::value::VarBind;

/// A host whose snapshot the test changes.
#[derive(Clone)]
struct Shared(Arc<Mutex<Snapshot>>);

impl Host for Shared {
    fn system(&self) -> Option<System> {
        self.0.lock().unwrap().system.clone()
    }
    fn network(&self) -> Option<Network> {
        self.0.lock().unwrap().network.clone()
    }
}

fn agent(host: Box<dyn Host + Send>) -> (Agent, Recorder) {
    let mut a = Agent::new(config(), Engine::new(engine_id(), 1), host).unwrap();
    let notes = Recorder::default();
    a.set_notifier(Box::new(notes.clone()));
    (a, notes)
}

fn names(r: &Recorder) -> Vec<&'static str> {
    r.0.lock().unwrap().iter().map(Notification::name).collect()
}

#[test]
fn cold_and_warm_starts() {
    let (mut a, notes) = agent(Box::new(MemHost::sample()));
    a.started(true);
    a.started(false);
    assert_eq!(names(&notes), ["coldStart", "warmStart"]);
}

#[test]
fn links_going_down_and_up_are_told() {
    let snap = Arc::new(Mutex::new(MemHost::sample().snap));
    let (mut a, notes) = agent(Box::new(Shared(Arc::clone(&snap))));
    a.started(true);
    let set = |oper| {
        let mut s = snap.lock().unwrap();
        let i = s.network.as_mut().unwrap().interfaces.last_mut().unwrap();
        i.oper = oper;
        i.index
    };
    let index = set(IfStatus::Down);
    std::thread::sleep(REFRESH);
    a.tick();
    set(IfStatus::Up);
    std::thread::sleep(REFRESH);
    a.tick();
    // Nothing changed: nothing told.
    std::thread::sleep(REFRESH);
    a.tick();
    let got = notes.0.lock().unwrap().clone();
    assert_eq!(got.len(), 3, "{got:?}");
    assert!(matches!(&got[1], Notification::LinkDown(l) if l.index == index));
    assert!(matches!(&got[2], Notification::LinkUp(l) if l.index == index));
}

#[derive(Clone, Default)]
struct Logged(Arc<Mutex<(Vec<LogEntry>, Vec<AuthFailure>)>>);

impl AgentLog for Logged {
    fn request(&mut self, e: &LogEntry) {
        self.0.lock().unwrap().0.push(e.clone());
    }
    fn auth_failure(&mut self, f: &AuthFailure) {
        self.0.lock().unwrap().1.push(f.clone());
    }
}

#[test]
fn requests_are_logged_where_the_community_says() {
    let mut cfg = config();
    cfg.communities[0].log_get = true;
    let mut a = Agent::new(
        cfg,
        Engine::new(engine_id(), 1),
        Box::new(MemHost::sample()),
    )
    .unwrap();
    let log = Logged::default();
    a.set_log(Box::new(log.clone()));
    let peer: SocketAddr = "192.0.2.9:4000".parse().unwrap();
    let ask = |community: &[u8], kind| {
        CommunityMessage {
            version: Version::V2c,
            community: community.to_vec(),
            pdu: Pdu::new(
                kind,
                1,
                vec![VarBind::null("1.3.6.1.2.1.1.1.0".parse().unwrap())],
            )
            .into(),
        }
        .encode()
    };
    assert!(a.handle(&ask(b"public", PduType::Get), peer).is_some());
    // `private` logs nothing; a bad community is an authentication
    // failure.
    assert!(a.handle(&ask(b"private", PduType::Get), peer).is_some());
    assert!(a.handle(&ask(b"nosuch", PduType::Get), peer).is_none());
    let (requests, failures) = log.0.lock().unwrap().clone();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].kind, LogKind::Get);
    assert_eq!(requests[0].principal, b"public");
    assert_eq!(requests[0].peer, peer);
    assert_eq!(requests[0].oids.len(), 1);
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].principal, b"nosuch");
}
