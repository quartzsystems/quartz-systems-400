// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The system group's data (RFC 3418): `CHGSNMPA` and TCP/IP's names.

use crate::oid::Oid;

/// SNMPv2-MIB's `system` group. `sysUpTime` is the agent's own clock
/// ([`crate::mib::modules::snmp::AgentStats`]), not part of the snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct System {
    /// `sysDescr`: `CHGSNMPA SYSD`, or QS/400's release text under `*NONE`.
    pub descr: String,
    /// `sysObjectID`.
    pub object_id: Oid,
    /// `sysContact`: `CHGSNMPA SYSCONTACT` (empty under `*NONE`).
    pub contact: String,
    /// `sysName`: the TCP/IP host and domain name.
    pub name: String,
    /// `sysLocation`: `CHGSNMPA SYSLOC` (empty under `*NONE`).
    pub location: String,
    /// `sysServices`: the layers served, as RFC 3418 sums them.
    pub services: i32,
    /// `snmpEnableAuthenTraps`: `CHGSNMPA SNDAUTTRP`.
    pub auth_traps: bool,
}
