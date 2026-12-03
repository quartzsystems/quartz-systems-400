// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `*SNMP` (docs/SNMP.md §4): the agent `QTMSNMP` and the subagent
//! `QSNMPSA`, both in `QSYSWRK` as `QTCP` under job description
//! `QSYS/QTMSNMP`. `STRTCPSVR` starts both, `ENDTCPSVR` ends both; the
//! trap manager `QTMSNMPTRP` too when `CHGSNMPA LCLTRPMGR` says to start
//! it (its entry's `LCLTRPMGR` and `FWDTRP`);
//! `CHGSNMPA AUTOSTART` is mirrored into the server table's entry, so
//! `STRTCP` reads it as every server's. IBM answers an agent already
//! running with `TCP400B` and one not running with `TCP400C`.

use tcpcfg::model::svr::ServerAttrs;

use super::{Env, JobStart, Refusal, Request, TcpServer, check_instance};
use crate::msg;
use crate::registry::{self, ServerSpec};

/// The agent's and the subagent's job description.
pub const JOBD: &str = "QSYS/QTMSNMP";
/// The trap manager's job.
pub const TRAP_JOB: &str = "QTMSNMPTRP";
/// The trap manager's role.
pub const TRAP_ROLE: &str = "SNMPTRP";

/// The trap manager's start, when the entry's bag starts it.
#[must_use]
pub fn trap_job(attrs: &ServerAttrs) -> Option<JobStart> {
    let yes = |k: &str| attrs.get(k).is_some_and(|v| v.eq_ignore_ascii_case("*YES"));
    yes("LCLTRPMGR").then(|| JobStart {
        name: TRAP_JOB.into(),
        user: "QTCP".into(),
        subsystem: "QSYSWRK".into(),
        role: TRAP_ROLE.into(),
        rqsdta: format!("FWDTRP({})", if yes("FWDTRP") { "*YES" } else { "*NO" }),
        jobd: JOBD.into(),
        ..JobStart::default()
    })
}

/// `*SNMP`.
pub struct Snmp;

impl TcpServer for Snmp {
    fn spec(&self) -> &'static ServerSpec {
        registry::lookup("*SNMP").expect("in the registry")
    }

    /// The agent first: the subagent connects to it.
    fn jobs(&self, req: &Request, _: &ServerAttrs) -> Result<Vec<JobStart>, Refusal> {
        check_instance(self.spec(), req)?;
        Ok(self
            .spec()
            .jobs
            .iter()
            .map(|j| JobStart {
                name: j.name.to_string(),
                user: j.user.to_string(),
                subsystem: j.subsystem.to_string(),
                role: j.role.to_string(),
                jobd: JOBD.into(),
                ..JobStart::default()
            })
            .collect())
    }

    /// Running while either job is.
    fn active(&self, env: &mut dyn Env, _: &Request) -> bool {
        self.spec().jobs.iter().any(|j| env.active(j.name))
    }

    fn start(&self, env: &mut dyn Env, req: &Request) -> Result<String, Refusal> {
        let spec = self.spec();
        check_instance(spec, req)?;
        let attrs = env.attrs(spec.special);
        if req.instance == super::Instance::Autostart && !attrs.autostart {
            return Ok(String::new());
        }
        if self.active(env, req) {
            return Err(Refusal::new(
                msg::SNMP_ACTIVE,
                "The SNMP agent is already running.",
            ));
        }
        let trap = trap_job(&attrs).filter(|_| !env.active(TRAP_JOB));
        for j in self.jobs(req, &attrs)?.into_iter().chain(trap) {
            env.start_job(&j).map_err(|e| {
                Refusal::new(
                    msg::NOT_STARTED,
                    format!("{} could not be started: {e}", spec.special),
                )
            })?;
        }
        Ok(format!("{} {} server starting.", msg::STARTING, spec.name))
    }

    fn end(&self, env: &mut dyn Env, req: &Request, immediate: bool) -> Result<String, Refusal> {
        let spec = self.spec();
        check_instance(spec, req)?;
        if !self.active(env, req) {
            return Err(Refusal::new(
                msg::SNMP_NOT_ACTIVE,
                "The SNMP agent is not running or is already ending.",
            ));
        }
        if env.active(TRAP_JOB) {
            let _ = env.end_job(TRAP_JOB, immediate);
        }
        // The subagent first, so the agent does not wait on it.
        for j in spec.jobs.iter().rev() {
            if env.active(j.name) {
                env.end_job(j.name, immediate).map_err(|e| {
                    Refusal::new(
                        msg::SNMP_NOT_ACTIVE,
                        format!("{} not ended: {e}", spec.special),
                    )
                })?;
            }
        }
        Ok(format!("{} {} server ending.", msg::ENDING, spec.name))
    }
}
