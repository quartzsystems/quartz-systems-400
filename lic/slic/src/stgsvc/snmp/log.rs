// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `snmp_log` (1583, docs/SNMP.md §7): the SNMP log in journal
//! `QUSRSYS/QSNMP` (made at its first entry), the agent's and the trap
//! manager's operator messages, and the operator messages
//! `msgtrap.conf` names, kept here for the agent to send as
//! `qs400MessageTrap`.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use osobjects::snmp::log::{self as slog, LogFields, LogType};
use qsname::Name;
use snmp::agent::trap::msgtrap::{self, MsgTraps};
use stg::JobInfo;
use stg::snmp::{SnmpLogEntry, SnmpLogOp, SnmpLogReply, SnmpOperatorMsg};
use store::obj::ObjectId;
use store::txn::Txn;

use crate::ipl::system::{System, now_unix};

/// The operator messages kept for the agent.
const KEPT: usize = 256;
/// How long `msgtrap.conf` is read once for.
const REREAD: Duration = Duration::from_secs(10);
/// The messages the SNMP jobs send are not traps again.
const OWN: &[&str] = &["TCP4015", "TCP4016", "TCP4018"];

struct Traps {
    read: Option<Instant>,
    names: MsgTraps,
    next: u64,
    kept: VecDeque<(u64, SnmpOperatorMsg)>,
}

static TRAPS: Mutex<Traps> = Mutex::new(Traps {
    read: None,
    names: MsgTraps::EMPTY,
    next: 1,
    kept: VecDeque::new(),
});

/// The operator messages the log jobs may send.
fn severity(msgid: &str) -> Option<u8> {
    match msgid {
        "TCP4015" | "TCP4016" => Some(0),
        "TCP4018" => Some(50),
        _ => None,
    }
}

/// `snmp_log`.
///
/// # Errors
/// `CPF2189` to any job but the agent and the trap manager; a store
/// error with `TCP4001`.
pub fn request(system: &mut System, job: &JobInfo, op: SnmpLogOp) -> Result<SnmpLogReply, String> {
    super::is_snmp_job(job, true)?;
    match op {
        SnmpLogOp::Entry { entry } => {
            write(system, job, &entry)?;
            Ok(SnmpLogReply::Done)
        }
        SnmpLogOp::Operator { msgid, values } => {
            operator(system, job, &msgid, &values)?;
            Ok(SnmpLogReply::Done)
        }
        SnmpLogOp::Messages { after } => Ok(messages(after)),
    }
}

fn fields(e: &SnmpLogEntry) -> LogFields {
    LogFields {
        kind: match e.kind {
            'S' => LogType::Set,
            'T' => LogType::TrapSent,
            'R' => LogType::TrapReceived,
            'A' => LogType::AuthFailure,
            _ => LogType::Get,
        },
        community: e.community.clone(),
        address: e.address.parse().ok(),
        error_status: e.error_status,
        error_index: e.error_index,
        generic: (e.generic >= 0).then_some(e.generic),
        specific: (e.specific >= 0).then_some(e.specific),
        object: e.object.clone(),
        user: e.user.clone(),
        level: e.level.clone(),
        msg_error: e.msg_error.clone(),
        engine_id: e.engine_id.clone(),
    }
}

/// `QUSRSYS/QSNMP`, made with its first receiver when missing.
fn journal(
    txn: &mut Txn<'_>,
    qsys: ObjectId,
    texts: &(String, String),
) -> Result<ObjectId, String> {
    let lib = osobjects::snmp::config_library(txn, qsys)?;
    let name = Name::parse(slog::JOURNAL).map_err(|e| e.to_string())?;
    let l = store::obj::library::Library::load(txn, lib).map_err(|e| e.to_string())?;
    if let Some(id) = l.lookup(txn, jrn::JRN, name).map_err(|e| e.to_string())? {
        return Ok(id);
    }
    let now = now_unix();
    let rn = Name::parse(slog::FIRST_RECEIVER).map_err(|e| e.to_string())?;
    let rcv = jrn::rcv::crtjrnrcv(
        txn,
        lib,
        rn,
        &jrn::rcv::CrtJrnRcvOpts {
            text: texts.1.clone(),
            owner: "QTCP".into(),
            now,
            ..jrn::rcv::CrtJrnRcvOpts::default()
        },
    )
    .map_err(|e| e.to_string())?;
    jrn::journal::crtjrn(
        txn,
        lib,
        name,
        rcv,
        &jrn::CrtJrnOpts {
            text: texts.0.clone(),
            mngrcv_system: true,
            owner: "QTCP".into(),
            now,
            ..jrn::CrtJrnOpts::default()
        },
    )
    .map_err(|e| e.to_string())
}

fn write(system: &mut System, job: &JobInfo, e: &SnmpLogEntry) -> Result<(), String> {
    let data = slog::entry_data(&fields(e))?;
    let texts = (
        crate::stgsvc::msgs::text(system, "TCP4070", &[]),
        crate::stgsvc::msgs::text(system, "TCP4071", &[]),
    );
    let who = jrn::JobInfo {
        name: job.name.trim().to_string(),
        user: job.user.trim().to_string(),
        number: job.number,
    };
    super::with_store(system, |txn, qsys| {
        let id = journal(txn, qsys, &texts)?;
        let mut j = jrn::Journal::load(txn, id).map_err(|e| e.to_string())?;
        j.append(
            txn,
            jrn::Draft {
                code: slog::CODE,
                kind: slog::KIND,
                flags: 0,
                job: who,
                program: "QTOSMAIN".into(),
                object: None,
                count: 0,
                commit_cycle: 0,
                data,
                time: None,
            },
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    })
    .map_err(|e| format!("{} {e}", super::CONFIG_FAILED))
}

fn operator(
    system: &mut System,
    job: &JobInfo,
    msgid: &str,
    values: &[String],
) -> Result<(), String> {
    let severity = severity(msgid).ok_or_else(|| format!("CPF2419 {msgid}"))?;
    let vals: Vec<&str> = values.iter().map(String::as_str).collect();
    let data = crate::cpp::snmpcmd::message_data(msgid, &vals);
    let text = crate::cpp::certcmd::text(msgid, &data);
    let m = wm::obj::msgq::QMsg {
        msgid: msgid.into(),
        msgf: ("QTCPMSG".into(), "QSYS".into()),
        severity,
        text,
        data,
        job: (job.name.trim().into(), job.user.trim().into(), job.number),
        from_pgm: "QTOSMAIN".into(),
        ..wm::obj::msgq::QMsg::default()
    };
    crate::stgsvc::msgs::send(system, "QSYS", "QSYSOPR", m).map(|_| ())
}

fn messages(after: u64) -> SnmpLogReply {
    let t = TRAPS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let messages: Vec<SnmpOperatorMsg> = t
        .kept
        .iter()
        .filter(|(n, _)| *n > after)
        .map(|(_, m)| m.clone())
        .collect();
    SnmpLogReply::Messages {
        next: t.next - 1,
        messages,
    }
}

/// A message sent to `QSYSOPR`: kept for the agent when `msgtrap.conf`
/// names it. `job` is the sender's name.
pub fn message_sent(system: &mut System, job: &str, msgid: &str, severity: u8, text: &str) {
    if msgid.trim().is_empty()
        || OWN.contains(&msgid)
        || job.trim().to_ascii_uppercase().starts_with("QTMSNMP")
    {
        return;
    }
    let stale = TRAPS
        .lock()
        .map_or(true, |t| t.read.is_none_or(|r| r.elapsed() >= REREAD));
    if stale {
        let read = crate::stgsvc::certs::as_system(system, |c| {
            crate::stgsvc::certs::read_file(c, msgtrap::PATH)
        });
        let traps = match read {
            Ok(Some(bytes)) => {
                let (t, bad) = MsgTraps::parse(&String::from_utf8_lossy(&bytes));
                for b in bad {
                    eprintln!(
                        "qsstg: {}: line {} not used: {}",
                        msgtrap::PATH,
                        b.line,
                        b.text
                    );
                }
                t
            }
            Ok(None) => MsgTraps::default(),
            Err(e) => {
                eprintln!("qsstg: {}: {e}", msgtrap::PATH);
                MsgTraps::default()
            }
        };
        if let Ok(mut t) = TRAPS.lock() {
            t.names = traps;
            t.read = Some(Instant::now());
        }
    }
    let mut t = TRAPS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !t.names.matches(msgid) {
        return;
    }
    let n = t.next;
    t.next += 1;
    t.kept.push_back((
        n,
        SnmpOperatorMsg {
            id: msgid.trim().to_string(),
            severity: i32::from(severity),
            text: text.to_string(),
        },
    ));
    while t.kept.len() > KEPT {
        t.kept.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_map_to_the_log_fields() {
        let f = fields(&SnmpLogEntry {
            kind: 'R',
            address: "192.0.2.1".into(),
            generic: 6,
            specific: -1,
            ..SnmpLogEntry::default()
        });
        assert_eq!(f.kind, LogType::TrapReceived);
        assert_eq!(f.generic, Some(6));
        assert_eq!(f.specific, None);
        assert!(f.address.is_some());
        assert_eq!(severity("TCP4018"), Some(50));
        assert_eq!(severity("CPF9898"), None);
    }
}
