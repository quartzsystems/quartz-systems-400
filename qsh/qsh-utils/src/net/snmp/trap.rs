// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `snmptrap`: a notification to a manager (port 162 by default).
//!
//! - `-v 1`: `agent enterprise agent-addr generic specific uptime [OID
//!   TYPE VALUE]...`; an empty enterprise is QS/400's `sysObjectID`, an
//!   empty agent address the address the trap leaves from.
//! - `-v 2c` and `-v 3`: `agent uptime trap-OID [OID TYPE VALUE]...`,
//!   sent with `sysUpTime.0` and `snmpTrapOID.0` first; `-Ci` sends an
//!   inform and waits for the manager's answer.
//!
//! An empty uptime is 0. A v3 trap comes from the engine `-e` names
//! (the manager's user is set up for it): its boots are 1 and its time
//! the seconds of the clock, so that each trap is later than the last.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};

use qsh::sys::UtilCtx;
use snmp::Oid;
use snmp::client::{Client, Security};
use snmp::msg::Version;
use snmp::pdu::TrapV1;
use snmp::usm::EngineState;
use snmp::value::{Value, VarBind};

use super::{Tool, agent, oid, session, values};

const USAGE: &str = "\
usage: snmptrap -v 1 [options] agent enterprise agent-addr generic specific uptime
                [OID TYPE VALUE]...
       snmptrap -v 2c|3 [options] agent uptime trap-OID [OID TYPE VALUE]...
  -Ci  send an inform (2c and 3) and wait for the answer
  -e engine ID  the sending engine of a v3 trap (needed)
  empty uptime: 0; empty enterprise: QS/400's sysObjectID
  options as snmpget's (snmpget -h)
";

const SYS_UPTIME: &[u32] = &[1, 3, 6, 1, 2, 1, 1, 3, 0];
const TRAP_OID: &[u32] = &[1, 3, 6, 1, 6, 3, 1, 1, 4, 1, 0];

/// Run `snmptrap`.
pub fn run(cx: &mut UtilCtx<'_>) -> i32 {
    let t = Tool {
        cx,
        name: "snmptrap",
        usage: USAGE,
    };
    let l = match t.start() {
        Ok(l) => l,
        Err(e) => return e,
    };
    let mut s = match session(&l) {
        Ok(s) => s,
        Err(e) => return t.bad_usage(&e),
    };
    let inform = match l.app().as_str() {
        "" => false,
        "i" => true,
        a => return t.bad_usage(&format!("-C{a}: snmptrap takes -Ci only.")),
    };
    let Some(a) = l.operands.first().cloned() else {
        return t.bad_usage("No manager was given.");
    };
    let peer = match agent(&a, 162) {
        Ok(p) => p,
        Err(e) => return t.fail(&e),
    };
    let v1 = s.version() == Version::V1;
    if v1 && inform {
        return t.fail("Informs are not in version 1; give -v 2c or -v 3.");
    }
    let usm = matches!(s.security, Security::Usm { .. });
    if usm && !inform {
        let Some(id) = s.engine.take() else {
            return t.fail("A v3 trap needs the sending engine's ID (-e).");
        };
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u32::try_from(d.as_secs() & 0x7fff_ffff).unwrap_or(0));
        s.options.local_engine = Some(EngineState { id, boots: 1, time });
    }
    let ops = &l.operands[1..];
    let mut c = match s.client(peer) {
        Ok(c) => c,
        Err(e) => return t.client_error(&a, &e),
    };
    let sent = if v1 {
        match trap_v1(ops, peer.ip()) {
            Ok(tr) => c.trap_v1(tr),
            Err(e) => return t.bad_usage(&e),
        }
    } else {
        let binds = match binds_v2(ops) {
            Ok(b) => b,
            Err(e) => return t.bad_usage(&e),
        };
        if inform {
            send_inform(&mut c, binds)
        } else {
            c.trap(binds)
        }
    };
    match sent {
        Ok(()) => 0,
        Err(e) => t.client_error(&a, &e),
    }
}

fn send_inform(c: &mut Client, binds: Vec<VarBind>) -> Result<(), snmp::client::ClientError> {
    c.inform(binds).map(|_| ())
}

fn uptime(s: &str) -> Result<u32, String> {
    if s.is_empty() {
        return Ok(0);
    }
    s.parse()
        .map_err(|_| format!("{s}: not a valid uptime (hundredths of a second)."))
}

fn trap_v1(ops: &[String], peer: IpAddr) -> Result<TrapV1, String> {
    if ops.len() < 5 {
        return Err("A v1 trap needs enterprise, agent-addr, generic, specific and uptime.".into());
    }
    let enterprise = if ops[0].is_empty() {
        Oid::from_slice(snmp::mib::AGENT_OID)
    } else {
        oid(&ops[0])?
    };
    let agent_addr = if ops[1].is_empty() {
        local_v4(peer)
    } else {
        ops[1]
            .parse::<Ipv4Addr>()
            .map_err(|_| format!("{}: not a valid IPv4 agent address.", ops[1]))?
    };
    let generic: i32 = ops[2]
        .parse()
        .ok()
        .filter(|g| (0..=6).contains(g))
        .ok_or_else(|| format!("{}: the generic trap is 0 to 6.", ops[2]))?;
    let specific: i32 = ops[3]
        .parse()
        .map_err(|_| format!("{}: not a valid specific trap.", ops[3]))?;
    Ok(TrapV1 {
        enterprise,
        agent_addr: agent_addr.octets(),
        generic,
        specific,
        time_stamp: uptime(&ops[4])?,
        varbinds: values::triples(&ops[5..])?,
    })
}

/// The address a datagram to `peer` leaves from (IPv4), else 0.0.0.0.
fn local_v4(peer: IpAddr) -> Ipv4Addr {
    let IpAddr::V4(p) = peer else {
        return Ipv4Addr::UNSPECIFIED;
    };
    UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|s| {
            s.connect((p, 162))?;
            s.local_addr()
        })
        .ok()
        .and_then(|a| match a.ip() {
            IpAddr::V4(v) if !v.is_unspecified() => Some(v),
            _ => None,
        })
        .unwrap_or(Ipv4Addr::UNSPECIFIED)
}

fn binds_v2(ops: &[String]) -> Result<Vec<VarBind>, String> {
    if ops.len() < 2 {
        return Err("A trap needs an uptime and a trap OID.".into());
    }
    let mut v = vec![
        VarBind::new(
            Oid::from_slice(SYS_UPTIME),
            Value::TimeTicks(uptime(&ops[0])?),
        ),
        VarBind::new(Oid::from_slice(TRAP_OID), Value::ObjectId(oid(&ops[1])?)),
    ];
    v.extend(values::triples(&ops[2..])?);
    Ok(v)
}
