// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `QTMSNMPTRP`: the local trap manager (docs/SNMP.md §6.4). It takes
//! traps and informs on UDP 162 (`snmp::trapmgr`), calls the programs of
//! exit point `QIBM_QZCA_SNMPTRAP` with each, journals them with
//! `LOGTRP(*YES)` and forwards them to `TRPMGR`'s managers with
//! `FWDTRP(*YES)`. The configuration comes from the service (1580),
//! asked again at most once a second.

use std::net::{IpAddr, SocketAddr};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use regfac::ExitRequest;
use regfac::formats::snmp::Trap as ExitTrap;
use snmp::agent::model;
use snmp::agent::state::AgentState;
use snmp::agent::trap::{Notification, Notifier, UdpNotifier};
use snmp::agent::{AgentConfig, TrapTarget};
use snmp::engine::{Engine, EngineId};
use snmp::mib::modules::snmp::AgentStats;
use snmp::msg::Version;
use snmp::trapmgr::udp::Sockets;
use snmp::trapmgr::{Got, Receiver};
use snmp::usm::SecurityLevel;
use stg::snmp::{SnmpLogEntry, SnmpLogOp};
use stg::{Client, Shared};
use wm::ctl::{FromJob, Start};

use crate::console::Console;

/// The trap manager's port.
pub const PORT: u16 = 162;
/// The exit point.
pub const EXIT_POINT: &str = "QIBM_QZCA_SNMPTRAP";
/// How long a wait for a trap lasts before the job is looked at.
const TURN: Duration = Duration::from_millis(250);
/// How often the configuration is asked for.
const POLL: Duration = Duration::from_secs(1);

/// What the configuration says the trap manager does.
struct Running {
    change: u64,
    receiver: Receiver,
    log: bool,
    forward: bool,
    targets: Vec<TrapTarget>,
    bind: Option<IpAddr>,
}

/// `FWDTRP` from the request data (`STRTRPMGR FWDTRP(*YES)`); `None`
/// when it does not say.
fn fwdtrp(rqsdta: &str) -> Option<bool> {
    let u = rqsdta.to_ascii_uppercase();
    let v = u
        .split("FWDTRP(")
        .nth(1)?
        .split(')')
        .next()?
        .trim()
        .to_string();
    Some(v == "*YES")
}

fn running(c: &super::Config, forward: Option<bool>) -> Result<Running, String> {
    let ltm = &c.cfg.attrs.local_trap_manager;
    let bind = ltm
        .inform_address
        .as_deref()
        .map(|a| snmp::config::check::address(a).map_err(|e| e.to_string()))
        .transpose()?;
    let id = EngineId::new(c.engine_id.clone()).map_err(|e| e.to_string())?;
    // Informs name this system's engine; its boots as last counted
    // (only the agent counts them).
    let engine = Engine::new(id, c.cfg.attrs.engine_boots);
    let (user, master) = model::trap_manager_user(&c.cfg, &c.keys).unzip();
    let agent: AgentConfig = model::agent_config(&c.cfg, &c.keys, &model::SystemText::default());
    Ok(Running {
        change: c.change,
        receiver: Receiver::new(engine, user, master.flatten()),
        log: c.cfg.attrs.log_trap,
        forward: forward.unwrap_or(ltm.forward),
        targets: agent.attrs.trap_managers,
        bind,
    })
}

fn version(v: Version) -> &'static str {
    match v {
        Version::V1 => "*SNMPV1",
        Version::V2c => "*SNMPV2C",
        Version::V3 => "*SNMPV3",
    }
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
        eprintln!("qsjob: QTMSNMPTRP: SNMP log: {e}");
    }
}

/// The journal entry of a trap taken.
fn entry(g: &Got) -> SnmpLogEntry {
    let v3 = g.version == Version::V3;
    let name = String::from_utf8_lossy(&g.principal).into_owned();
    let v1 = g.trap.v1.as_ref();
    SnmpLogEntry {
        kind: 'R',
        community: if v3 { String::new() } else { name.clone() },
        address: g.from.ip().to_string(),
        generic: v1.map_or(-1, |o| o.generic),
        specific: v1.map_or(-1, |o| o.specific),
        object: g.trap.trap_oid.to_string(),
        user: if v3 { name } else { String::new() },
        level: g.level.map(level).unwrap_or_default().into(),
        ..SnmpLogEntry::default()
    }
}

/// The exit programs, the journal, forwarding.
fn took(c: &mut Console, link: &Shared, r: &Running, fwd: &mut UdpNotifier, g: Got) {
    let req = ExitRequest::Trap(ExitTrap {
        version: version(g.version).into(),
        address: g.from.ip().to_string(),
        principal: g.principal.clone(),
        inform: g.inform,
        uptime: g.trap.uptime,
        trap_oid: g.trap.trap_oid.to_string(),
        varbinds: g.trap.objects_ber(),
    });
    let mut reg = stg::remote::RemoteRegistry::new(Rc::clone(link));
    let answer = regfac::call_exit(&mut reg, c.job(), EXIT_POINT, &req);
    for f in answer.called.iter().filter(|f| f.failed.is_some()) {
        eprintln!(
            "qsjob: QTMSNMPTRP: exit program {}/{} failed: {}",
            f.lib,
            f.pgm,
            f.failed.as_deref().unwrap_or("")
        );
    }
    if r.log {
        log_op(link, SnmpLogOp::Entry { entry: entry(&g) });
    }
    if r.forward {
        // Never back to where it came from: a trap manager that lists
        // this system would loop.
        let to: Vec<TrapTarget> = r
            .targets
            .iter()
            .filter(|t| t.addr.ip() != g.from.ip())
            .cloned()
            .collect();
        if !to.is_empty() {
            fwd.set_targets(&to);
            fwd.notify(&Notification::Forward(Box::new(g.trap)));
        }
    }
}

fn bind(ctl: &mut Option<ipc::chan::Chan>, r: &Running) -> Sockets {
    match Sockets::bind(r.bind, PORT) {
        Ok(s) => s,
        Err(e) => {
            let why = format!("QTMSNMPTRP: UDP port {PORT}: {e}");
            match ctl.as_mut() {
                Some(c) => crate::start::end(c, &why),
                None => std::process::exit(1),
            }
        }
    }
}

/// Run `QTMSNMPTRP`. Never returns.
pub fn run(mut ctl: ipc::chan::Chan, link: &Shared, start: &Start) -> ! {
    super::log_to_console();
    let forward = fwdtrp(&start.rqsdta);
    let first = match super::agent::ask(link, None) {
        Ok(Some(c)) => c,
        Ok(None) => crate::start::end(&mut ctl, "QTMSNMPTRP: no configuration"),
        Err(e) => crate::start::end(&mut ctl, &format!("QTMSNMPTRP: {e}")),
    };
    let mut r = match running(&first, forward) {
        Ok(r) => r,
        Err(e) => crate::start::end(&mut ctl, &format!("QTMSNMPTRP: {e}")),
    };
    let mut ending = ctl.try_clone().ok();
    let socks = bind(&mut ending, &r);
    let mut c = Console::new(ctl, link, start);
    c.started();
    let state = Arc::new(AgentState::new(
        Arc::new(AgentStats::new()),
        r.receiver.engine().clone(),
    ));
    let mut fwd = UdpNotifier::new(state, Vec::new());
    eprintln!(
        "qsjob: QTMSNMPTRP taking traps on {}",
        socks
            .local_addrs()
            .iter()
            .map(SocketAddr::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    );
    stg::remote::status(link, wm::job::Status::Selw, "");
    let mut polled = Instant::now();
    loop {
        if let Some((i, raw, from)) = socks.next(TURN) {
            let h = r.receiver.handle(&raw, from);
            if let Some(a) = &h.answer {
                socks.reply(i, a, from);
            }
            if let Some(why) = &h.refused {
                eprintln!("qsjob: QTMSNMPTRP: from {from}: {why}");
            }
            if let Some(g) = h.got {
                took(&mut c, link, &r, &mut fwd, g);
            }
        }
        if polled.elapsed() >= POLL {
            polled = Instant::now();
            match super::agent::ask(link, Some(r.change)) {
                Ok(Some(cfg)) => match running(&cfg, forward) {
                    // A new inform address is bound at the next start.
                    Ok(next) => r = next,
                    Err(e) => eprintln!("qsjob: QTMSNMPTRP: configuration: {e}"),
                },
                Ok(None) => {}
                Err(e) => eprintln!("qsjob: QTMSNMPTRP: configuration: {e}"),
            }
        }
        if !c.idle(Duration::ZERO) {
            break;
        }
    }
    c.ended(0);
    if let Some(e) = ending.as_mut() {
        let _ = e.send(&FromJob::Ending {
            reason: "ENDTRPMGR".into(),
        });
    }
    std::process::exit(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fwdtrp_from_the_request_data() {
        assert_eq!(fwdtrp("FWDTRP(*YES)"), Some(true));
        assert_eq!(fwdtrp("fwdtrp(*no)"), Some(false));
        assert_eq!(fwdtrp(""), None);
    }
}
