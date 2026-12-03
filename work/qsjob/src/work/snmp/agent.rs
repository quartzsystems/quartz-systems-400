// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `QTMSNMP`: the agent on UDP 161 (IPv6 and IPv4), the subagent
//! channel's listener, traps. The agent runs on this thread between
//! looks at the job's end, so the job's link is used only here; what the
//! agent hands out (a kept `SET`, a log entry, a trap sent) is queued
//! and done here. The configuration comes from the service (1580),
//! asked again at most once a second; the engine's boots too (1582).

use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ipc::chan::Chan;
use snmp::agent::log::{AgentLog, AuthFailure, LogEntry, LogKind, TrapSent};
use snmp::agent::model::{self, SystemText};
use snmp::agent::sub::{self, Hub};
use snmp::agent::trap::{MessageTrap, Notification, UdpNotifier};
use snmp::agent::udp::Listener;
use snmp::agent::{Agent, AgentConfig, Persist, TextAttr};
use snmp::engine::{Engine, EngineId};
use snmp::msg::Version;
use snmp::usm::SecurityLevel;
use stg::snmp::{SnmpConfigAsk, SnmpConfigReply, SnmpLogEntry, SnmpLogOp, SnmpLogReply};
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
/// How often the configuration and the message traps are asked for.
const POLL: Duration = Duration::from_secs(1);
/// There while the agent has run since the IPL: its next start is warm.
const RAN: &str = "/run/qs400/snmp.ran";

/// What the agent hands the job.
enum Work {
    Keep(TextAttr, String),
    Request(LogEntry),
    AuthFailure(AuthFailure),
    Trap(TrapSent),
}

/// The agent's hooks, queued for the job.
struct Queued(Mutex<Sender<Work>>);

impl Queued {
    fn put(&self, w: Work) {
        if let Ok(tx) = self.0.lock() {
            let _ = tx.send(w);
        }
    }
}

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
        self.put(Work::Request(entry.clone()));
    }

    fn auth_failure(&mut self, failure: &AuthFailure) {
        self.put(Work::AuthFailure(failure.clone()));
    }

    fn trap(&mut self, sent: &TrapSent) {
        self.put(Work::Trap(sent.clone()));
    }
}

/// The configuration the service answered.
struct Loaded {
    change: u64,
    engine_id: Vec<u8>,
    agent: AgentConfig,
}

/// What `SYSD(*SYSGEN)` says.
fn system_text(link: &Shared) -> SystemText {
    let r = release::RELEASE;
    let serial = super::sysval(link, "QSRLNBR");
    SystemText {
        sysgen: format!("QS/400 V{}R{}M{} Quartz Systems {serial}", r.v, r.r, r.m)
            .trim_end()
            .to_string(),
        contact: String::new(),
    }
}

/// The configuration, or `None` when it is the one at `since`.
///
/// # Errors
/// The service's refusal.
pub(super) fn ask(link: &Shared, since: Option<u64>) -> Result<Option<super::Config>, String> {
    let r = link
        .borrow_mut()
        .with(|l| l.snmp_config(SnmpConfigAsk { since }))?;
    let SnmpConfigReply::Config { config } = r else {
        return Ok(None);
    };
    let cfg = snmp::config::record::decode(&config.records).map_err(|e| e.to_string())?;
    let keys = config
        .keys
        .into_iter()
        .map(|k| model::UserKeys {
            user: k.user,
            auth: k.auth,
            privacy: k.privacy,
            master_auth: k.master_auth,
            master_privacy: k.master_privacy,
        })
        .collect();
    Ok(Some(super::Config {
        change: config.change,
        engine_id: config.engine_id,
        cfg,
        keys,
    }))
}

fn load(link: &Shared, since: Option<u64>) -> Result<Option<Loaded>, String> {
    let Some(c) = ask(link, since)? else {
        return Ok(None);
    };
    let agent = model::agent_config(&c.cfg, &c.keys, &system_text(link));
    Ok(Some(Loaded {
        change: c.change,
        engine_id: c.engine_id,
        agent,
    }))
}

/// The engine for `id`, its boots counted.
fn engine(link: &Shared, id: &[u8]) -> Result<Engine, String> {
    let boots = link.borrow_mut().with(Client::snmp_boots)?;
    let id = EngineId::new(id.to_vec()).map_err(|e| e.to_string())?;
    Ok(Engine::new(id, boots))
}

fn level(l: SecurityLevel) -> &'static str {
    match l {
        SecurityLevel::NoAuthNoPriv => "NONE",
        SecurityLevel::AuthNoPriv => "AUTH",
        SecurityLevel::AuthPriv => "PRIV",
    }
}

fn log_op(link: &Shared, op: SnmpLogOp) {
    if let Err(e) = link.borrow_mut().with(|l| l.snmp_log(op)) {
        eprintln!("qsjob: QTMSNMP: SNMP log: {e}");
    }
}

/// A logged request or a failed authentication: the journal, and for
/// v3 `TCP4018` to `QSYSOPR`.
fn log(link: &Shared, engine_id: &[u8], w: Work) {
    match w {
        Work::Request(e) => {
            let v3 = e.version == Version::V3;
            let name = String::from_utf8_lossy(&e.principal).into_owned();
            log_op(
                link,
                SnmpLogOp::Entry {
                    entry: SnmpLogEntry {
                        kind: if e.kind == LogKind::Set { 'S' } else { 'G' },
                        community: if v3 { String::new() } else { name.clone() },
                        address: e.peer.ip().to_string(),
                        error_status: e.status,
                        error_index: e.index,
                        generic: -1,
                        specific: -1,
                        object: e.oids.first().map(ToString::to_string).unwrap_or_default(),
                        user: if v3 { name } else { String::new() },
                        level: e.level.map(level).unwrap_or_default().into(),
                        msg_error: String::new(),
                        engine_id: if v3 { engine_id.to_vec() } else { Vec::new() },
                    },
                },
            );
        }
        Work::AuthFailure(f) => {
            let v3 = f.version == Version::V3;
            let name = String::from_utf8_lossy(&f.principal).into_owned();
            log_op(
                link,
                SnmpLogOp::Entry {
                    entry: SnmpLogEntry {
                        kind: 'A',
                        community: if v3 { String::new() } else { name.clone() },
                        address: f.peer.ip().to_string(),
                        generic: -1,
                        specific: -1,
                        user: if v3 { name } else { String::new() },
                        msg_error: if v3 { "DGST" } else { "COMM" }.into(),
                        ..SnmpLogEntry::default()
                    },
                },
            );
            if v3 {
                log_op(
                    link,
                    SnmpLogOp::Operator {
                        msgid: "TCP4018".into(),
                        values: vec![
                            "*UNKNOWN".into(),
                            "*UNKNOWN".into(),
                            f.peer.ip().to_string(),
                        ],
                    },
                );
            }
        }
        Work::Trap(t) => {
            log_op(
                link,
                SnmpLogOp::Operator {
                    msgid: "TCP4016".into(),
                    values: vec![t.name.into()],
                },
            );
            if t.journal {
                for to in &t.to {
                    log_op(
                        link,
                        SnmpLogOp::Entry {
                            entry: SnmpLogEntry {
                                kind: 'T',
                                address: to.ip().to_string(),
                                generic: -1,
                                specific: -1,
                                object: t.trap_oid.to_string(),
                                ..SnmpLogEntry::default()
                            },
                        },
                    );
                }
            }
        }
        Work::Keep(..) => {}
    }
}

/// Keep a `SET` of the contact or location (1586); the change counter
/// it made, so the agent does not read its own change back.
fn keep(link: &Shared, attr: TextAttr, value: &str, change: u64) -> u64 {
    let (contact, location) = match attr {
        TextAttr::Contact => (Some(value.to_string()), None),
        TextAttr::Location => (None, Some(value.to_string())),
    };
    match link.borrow_mut().with(|l| l.snmp_keep(contact, location)) {
        Ok(n) if n == change.wrapping_add(1) => n,
        Ok(_) => change,
        Err(e) => {
            eprintln!("qsjob: QTMSNMP: {attr:?} not kept: {e}");
            change
        }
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

/// The operator messages `msgtrap.conf` names since `mark`, as traps.
fn message_traps(link: &Shared, agent: &mut Agent, mark: &mut Option<u64>) {
    let after = mark.unwrap_or(u64::MAX);
    let r = link
        .borrow_mut()
        .with(|l| l.snmp_log(SnmpLogOp::Messages { after }));
    match r {
        Ok(SnmpLogReply::Messages { next, messages }) => {
            if mark.is_some() {
                for m in messages {
                    agent.notify(&Notification::Message(MessageTrap {
                        id: m.id,
                        severity: m.severity,
                        text: m.text,
                    }));
                }
            }
            *mark = Some(next);
        }
        Ok(SnmpLogReply::Done) => {}
        Err(e) => eprintln!("qsjob: QTMSNMP: message traps: {e}"),
    }
}

/// Run `QTMSNMP`. Never returns.
pub fn run(mut ctl: Chan, link: &Shared, start: &Start) -> ! {
    super::log_to_console();
    let first = match load(link, None) {
        Ok(Some(l)) => l,
        Ok(None) => crate::start::end(&mut ctl, "QTMSNMP: no configuration"),
        Err(e) => crate::start::end(&mut ctl, &format!("QTMSNMP: {e}")),
    };
    let mut change = first.change;
    let mut engine_id = first.engine_id.clone();
    let eng = match engine(link, &engine_id) {
        Ok(e) => e,
        Err(e) => crate::start::end(&mut ctl, &format!("QTMSNMP: {e}")),
    };
    let cfg = first.agent;
    let host = NetHost::default();
    host.refresh(link);
    let mut agent = match Agent::new(cfg.clone(), eng, Box::new(host.clone())) {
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
    let mut mark = None;
    message_traps(link, &mut agent, &mut mark);
    agent.started(cold());
    let ender = Ender::new(&ctl, start.number);
    stg::remote::status(link, wm::job::Status::Selw, "");
    let mut named = Instant::now();
    let mut polled = Instant::now();
    let mut why = "ENDTCPSVR".to_string();
    loop {
        listener.serve(&mut agent, TURN);
        while let Ok(w) = rx.try_recv() {
            match w {
                Work::Keep(attr, value) => change = keep(link, attr, &value, change),
                other => log(link, &engine_id, other),
            }
        }
        if polled.elapsed() >= POLL {
            polled = Instant::now();
            match load(link, Some(change)) {
                Ok(Some(l)) => {
                    change = l.change;
                    if l.engine_id != engine_id {
                        match engine(link, &l.engine_id) {
                            Ok(e) => agent.state().set_engine(e),
                            Err(e) => {
                                why = format!("QTMSNMP: {e}");
                                break;
                            }
                        }
                        engine_id = l.engine_id;
                    }
                    agent.apply(l.agent);
                }
                Ok(None) => {}
                Err(e) => eprintln!("qsjob: QTMSNMP: configuration: {e}"),
            }
            message_traps(link, &mut agent, &mut mark);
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
    let _ = ctl.send(&FromJob::Ending { reason: why });
    std::process::exit(0)
}
