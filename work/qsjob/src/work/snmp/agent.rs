// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `QTMSNMP`: the agent on UDP 161 (IPv6 and IPv4), the subagent
//! channel's listener, traps. The agent runs on this thread between
//! looks at the job's end, so the job's link is used only here; what the
//! agent hands out (a kept `SET`, a log entry) is queued and done here.

use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ipc::chan::Chan;
use snmp::agent::log::{AgentLog, AuthFailure, LogEntry};
use snmp::agent::sub::{self, Hub};
use snmp::agent::trap::UdpNotifier;
use snmp::agent::udp::Listener;
use snmp::agent::{Agent, AgentConfig, Persist, TextAttr};
use snmp::engine::{Engine, EngineId};
use stg::{Client, Shared};
use wm::ctl::{FromJob, Start};

use super::host::NetHost;
use crate::work::netsvc::Ender;

/// The agent's port.
const PORT: u16 = 161;
/// How long the agent waits for a request before looking at the job.
const TURN: Duration = Duration::from_millis(250);
/// How often TCP/IP's names are read again.
const NAMES: Duration = Duration::from_secs(30);
/// There while the agent has run since the IPL: its next start is warm.
const RAN: &str = "/run/qs400/snmp.ran";
/// 2020-01-01T00:00:00Z.
const BOOTS_EPOCH: u64 = 1_577_836_800;

/// What the agent hands the job.
enum Work {
    Keep(TextAttr, String),
    Request(LogEntry),
    AuthFailure(AuthFailure),
}

/// A `SET` of `sysContact` or `sysLocation`, kept by the job.
struct Queued(Mutex<Sender<Work>>);

impl Persist for Queued {
    fn set_text(&mut self, attr: TextAttr, value: &str) -> Result<(), String> {
        self.0
            .lock()
            .map_err(|_| "the job's queue is gone".to_string())?
            .send(Work::Keep(attr, value.to_string()))
            .map_err(|e| e.to_string())
    }
}

impl AgentLog for Queued {
    fn request(&mut self, entry: &LogEntry) {
        if let Ok(tx) = self.0.lock() {
            let _ = tx.send(Work::Request(entry.clone()));
        }
    }

    fn auth_failure(&mut self, failure: &AuthFailure) {
        if let Ok(tx) = self.0.lock() {
            let _ = tx.send(Work::AuthFailure(failure.clone()));
        }
    }
}

/// The configuration the agent runs with.
///
/// BLOCKED(rel): request 1580 (`snmp_config`, SN-2) answers the whole
/// configuration; until it is on main the agent runs the shipped one
/// (community `public`, read only).
fn config(_link: &Shared) -> AgentConfig {
    AgentConfig::shipped()
}

/// `snmpEngineBoots`.
///
/// BLOCKED(rel): request 1582 (`snmp_boots`, SN-2) counts the boots in
/// the store; until it is on main they are the seconds since 2020, which
/// move on at every start while the clock does.
fn boots(_link: &Shared) -> u32 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    u32::try_from(now.saturating_sub(BOOTS_EPOCH).max(1)).unwrap_or(i32::MAX.unsigned_abs())
}

/// Keep a `SET` of the contact or location as `CHGSNMPA` would.
///
/// BLOCKED(rel): SN-2's configuration requests keep it; until they are
/// on main it is `CHGSNMPA` run as the job's user, and a refusal is
/// logged (the value stays set in the agent until it ends).
fn keep(link: &Shared, attr: TextAttr, value: &str) {
    let kwd = match attr {
        TextAttr::Contact => "SYSCONTACT",
        TextAttr::Location => "SYSLOC",
    };
    let cmd = format!("CHGSNMPA {kwd}('{}')", value.replace('\'', "''"));
    let r = link.borrow_mut().with(|l| l.exec(cmd));
    if r.text.contains("CPF") || r.text.contains("CPD") {
        eprintln!("qsjob: QTMSNMP: {kwd} not kept: {}", r.text.trim());
    }
}

/// A logged request or a failed authentication.
///
/// BLOCKED(rel): request 1583 (`snmp_log`, SN-2) writes them to the
/// journal `QUSRSYS/QSNMP`; until it is on main they go to the job's
/// trace.
fn log(w: &Work) {
    match w {
        Work::Request(e) => eprintln!(
            "qsjob: QTMSNMP: {:?} from {} as {}: status {} index {}, {} objects",
            e.kind,
            e.peer,
            String::from_utf8_lossy(&e.principal),
            e.status,
            e.index,
            e.oids.len()
        ),
        Work::AuthFailure(f) => eprintln!(
            "qsjob: QTMSNMP: authentication failed from {} as {}: {}",
            f.peer,
            String::from_utf8_lossy(&f.principal),
            f.why
        ),
        Work::Keep(..) => {}
    }
}

/// Whether this start is the first since the IPL (`coldStart`), and
/// mark it.
fn cold() -> bool {
    let first = !Path::new(RAN).exists();
    if let Err(e) = std::fs::write(RAN, b"") {
        eprintln!("qsjob: QTMSNMP: {RAN}: {e}");
    }
    first
}

/// Run `QTMSNMP`. Never returns.
pub fn run(mut ctl: Chan, link: &Shared, start: &Start) -> ! {
    let cfg = config(link);
    let serial = super::sysval(link, "QSRLNBR");
    let engine = Engine::new(EngineId::qs400(&serial), boots(link));
    let host = NetHost::default();
    host.refresh(link);
    let mut agent = match Agent::new(cfg.clone(), engine, Box::new(host.clone())) {
        Ok(a) => a,
        Err(e) => crate::start::end(&mut ctl, &format!("QTMSNMP: {e}")),
    };
    let (tx, rx): (Sender<Work>, Receiver<Work>) = mpsc::channel();
    agent.set_persist(Box::new(Queued(Mutex::new(tx.clone()))));
    agent.set_log(Box::new(Queued(Mutex::new(tx))));
    agent.set_notifier(Box::new(UdpNotifier::new(
        Arc::clone(agent.state()),
        cfg.attrs.trap_managers.clone(),
    )));
    let hub = Hub::new(cfg.attrs.default_timeout, cfg.attrs.max_timeout);
    agent.attach(Arc::clone(&hub));
    let listener = match Listener::bind_any(PORT) {
        Ok(l) => l,
        Err(e) => crate::start::end(&mut ctl, &format!("QTMSNMP: UDP port {PORT}: {e}")),
    };
    if let Err(e) = sub::listen(Arc::clone(&hub), Path::new(sub::SOCKET)) {
        eprintln!("qsjob: QTMSNMP: {}: {e}", sub::SOCKET);
    }
    eprintln!(
        "qsjob: QTMSNMP answering on {}",
        listener
            .local_addrs()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    );
    agent.started(cold());
    let ender = Ender::new(&ctl, start.number);
    stg::remote::status(link, wm::job::Status::Selw, "");
    let mut named = Instant::now();
    loop {
        listener.serve(&mut agent, TURN);
        while let Ok(w) = rx.try_recv() {
            match w {
                Work::Keep(attr, value) => keep(link, attr, &value),
                other => log(&other),
            }
        }
        if named.elapsed() >= NAMES {
            host.refresh(link);
            named = Instant::now();
        }
        if ender.ended(link, Duration::ZERO) {
            break;
        }
    }
    hub.disconnect();
    let _ = std::fs::remove_file(sub::SOCKET);
    let _ = ctl.send(&FromJob::Ending {
        reason: "ENDTCPSVR".into(),
    });
    std::process::exit(0)
}
