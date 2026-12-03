// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `snmp_admin` (1585, docs/SNMP.md section 8): Navigator's and QAP's
//! reads and changes of the SNMP configuration, as the job's current
//! user. A change is the configuration command itself, run here through
//! the analyzer to its processing program (`cpp/snmpcmd.rs`), so its
//! checks, messages and authority (`*IOSYSCFG`) are the command's. A
//! start submits `STRTCPSVR SERVER(*SNMP)` or `STRTRPMGR` as the user,
//! as the directory server's administration starts an instance; an end
//! ends the jobs as `ENDTCPSVR` and `ENDTRPMGR` do.

use sec::profile::SpecialAuth;
use snmp::admin::{
    AGENT_JOB, AdminError, Done, ErrorKind, Note, SUBAGENT_JOB, Server, SnmpJob, Status, TRAP_JOB,
};
use snmp::config::record;
use stg::proto::{CmdMsg, CmdReply};
use stg::snmpadmin::{SnmpAdminOp, SnmpAdminReply};

use super::{AGENT_USER, engine_id, load};
use crate::ipl::system::System;

/// The batch job a start is submitted as.
const START_JOB: &str = "QTMSNMPSTR";
/// Its job description, job queue (always served: `QSYSWRK`'s) and
/// routing data (a batch command).
const START_JOBD: &str = "QGPL/QDFTJOBD";
const START_JOBQ: &str = "QSYS/QSYSNOMAX";
const START_RTGDTA: &str = "QCMDB";

/// Message `id`'s text with `data`, from `QTCPMSG`, else `QCPFMSG`.
fn text(id: &str, data: &[u8]) -> String {
    use msgf::MsgLookup as _;
    thread_local! {
        static B: std::cell::RefCell<msgf::BuiltinMsgs> =
            std::cell::RefCell::new(msgf::BuiltinMsgs::new());
    }
    B.with(|b| {
        let mut b = b.borrow_mut();
        ["QTCPMSG", "QCPFMSG"]
            .iter()
            .find_map(|f| b.describe(id, f, "QSYS"))
            .map_or_else(|| wm::rec::text_of(data), |d| d.format(data))
    })
}

fn note(m: &CmdMsg) -> Note {
    Note {
        msgid: m.msgid.clone(),
        data: m.data.clone(),
        text: text(&m.msgid, &m.data),
    }
}

/// `id` with values laid out as `QTCPMSG` declares them.
fn plain(id: &str, values: &[&str]) -> Note {
    let data = crate::cpp::snmpcmd::message_data(id, values);
    let data = if data.is_empty() && !values.is_empty() {
        // A message `snmpcmd` does not lay out: one 10-byte value, in
        // EBCDIC as every message's data.
        ifscmd::Msg::new(id).chars(values[0], 10).data
    } else {
        data
    };
    Note {
        msgid: id.into(),
        text: text(id, &data),
        data,
    }
}

fn refused(id: &str, values: &[&str]) -> AdminError {
    AdminError {
        kind: AdminError::kind_of(id),
        note: plain(id, values),
    }
}

/// The user commands' escapes, which say only that the command failed:
/// the diagnostic before says why.
const ONLY_FAILED: &[&str] = &["TCP4027", "TCP4028", "TCP4029", "CPF0006"];

/// A command's reply as the interface answers it.
fn outcome(r: &CmdReply) -> Result<Done, AdminError> {
    match &r.escape {
        None => Ok(Done {
            notes: r.messages.iter().map(note).collect(),
        }),
        Some(e) => {
            let why = if ONLY_FAILED.contains(&e.msgid.as_str()) {
                r.messages
                    .iter()
                    .rev()
                    .find(|m| m.msgid != e.msgid)
                    .unwrap_or(e)
            } else {
                e
            };
            Err(AdminError {
                kind: AdminError::kind_of(&why.msgid),
                note: note(why),
            })
        }
    }
}

/// `CPF222E` unless the user has `*IOSYSCFG`.
fn need() -> Result<(), AdminError> {
    match crate::stgsvc::security::actor() {
        Some(p) if !p.has(SpecialAuth::IOSYSCFG) => Err(refused("CPF222E", &["*IOSYSCFG"])),
        _ => Ok(()),
    }
}

/// The agent's active jobs.
fn jobs(system: &System) -> Vec<SnmpJob> {
    system
        .jobs
        .all()
        .into_iter()
        .filter(|j| {
            j.user.trim().eq_ignore_ascii_case(AGENT_USER)
                && [AGENT_JOB, SUBAGENT_JOB, TRAP_JOB]
                    .iter()
                    .any(|n| j.name.trim().eq_ignore_ascii_case(n))
        })
        .map(|j| SnmpJob {
            name: j.name.trim().to_string(),
            job: j.qualified(),
            since: j.started,
            ending: system.end_requests.contains_key(&j.number),
        })
        .collect()
}

fn read(system: &mut System) -> Result<SnmpAdminReply, AdminError> {
    need()?;
    let failed = |e: String| {
        // The reason in the service's log; the message is the command's.
        eprintln!("qsstg: SNMP administration: {e}");
        refused(super::CONFIG_FAILED, &[])
    };
    let mut cfg = load(system).map_err(failed)?;
    for u in &mut cfg.users {
        u.keys = snmp::config::user::SealedKeys::default();
    }
    let records = record::encode(&cfg).map_err(|e| failed(e.to_string()))?;
    let status = Status {
        jobs: jobs(system),
        engine_id: engine_id(system, &cfg),
    };
    Ok(SnmpAdminReply::View { records, status })
}

/// Submit `cmd` as the user.
fn submit(system: &mut System, cmd: String) -> Result<(), AdminError> {
    let me = system.current_job;
    let user = crate::stgsvc::security::actor().map_or_else(|| "QSYS".into(), |p| p.user);
    let r = wm::obj::jobq::SbmJob {
        cmd,
        job: START_JOB.into(),
        jobd: START_JOBD.into(),
        jobq: START_JOBQ.into(),
        rtgdta: START_RTGDTA.into(),
        user,
        msgq: "*NONE".into(),
        inllibl: Some(Vec::new()),
        curlib: "*CRTDFT".into(),
        ..wm::obj::jobq::SbmJob::default()
    };
    crate::stgsvc::jobqs::sbmjob(system, me, &r)
        .map(|_| ())
        .map_err(|e| coded(&e))
}

/// The service's `MSGID text` form of an error.
fn coded(e: &str) -> AdminError {
    let t = e.trim();
    match t.split_once(' ') {
        Some((id, rest)) if id.len() == 7 && id.chars().all(|c| c.is_ascii_alphanumeric()) => {
            AdminError::new(AdminError::kind_of(id), id, rest)
        }
        _ => AdminError::new(ErrorKind::Failed, "CPF9898", t),
    }
}

fn start(system: &mut System, server: Server, forward: bool) -> Result<Done, AdminError> {
    need()?;
    let st = jobs(system);
    let active = |n: &str| st.iter().any(|j| j.name == n);
    let what = match server {
        Server::Agent if active(AGENT_JOB) || active(SUBAGENT_JOB) => {
            return Err(refused("TCP400B", &[]));
        }
        Server::TrapManager if active(TRAP_JOB) => return Err(refused("TCP1A08", &[TRAP_JOB])),
        Server::Agent => "*SNMP",
        Server::TrapManager => TRAP_JOB,
    };
    submit(system, server.start_command(forward))?;
    Ok(Done {
        notes: vec![plain("TCP1A07", &[what])],
    })
}

fn end(system: &mut System, server: Server) -> Result<Done, AdminError> {
    need()?;
    let st = jobs(system);
    let live = |n: &str| st.iter().find(|j| j.name == n && !j.ending);
    let (names, what): (&[&str], &str) = match server {
        Server::Agent => {
            if live(AGENT_JOB).is_none() && live(SUBAGENT_JOB).is_none() {
                return Err(refused("TCP400C", &[]));
            }
            // As ENDTCPSVR: the trap manager, the subagent, the agent.
            (&[TRAP_JOB, SUBAGENT_JOB, AGENT_JOB], "*SNMP")
        }
        Server::TrapManager => {
            if live(TRAP_JOB).is_none() {
                return Err(refused("TCP1A09", &[TRAP_JOB]));
            }
            (&[TRAP_JOB], TRAP_JOB)
        }
    };
    let me = system.current_job;
    for n in names {
        if let Some(j) = live(n) {
            crate::stgsvc::jobqs::endjob(system, me, &j.job, false).map_err(|e| coded(&e))?;
        }
    }
    Ok(Done {
        notes: vec![plain("TCP1A0A", &[what])],
    })
}

/// Answer `op`.
pub fn request(system: &mut System, op: SnmpAdminOp) -> SnmpAdminReply {
    let r = match op {
        SnmpAdminOp::Read => read(system),
        SnmpAdminOp::Run { command } => outcome(&crate::cpp::run_cl(system, &command.text()))
            .map(|done| SnmpAdminReply::Done { done }),
        SnmpAdminOp::Start { server, forward } => {
            start(system, server, forward).map(|done| SnmpAdminReply::Done { done })
        }
        SnmpAdminOp::End { server } => {
            end(system, server).map(|done| SnmpAdminReply::Done { done })
        }
    };
    r.unwrap_or_else(|error| SnmpAdminReply::Refused { error })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(id: &str, kind: u8) -> CmdMsg {
        CmdMsg {
            msgid: id.into(),
            kind,
            data: Vec::new(),
        }
    }

    #[test]
    fn a_failed_user_command_says_why() {
        let r = CmdReply {
            messages: vec![m("TCP401A", 2)],
            escape: Some(m("TCP4027", 4)),
            ..CmdReply::default()
        };
        let e = outcome(&r).unwrap_err();
        assert_eq!(e.note.msgid, "TCP401A");
        assert_eq!(e.kind, ErrorKind::Invalid);
        let r = CmdReply {
            escape: Some(m("TCP4008", 4)),
            ..CmdReply::default()
        };
        assert_eq!(outcome(&r).unwrap_err().kind, ErrorKind::Exists);
        let r = CmdReply {
            messages: vec![m("TCP4024", 0), m("TCP401D", 1)],
            ..CmdReply::default()
        };
        assert_eq!(outcome(&r).unwrap().notes.len(), 2);
    }

    #[test]
    fn texts_come_from_both_files() {
        assert_eq!(plain("TCP1A07", &["*SNMP"]).text, "*SNMP server starting.");
        assert_eq!(
            plain("CPF222E", &["*IOSYSCFG"]).text,
            "Special authority *IOSYSCFG is needed for this."
        );
        assert_eq!(coded("CPF1321 job not found").note.msgid, "CPF1321");
    }
}
