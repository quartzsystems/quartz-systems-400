// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The agent's logging hooks (docs/SNMP.md §7): a request the
//! configuration logs (`LOGGET`, `LOGSET`), a failed authentication and
//! a notification sent (`LOGTRP`).
//! The journal `QUSRSYS/QSNMP` and the `QSYSOPR` messages are the job's.

use std::net::SocketAddr;

use crate::msg::Version;
use crate::oid::Oid;
use crate::usm::SecurityLevel;

/// What kind of request was logged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogKind {
    /// Get, GetNext or GetBulk (`LOGGET`).
    Get,
    /// Set (`LOGSET`).
    Set,
}

/// One logged request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    /// Get or set.
    pub kind: LogKind,
    /// The message's version.
    pub version: Version,
    /// The community (v1, v2c) or the user (v3).
    pub principal: Vec<u8>,
    /// The v3 level; `None` for a community.
    pub level: Option<SecurityLevel>,
    /// Where it came from.
    pub peer: SocketAddr,
    /// The response's `error-status`.
    pub status: i32,
    /// The response's `error-index`.
    pub index: i32,
    /// The objects named.
    pub oids: Vec<Oid>,
}

/// A request that failed authentication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthFailure {
    /// The message's version.
    pub version: Version,
    /// The community or user named.
    pub principal: Vec<u8>,
    /// Where it came from.
    pub peer: SocketAddr,
    /// Why, in QS/400's words.
    pub why: &'static str,
}

/// A notification the agent sent (`TCP4016`; with `LOGTRP(*YES)` a
/// journal entry too).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrapSent {
    /// Its name (`coldStart`, `qs400MessageTrap`).
    pub name: &'static str,
    /// `snmpTrapOID.0`.
    pub trap_oid: Oid,
    /// The trap managers it went to.
    pub to: Vec<SocketAddr>,
    /// `LOGTRP(*YES)`: it is journaled.
    pub journal: bool,
}

/// Receives the agent's log events.
pub trait AgentLog: Send {
    /// A request the configuration logs.
    fn request(&mut self, entry: &LogEntry);

    /// A request that failed authentication.
    fn auth_failure(&mut self, failure: &AuthFailure) {
        let _ = failure;
    }

    /// A notification sent to at least one trap manager.
    fn trap(&mut self, sent: &TrapSent) {
        let _ = sent;
    }
}

/// Logs nothing.
#[derive(Debug, Default)]
pub struct NoLog;

impl AgentLog for NoLog {
    fn request(&mut self, _: &LogEntry) {}
}
