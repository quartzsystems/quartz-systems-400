// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `STRTRPMGR` and `ENDTRPMGR` (docs/SNMP.md §6.4): the trap manager
//! `QTMSNMPTRP` started and ended by this job, as `STRTCPSVR` starts a
//! server's jobs. IBM's messages for the two are not known; the servers'
//! own (`TCP1A07` to `TCP1A0A`) are given.

use cmd::Resolved;
use mi::Job;
use servers::{Env, JobStart};

use super::tcpsvr::JobEnv;
use super::{Fail, parms_of};
use crate::console::host::Host;

use servers::framework::snmp::TRAP_JOB as JOB;

/// The trap manager's start: its job, `FWDTRP` in the request data.
fn job_start(forward: bool) -> JobStart {
    let a = tcpcfg::model::svr::ServerAttrs {
        server: "*SNMP".into(),
        autostart: false,
        bag: vec![
            ("LCLTRPMGR".into(), "*YES".into()),
            ("FWDTRP".into(), if forward { "*YES" } else { "*NO" }.into()),
        ],
    };
    servers::framework::snmp::trap_job(&a).expect("started")
}

fn strtrpmgr(job: &mut Job, host: &Host, r: &Resolved) -> Result<String, Fail> {
    let forward = parms_of(r).name("FWDTRP") == "*YES";
    let mut env = JobEnv::new(job, host);
    if env.active(JOB) {
        return Err(Fail::new(
            servers::msg::ALREADY,
            "The SNMP trap manager is already running.",
        ));
    }
    env.start_job(&job_start(forward)).map_err(|e| {
        Fail::new(
            servers::msg::NOT_STARTED,
            format!("The SNMP trap manager could not be started: {e}"),
        )
    })?;
    Ok(format!(
        "{} The SNMP trap manager is starting.\n",
        servers::msg::STARTING
    ))
}

fn endtrpmgr(job: &mut Job, host: &Host) -> Result<String, Fail> {
    let mut env = JobEnv::new(job, host);
    if !env.active(JOB) {
        return Err(Fail::new(
            servers::msg::NOT_ACTIVE,
            "The SNMP trap manager is not running.",
        ));
    }
    env.end_job(JOB, false).map_err(|e| {
        Fail::new(
            servers::msg::NOT_ACTIVE,
            format!("The SNMP trap manager was not ended: {e}"),
        )
    })?;
    Ok(format!(
        "{} The SNMP trap manager is ending.\n",
        servers::msg::ENDING
    ))
}

/// The trap manager's commands; `None` for another command.
pub fn run(job: &mut Job, host: &Host, r: &Resolved) -> Option<Result<String, Fail>> {
    Some(match r.name.as_str() {
        "STRTRPMGR" => strtrpmgr(job, host, r),
        "ENDTRPMGR" => endtrpmgr(job, host),
        _ => return None,
    })
}
