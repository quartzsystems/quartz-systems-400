// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The sample system's SNMP agent: `snmp::admin::MemAdmin` over a
//! configuration with the shipped `public` community and one of the
//! network team's, two `SNMPv3` users, one VACM rule and one trap manager,
//! the agent and its subagent running, the trap manager not.

use snmp::admin::{AGENT_JOB, MemAdmin, SUBAGENT_JOB, SnmpJob};
use snmp::config::attrs::{Contact, Description, TrapKind, TrapManager, V3Mode};
use snmp::config::community::{ComAccess, Manager};
use snmp::config::rule::{Object, RuleAccess, Views};
use snmp::config::user::{PrivProtocol, SealedKeys};
use snmp::config::{Access, Community, Config, Inherit, Rule, User};

use super::{has_special, now};

/// The sample agent.
#[must_use]
pub fn sample() -> MemAdmin {
    let mut cfg = Config::default();
    let a = &mut cfg.attrs;
    a.sysd = Description::SysGen;
    a.contact = Contact::Text("Network team, extension 4410".into());
    a.location = Contact::Text("Building 2, machine room".into());
    a.autostart = true;
    a.v3 = V3Mode::Yes;
    a.trap_managers = vec![TrapManager {
        address: "10.1.20.5".into(),
        mask: "255.255.255.255".into(),
        name: "netops".into(),
        ascii: true,
        kind: TrapKind::TrapV1,
    }];
    cfg.communities.push(Community {
        managers: vec![Manager {
            address: "10.1.20.0".into(),
            mask: "255.255.255.0".into(),
        }],
        access: ComAccess::Own(Access::Write),
        log_set: Inherit::Yes,
        ..Community::new("netops", true)
    });
    let marks = |privacy: bool| SealedKeys {
        auth: vec![1],
        privacy: if privacy { vec![1] } else { Vec::new() },
        ..SealedKeys::default()
    };
    cfg.users.push(User {
        keys: marks(true),
        ..User::new("monitor")
    });
    cfg.users.push(User {
        privacy: PrivProtocol::None,
        keys: marks(false),
        ..User::new("probe")
    });
    cfg.rules.push(Rule {
        access: RuleAccess::Include,
        views: Views {
            read: true,
            write: false,
            notify: true,
        },
        objects: vec![
            Object::Special("*SYSTEM".into()),
            Object::Special("*HOSTRSC".into()),
        ],
        users: vec!["probe".into()],
        ..Rule::new("READSYS")
    });
    let t = now() - 3600;
    let job = |name: &str, number: u32| SnmpJob {
        name: name.into(),
        job: format!("{number:06}/QTCP/{name}"),
        since: t,
        ending: false,
    };
    MemAdmin::new(
        cfg,
        vec![
            0x80, 0x00, 0x09, 0x67, 0x03, 0x52, 0x54, 0x00, 0x12, 0x34, 0x56,
        ],
        vec![job(AGENT_JOB, 412_207), job(SUBAGENT_JOB, 412_208)],
        Box::new(has_special),
        now(),
    )
}
