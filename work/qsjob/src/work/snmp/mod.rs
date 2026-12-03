// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `STRTCPSVR *SNMP`'s jobs (docs/SNMP.md §4), both in `QSYSWRK` as
//! `QTCP`: the agent `QTMSNMP` (UDP 161, IPv4 and IPv6) and the
//! subagent `QSNMPSA` (host resources, entities and QS400-MIB over the
//! channel `/run/qs400/snmpsa.sock`).

pub mod agent;
mod host;
pub mod subagent;

use stg::{Client, Shared};

/// `QTMSNMP`'s role.
pub const AGENT_ROLE: &str = "SNMP";
/// `QSNMPSA`'s role.
pub const SUBAGENT_ROLE: &str = "SNMPSA";

/// A system value's text, trimmed; empty when there is none.
fn sysval(link: &Shared, name: &str) -> String {
    link.borrow_mut()
        .with(|l| l.sysval(name.into()))
        .map(|v| ccsid::from_ebcdic(&v.data).trim().to_string())
        .unwrap_or_default()
}
