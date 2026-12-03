// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `/snmp`: the agent (`QTMSNMP` and its subagent `QSNMPSA`) and the
//! trap manager (`QTMSNMPTRP`) with their jobs, and the engine;
//! `/snmp/agent/confirm?op=start|end` starts (`STRTCPSVR
//! SERVER(*SNMP)`) or ends (`ENDTCPSVR SERVER(*SNMP)`) the agent,
//! `/snmp/trpmgr/confirm?op=start|end` the trap manager (`STRTRPMGR`,
//! `ENDTRPMGR`).

use qsweb::html::esc;
use qsweb::http::Response;
use qsweb::partials::{
    Button, Cell, Col, List, Prop, PropGroup, actions, buttons, form, list_table, mono, props_table,
};
use snmp::admin::{AGENT_JOB, SUBAGENT_JOB, TRAP_JOB};
use snmp::config::check::to_hex;

use super::{GROUP, fail, need, page, snmp_tabs, view, when, yes};
use crate::env::snmp::{Server, SnmpJob, done};
use crate::routes::Rq;
use crate::routes::common::{Confirm, confirm_in, pick, strings, word};

fn state(jobs: &[&SnmpJob]) -> String {
    if jobs.is_empty() {
        word("Inactive", Some(false))
    } else if jobs.iter().all(|j| j.ending) {
        word("Ending", None)
    } else {
        word("Active", Some(true))
    }
}

/// `/snmp`.
#[allow(clippy::too_many_lines)] // the jobs, the engine and the actions
pub fn show(rq: &Rq<'_>) -> Response {
    let v = match view(rq) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let rows = [
        (
            Server::Agent,
            "agent",
            "SNMP agent",
            &[AGENT_JOB, SUBAGENT_JOB][..],
        ),
        (
            Server::TrapManager,
            "trpmgr",
            "Trap manager",
            &[TRAP_JOB][..],
        ),
    ]
    .iter()
    .map(|(_, path, text, names)| {
        let jobs: Vec<&SnmpJob> = v
            .status
            .jobs
            .iter()
            .filter(|j| names.contains(&j.name.as_str()))
            .collect();
        let base = format!("/snmp/{path}/confirm");
        let mut acts = Vec::new();
        if !jobs.iter().any(|j| !j.ending) {
            acts.push((rq.ctx.url(&format!("{base}?op=start")), "Start"));
        }
        if jobs.iter().any(|j| !j.ending) {
            acts.push((rq.ctx.url(&format!("{base}?op=end")), "End"));
        }
        vec![
            Cell::act(actions(&acts)),
            Cell::text(text),
            Cell::html(state(&jobs)),
            Cell::mono(
                &jobs
                    .iter()
                    .map(|j| j.job.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            Cell::text(&when(rq, jobs.iter().map(|j| j.since).min().unwrap_or(0))),
        ]
    })
    .collect();
    let list = List {
        cols: ["Actions", "Server", "Status", "Jobs", "Started"]
            .iter()
            .map(|l| Col::plain(l))
            .collect(),
        rows,
        empty: String::new(),
        keep: Vec::new(),
    };
    let a = &v.config.attrs;
    let versions = match a.v3.keyword() {
        "*NO" => "SNMPv1 and SNMPv2c",
        "*YES" => "SNMPv1, SNMPv2c and SNMPv3",
        _ => "SNMPv3 only",
    };
    let engine = PropGroup {
        title: Some("Engine".into()),
        rows: vec![
            Prop::new("Engine ID", mono(&to_hex(&v.status.engine_id))),
            Prop::new(
                "Engine ID source",
                esc(if a.engine_id.is_some() {
                    "Set with CHGSNMPA"
                } else {
                    "Made by the system (*SYSGEN)"
                }),
            ),
            Prop::new("Engine boots", esc(&a.engine_boots.to_string())),
            Prop::new("Versions answered", esc(versions)),
            Prop::new("Start with TCP/IP", esc(yes(a.autostart))),
            Prop::new(
                "Configured",
                esc(&format!(
                    "{} communities, {} SNMPv3 users, {} VACM rules, {} trap managers",
                    v.config.communities.len(),
                    v.config.users.len(),
                    v.config.rules.len(),
                    a.trap_managers.len()
                )),
            ),
        ],
    };
    let body = format!(
        "{}{}{}{}",
        snmp_tabs(rq, 0),
        list_table(&list),
        props_table(rq.ctx.product, &[engine], true),
        form(&rq.ctx, "", &buttons(&[Button::new("refresh", "Refresh")]))
    );
    if rq.post() {
        return rq.redirect("/snmp");
    }
    page(rq, &["Status"], "SNMP", body, "snmp", true)
}

/// Start or end the agent (`agent`) or the trap manager, confirmed.
pub fn act(rq: &Rq<'_>, agent: bool) -> Response {
    let server = if agent {
        Server::Agent
    } else {
        Server::TrapManager
    };
    let start = rq.query().str("op") == "start";
    let forward = rq.form().str("fwdtrp") == "*YES";
    let command = if start {
        server.start_command(forward)
    } else {
        server.end_command().to_string()
    };
    let cmd = command.split(' ').next().unwrap_or_default().to_string();
    let function = match (agent, start) {
        (true, true) => "Start SNMP agent",
        (true, false) => "End SNMP agent",
        (false, true) => "Start trap manager",
        (false, false) => "End trap manager",
    };
    if rq.post() {
        if rq.form().has("cancel") {
            return rq.redirect("/snmp");
        }
        if let Err(r) = need(rq, function, &cmd, "Status") {
            return r;
        }
        let s = &rq.env().snmp;
        let r = if start {
            s.start(rq.user(), server, forward)
        } else {
            s.end(rq.user(), server)
        };
        return match r {
            Ok(d) => rq.done("/snmp", done(&d)),
            Err(e) => fail(rq, &e, function, &cmd, "/snmp"),
        };
    }
    let (what, rows, sentence) = if agent {
        (
            if start {
                "Start SNMP Agent"
            } else {
                "End SNMP Agent"
            },
            vec![
                vec![mono(AGENT_JOB), esc("SNMP agent, UDP port 161")],
                vec![mono(SUBAGENT_JOB), esc("Subagent of the system's own MIBs")],
            ],
            if start {
                "The agent's jobs are submitted to QSYSWRK; they read the configuration as it is now. Press OK to start the agent, or Cancel to return."
            } else {
                "The agent's jobs end, and the trap manager with them; managers can no longer reach this system by SNMP. Press OK to end the agent, or Cancel to return."
            },
        )
    } else {
        (
            if start {
                "Start Trap Manager"
            } else {
                "End Trap Manager"
            },
            vec![vec![mono(TRAP_JOB), esc("Trap manager, UDP port 162")]],
            if start {
                "The trap manager's job is submitted to QSYSWRK and receives traps and informs sent to this system. Press OK to start it, or Cancel to return."
            } else {
                "The trap manager's job ends; traps sent to this system are no longer received. Press OK to end it, or Cancel to return."
            },
        )
    };
    let options = if start && !agent {
        format!(
            "<p>Forward the traps it receives to the trap managers: {}</p>",
            pick("fwdtrp", &strings(&["*NO", "*YES"]), "*NO")
        )
    } else {
        String::new()
    };
    confirm_in(
        rq,
        GROUP,
        &Confirm {
            what,
            crumb: &["SNMP", "Status"],
            sentence: sentence.into(),
            cols: &["Job", "Description"],
            rows,
            options,
            command,
        },
    )
}
