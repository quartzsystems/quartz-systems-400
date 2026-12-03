// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

use std::net::UdpSocket;
use std::sync::mpsc::{self, Receiver as Rx};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::*;
use crate::agent::config::{TrapSecurity, TrapTarget};
use crate::agent::state::AgentState;
use crate::agent::trap::{Notification, Notifier, UdpNotifier};
use crate::client::{Client, KeySource, Options, Security, UsmCredentials};
use crate::engine::EngineId;
use crate::mib::modules::snmp::AgentStats;
use crate::oid::Oid;
use crate::pdu::TrapV1;
use crate::usm::key::password_to_key;
use crate::usm::{AuthProtocol, EngineState, PrivProtocol};
use crate::value::{Value, VarBind};

const USER: &[u8] = b"trapper";

fn ku(p: &[u8]) -> Vec<u8> {
    password_to_key(AuthProtocol::Sha1, p).unwrap()
}

fn master() -> MasterKeys {
    MasterKeys {
        name: USER.to_vec(),
        auth: Some((AuthProtocol::Sha1, ku(b"authpass1"))),
        privacy: Some((PrivProtocol::Aes128, ku(b"privpass1"))),
    }
}

fn local_engine() -> Engine {
    Engine::new(
        EngineId::text(crate::oid::QUARTZ_PEN, "MANAGER").unwrap(),
        7,
    )
}

/// A receiver on loopback; what it takes comes on the channel.
fn serve() -> (SocketAddr, Rx<Got>, Arc<Mutex<Vec<String>>>) {
    let engine = local_engine();
    let id = engine.state().id;
    let m = master();
    let user = UsmUser::from_keys(
        USER,
        m.auth.as_ref().map(|(p, k)| (*p, k.as_slice())),
        m.privacy.as_ref().map(|(p, k)| (*p, k.as_slice())),
        &id,
    )
    .unwrap();
    let mut r = Receiver::new(engine, Some(user), Some(m));
    let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = sock.local_addr().unwrap();
    let (tx, rx) = mpsc::channel();
    let refused = Arc::new(Mutex::new(Vec::new()));
    let why = Arc::clone(&refused);
    std::thread::spawn(move || {
        let mut buf = vec![0; 65_535];
        while let Ok((n, from)) = sock.recv_from(&mut buf) {
            let h = r.handle(&buf[..n], from);
            if let Some(a) = h.answer {
                let _ = sock.send_to(&a, from);
            }
            if let Some(w) = h.refused {
                why.lock().unwrap().push(w);
            }
            if let Some(g) = h.got
                && tx.send(g).is_err()
            {
                break;
            }
        }
    });
    (addr, rx, refused)
}

fn opts() -> Options {
    Options {
        timeout: Duration::from_millis(500),
        retries: 2,
        ..Options::default()
    }
}

fn v2(oid: &str) -> Vec<VarBind> {
    vec![
        VarBind::new(
            Oid::from_slice(crate::agent::trap::SYS_UPTIME),
            Value::TimeTicks(99),
        ),
        VarBind::new(
            Oid::from_slice(crate::agent::trap::TRAP_OID),
            Value::ObjectId(oid.parse().unwrap()),
        ),
        VarBind::new("1.3.6.1.4.1.9999.1.0".parse().unwrap(), Value::Integer(3)),
    ]
}

fn usm(level: SecurityLevel) -> Security {
    Security::Usm {
        user: UsmCredentials {
            name: USER.to_vec(),
            auth: Some((
                AuthProtocol::Sha1,
                KeySource::Password(b"authpass1".to_vec()),
            )),
            privacy: Some((
                PrivProtocol::Aes128,
                KeySource::Password(b"privpass1".to_vec()),
            )),
        },
        level,
        context_name: Vec::new(),
        context_engine_id: None,
    }
}

fn wait(rx: &Rx<Got>) -> Got {
    rx.recv_timeout(Duration::from_secs(5)).expect("a trap")
}

#[test]
fn community_traps_and_informs() {
    let (addr, rx, _) = serve();
    let v1 = Security::Community {
        version: Version::V1,
        community: b"anything".to_vec(),
    };
    let mut c = Client::new(addr, v1, opts()).unwrap();
    c.trap_v1(TrapV1 {
        enterprise: "1.3.6.1.4.1.9999".parse().unwrap(),
        agent_addr: [192, 0, 2, 1],
        generic: 3,
        specific: 0,
        time_stamp: 5,
        varbinds: Vec::new(),
    })
    .unwrap();
    let g = wait(&rx);
    assert_eq!(g.version, Version::V1);
    assert_eq!(g.principal, b"anything");
    assert_eq!(g.trap.trap_oid.to_string(), "1.3.6.1.6.3.1.1.5.4");
    let v2c = Security::Community {
        version: Version::V2c,
        community: b"public".to_vec(),
    };
    let mut c = Client::new(addr, v2c, opts()).unwrap();
    let resp = c.inform(v2("1.3.6.1.4.1.9999.0.1")).unwrap();
    assert_eq!(resp.kind, PduType::Response);
    let g = wait(&rx);
    assert!(g.inform);
    assert_eq!(g.trap.uptime, 99);
    assert_eq!(g.trap.objects.len(), 1);
}

#[test]
fn v3_informs_discover_this_engine() {
    let (addr, rx, refused) = serve();
    let mut c = Client::new(addr, usm(SecurityLevel::AuthPriv), opts()).unwrap();
    let resp = c.inform(v2("1.3.6.1.4.1.9999.0.2")).unwrap();
    assert_eq!(resp.kind, PduType::Response);
    assert_eq!(c.engine_id(), Some(local_engine().state().id.as_slice()));
    let g = wait(&rx);
    assert!(g.inform);
    assert_eq!(g.version, Version::V3);
    assert_eq!(g.level, Some(SecurityLevel::AuthPriv));
    assert_eq!(g.principal, USER);
    assert!(
        refused.lock().unwrap().is_empty(),
        "discovery is not refused"
    );
}

#[test]
fn v3_traps_from_other_engines() {
    let (addr, rx, refused) = serve();
    let sender = EngineState {
        id: EngineId::text(9999, "SENDER").unwrap().as_bytes().to_vec(),
        boots: 3,
        time: 100,
    };
    let mut o = opts();
    o.local_engine = Some(sender);
    let mut c = Client::new(addr, usm(SecurityLevel::AuthPriv), o).unwrap();
    c.trap(v2("1.3.6.1.4.1.9999.0.3")).unwrap();
    let g = wait(&rx);
    assert!(!g.inform);
    assert_eq!(g.trap.trap_oid.to_string(), "1.3.6.1.4.1.9999.0.3");
    // A wrong password does not check.
    let bad = Security::Usm {
        user: UsmCredentials {
            name: USER.to_vec(),
            auth: Some((
                AuthProtocol::Sha1,
                KeySource::Password(b"wrongpass".to_vec()),
            )),
            privacy: None,
        },
        level: SecurityLevel::AuthNoPriv,
        context_name: Vec::new(),
        context_engine_id: None,
    };
    let mut o = opts();
    o.local_engine = Some(EngineState {
        id: EngineId::text(9999, "SENDER").unwrap().as_bytes().to_vec(),
        boots: 3,
        time: 101,
    });
    Client::new(addr, bad, o)
        .unwrap()
        .trap(v2("1.3.6.1.4.1.9999.0.4"))
        .unwrap();
    assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());
    assert!(!refused.lock().unwrap().is_empty());
}

#[test]
fn the_agent_informs_until_answered() {
    let (addr, rx, _) = serve();
    let engine = Engine::new(EngineId::text(crate::oid::QUARTZ_PEN, "AGENT").unwrap(), 1);
    let state = Arc::new(AgentState::new(Arc::new(AgentStats::new()), engine));
    let m = master();
    let user = UsmUser::from_keys(
        USER,
        Some((AuthProtocol::Sha1, &m.auth.as_ref().unwrap().1)),
        Some((PrivProtocol::Aes128, &m.privacy.as_ref().unwrap().1)),
        &state.engine().id,
    )
    .unwrap();
    let targets = vec![TrapTarget {
        addr,
        security: TrapSecurity::Usm {
            user,
            level: SecurityLevel::AuthPriv,
            master: Some(m),
        },
        inform: true,
    }];
    let (otx, orx) = mpsc::channel();
    let mut n = UdpNotifier::new(state, targets)
        .with_inform_timing(Duration::from_millis(500), 3)
        .with_outcomes(otx);
    assert_eq!(n.notify(&Notification::ColdStart), 1);
    let g = wait(&rx);
    assert!(g.inform);
    assert_eq!(g.trap.trap_oid.to_string(), "1.3.6.1.6.3.1.1.5.1");
    let out = orx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(out.error, None);
    assert_eq!(out.name, "coldStart");
}

#[test]
fn an_unanswered_inform_gives_up() {
    // A port nobody answers on.
    let quiet = UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = quiet.local_addr().unwrap();
    let engine = Engine::new(EngineId::text(crate::oid::QUARTZ_PEN, "AGENT").unwrap(), 1);
    let state = Arc::new(AgentState::new(Arc::new(AgentStats::new()), engine));
    let targets = vec![TrapTarget {
        addr,
        security: TrapSecurity::Community {
            version: Version::V2c,
            community: b"public".to_vec(),
        },
        inform: true,
    }];
    let (otx, orx) = mpsc::channel();
    let mut n = UdpNotifier::new(state, targets)
        .with_inform_timing(Duration::from_millis(100), 3)
        .with_outcomes(otx);
    assert_eq!(n.notify(&Notification::WarmStart), 1);
    let out = orx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(out.error.is_some());
    let mut buf = [0; 2048];
    quiet
        .set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();
    let mut tries = 0;
    while quiet.recv(&mut buf).is_ok() {
        tries += 1;
    }
    assert_eq!(tries, 3, "three tries");
}
