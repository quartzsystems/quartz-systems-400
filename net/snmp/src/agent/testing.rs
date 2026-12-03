// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The tests' fixture, as `MemHost::sample` is the tree's: a
//! configuration with a read and a write community and v3 users, an
//! agent on a loopback socket, and a notifier that records.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::config::{AgentConfig, CommunityCfg, V3User};
use super::state::AgentState;
use super::trap::{Notification, Notifier};
use super::udp::Listener;
use super::{Agent, Persist, TextAttr};
use crate::engine::{Engine, EngineId};
use crate::mib::host::{Host, MemHost, UdpEndpoint};
use crate::usm::proto::{AUTH_PROTOCOLS, PRIV_PROTOCOLS};
use crate::usm::{AuthProtocol, PrivProtocol, UsmUser};
use crate::vacm::ibm::{ObjAccess, ObjectSel, VacmRule, ViewTypes};

/// The fixture's engine ID.
#[must_use]
pub fn engine_id() -> EngineId {
    EngineId::qs400("FIXTURE")
}

/// A user from passwords, localized to [`engine_id`].
///
/// # Panics
/// On a password the USM refuses (an empty one).
#[must_use]
pub fn user(
    name: &str,
    auth: Option<(AuthProtocol, &str)>,
    privacy: Option<(PrivProtocol, &str)>,
) -> V3User {
    let user = UsmUser::from_passwords(
        name.as_bytes(),
        auth.map(|(p, s)| (p, s.as_bytes())),
        privacy.map(|(p, s)| (p, s.as_bytes())),
        engine_id().as_bytes(),
    )
    .expect("fixture keys");
    V3User {
        user,
        log_set: false,
        log_get: false,
    }
}

fn auth_name(p: AuthProtocol) -> &'static str {
    match p {
        AuthProtocol::Md5 => "md5",
        AuthProtocol::Sha1 => "sha",
        AuthProtocol::Sha224 => "sha224",
        AuthProtocol::Sha256 => "sha256",
        AuthProtocol::Sha384 => "sha384",
        AuthProtocol::Sha512 => "sha512",
    }
}

fn priv_name(p: PrivProtocol) -> &'static str {
    match p {
        PrivProtocol::Des => "des",
        PrivProtocol::Aes128 => "aes",
        PrivProtocol::Aes192 => "aes192",
        PrivProtocol::Aes256 => "aes256",
    }
}

/// `tools/snmptest`'s matrix: `STNOAUTH` and one user per protocol pair
/// (`STMD5`, `STMD5DES`, ..., `STSHA512AES256`), passwords `auth-` and
/// `priv-` the name in lower case.
#[must_use]
pub fn matrix() -> Vec<V3User> {
    let mut v = vec![user("STNOAUTH", None, None)];
    for a in AUTH_PROTOCOLS {
        for p in std::iter::once(None).chain(PRIV_PROTOCOLS.into_iter().map(Some)) {
            let mut name = format!("ST{}", auth_name(a).to_ascii_uppercase());
            if let Some(p) = p {
                name.push_str(&priv_name(p).to_ascii_uppercase());
            }
            let lower = name.to_ascii_lowercase();
            let auth_pw = format!("auth-{lower}");
            let priv_pw = format!("priv-{lower}");
            v.push(user(
                &name,
                Some((a, &auth_pw)),
                p.map(|p| (p, priv_pw.as_str())),
            ));
        }
    }
    v
}

/// The fixture's configuration: `public` reads, `private` writes (from
/// any address), v3 taken; the users `reader` (SHA, AES), `nopriv`
/// (MD5), `noauth`, `limited` (SHA-256, AES; no `*IFCTBL`), `writer`
/// (SHA; writes `*SYSTEM`), and the matrix.
#[must_use]
pub fn config() -> AgentConfig {
    let mut c = AgentConfig::shipped();
    c.communities.push(CommunityCfg {
        name: b"private".to_vec(),
        managers: None,
        access: ObjAccess::Write,
        log_set: false,
        log_get: false,
    });
    c.attrs.allow_v3 = true;
    c.attrs.contact = "Operations".into();
    c.attrs.location = "Machine room".into();
    c.users = vec![
        user(
            "reader",
            Some((AuthProtocol::Sha1, "readerauth")),
            Some((PrivProtocol::Aes128, "readerpriv")),
        ),
        user("nopriv", Some((AuthProtocol::Md5, "noprivauth")), None),
        user("noauth", None, None),
        user(
            "limited",
            Some((AuthProtocol::Sha256, "limitedauth")),
            Some((PrivProtocol::Aes128, "limitedpriv")),
        ),
        user("writer", Some((AuthProtocol::Sha1, "writerauth")), None),
    ];
    c.users.extend(matrix());
    c.rules = vec![
        VacmRule {
            name: "NOIFC".into(),
            include: false,
            view_types: ViewTypes::ALL,
            objects: vec![ObjectSel::Special("*IFCTBL")],
            users: Some(vec![b"limited".to_vec()]),
        },
        VacmRule {
            name: "WRSYS".into(),
            include: true,
            view_types: ViewTypes {
                write: true,
                ..ViewTypes::default()
            },
            objects: vec![ObjectSel::Special("*SYSTEM")],
            users: Some(vec![b"writer".to_vec()]),
        },
    ];
    c
}

/// Records every notification.
#[derive(Clone, Default)]
pub struct Recorder(pub Arc<Mutex<Vec<Notification>>>);

impl Notifier for Recorder {
    fn notify(&mut self, n: &Notification) -> usize {
        if let Ok(mut v) = self.0.lock() {
            v.push(n.clone());
        }
        1
    }
}

/// Records every kept `SET`.
#[derive(Clone, Default)]
pub struct Kept(pub Arc<Mutex<Vec<(TextAttr, String)>>>);

impl Persist for Kept {
    fn set_text(&mut self, attr: TextAttr, value: &str) -> Result<(), String> {
        if let Ok(mut v) = self.0.lock() {
            v.push((attr, value.to_string()));
        }
        Ok(())
    }
}

/// [`MemHost::sample`] with the agent's own UDP port among its endpoints.
#[must_use]
pub fn host_with_port(port: u16) -> MemHost {
    let mut h = MemHost::sample();
    if let Some(n) = h.snap.network.as_mut() {
        n.udp.push(UdpEndpoint {
            local: SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)),
            remote: None,
            process: None,
        });
    }
    h
}

/// An agent running on a loopback socket on a thread of its own.
pub struct Running {
    /// Where it answers.
    pub addr: SocketAddr,
    /// Its counters and engine.
    pub state: Arc<AgentState>,
    /// What it notified.
    pub notes: Recorder,
    /// What `SET`s it kept.
    pub kept: Kept,
    stop: Arc<AtomicBool>,
}

impl Running {
    /// `cfg` over `host` on 127.0.0.1 (port 0: any).
    ///
    /// # Panics
    /// When the socket or the agent cannot be made.
    #[must_use]
    pub fn start(cfg: AgentConfig, host: Option<Box<dyn Host + Send>>, port: u16) -> Self {
        let sock = UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).expect("loopback socket");
        let addr = sock.local_addr().expect("address");
        let host = host.unwrap_or_else(|| Box::new(host_with_port(addr.port())));
        let mut agent = Agent::new(cfg, Engine::new(engine_id(), 7), host).expect("agent");
        let notes = Recorder::default();
        let kept = Kept::default();
        agent.set_notifier(Box::new(notes.clone()));
        agent.set_persist(Box::new(kept.clone()));
        let state = Arc::clone(agent.state());
        let stop = Arc::new(AtomicBool::new(false));
        let listener = Listener::new(vec![sock]).expect("listener");
        let s = Arc::clone(&stop);
        std::thread::spawn(move || {
            agent.started(true);
            while !s.load(Ordering::Relaxed)
                && listener.serve(&mut agent, Duration::from_millis(100))
            {}
        });
        Self {
            addr,
            state,
            notes,
            kept,
            stop,
        }
    }

    /// Run the agent on until the process ends (examples).
    pub fn keep(self) {
        std::mem::forget(self);
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
