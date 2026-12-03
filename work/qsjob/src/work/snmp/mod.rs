// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `STRTCPSVR *SNMP`'s jobs (docs/SNMP.md §4), in `QSYSWRK` as `QTCP`:
//! the agent `QTMSNMP` (UDP 161, IPv4 and IPv6), the subagent
//! `QSNMPSA` (host resources, entities and QS400-MIB over the channel
//! `/run/qs400/snmpsa.sock`) and the trap manager `QTMSNMPTRP` (UDP
//! 162; `STRTRPMGR`, `CHGSNMPA LCLTRPMGR`).

pub mod agent;
mod host;
pub mod subagent;
pub mod trapmgr;

use stg::{Client, Shared};

/// `QTMSNMP`'s role.
pub const AGENT_ROLE: &str = "SNMP";
/// `QSNMPSA`'s role.
pub const SUBAGENT_ROLE: &str = "SNMPSA";
/// `QTMSNMPTRP`'s role.
pub const TRAP_ROLE: &str = servers::framework::snmp::TRAP_ROLE;

/// The configuration as the service answers it (1580).
pub(crate) struct Config {
    /// The change counter.
    pub change: u64,
    /// The engine ID in effect.
    pub engine_id: Vec<u8>,
    /// The configuration.
    pub cfg: snmp::config::Config,
    /// The users' keys.
    pub keys: Vec<snmp::agent::model::UserKeys>,
}

/// The `snmp` crate's warnings (a subagent not registered, a subtree not
/// forwarded, the channel failing) to standard error: the serial console.
pub(crate) fn log_to_console() {
    use tracing_subscriber::filter::{LevelFilter, Targets};
    use tracing_subscriber::prelude::*;
    let layer = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .without_time();
    let only = Targets::new().with_target("snmp", LevelFilter::WARN);
    let _ = tracing_subscriber::registry()
        .with(layer)
        .with(only)
        .try_init();
}

/// A system value's text, trimmed; empty when there is none.
fn sysval(link: &Shared, name: &str) -> String {
    link.borrow_mut()
        .with(|l| l.sysval(name.into()))
        .map(|v| ccsid::from_ebcdic(&v.data).trim().to_string())
        .unwrap_or_default()
}
