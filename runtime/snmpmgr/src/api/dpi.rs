// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `QTOSSAPI`, the DPI subagent interface (RFC 1592): QS/400's agent
//! takes no DPI subagents, so nothing can connect. Every `int` function
//! answers `snmpsa_RC_noagent` (no agent to reach), every function that
//! makes or parses a packet answers NULL (DPI's failure), and the three
//! `void` ones have nothing to act on: `debugDPI` has no trace to
//! start, `fDPIparse` and `fDPIset` no tree to free, since no function
//! here ever makes one.

use mi::Job;

use crate::consts::SNMPSA_RC_NOAGENT;
use crate::mem;

/// The `int` functions.
pub const INT: &[&str] = &[
    "connectSNMP",
    "disconnectSNMP",
    "receiveDPIpacket",
    "sendDPIpacket",
    "waitDPIpacket",
];

/// The functions returning a pointer.
pub const PTR: &[&str] = &[
    "mkDPIayt",
    "mkDPIclose",
    "mkDPIopen",
    "mkDPIregister",
    "mkDPIresponse",
    "mkDPIset",
    "mkDPItrap",
    "mkDPIunregister",
    "pDPIpacket",
];

/// The `void` functions.
pub const VOID: &[&str] = &["debugDPI", "fDPIparse", "fDPIset"];

/// An `int` function: `snmpsa_RC_noagent`.
pub fn int(_: &mut Job) -> i64 {
    i64::from(SNMPSA_RC_NOAGENT)
}

/// A pointer function: NULL.
#[must_use]
pub fn pointer(_: &mut Job) -> u128 {
    mem::raw(mi::FatPtr::null())
}

/// A `void` function.
pub fn void(_: &mut Job) -> i64 {
    0
}
