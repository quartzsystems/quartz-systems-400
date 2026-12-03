// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The functions, each as `fn(&mut Job, args...)` with the arguments as
//! C passes them (an `int` as `i64`, a pointer as the fat pointer's
//! `u128`); [`crate::abi`] gives each its `sysv64` entry.
//!
//! [`args`] checks what every function takes (host, time-out,
//! community); [`pdu`] reads the program's bindings and writes the
//! answer back; [`v1`] is `snmpGet`, `snmpGetnext` and `snmpSet`, [`v3`]
//! the `_v3` functions; [`dpi`] the refused `QTOSSAPI`.

pub mod args;
pub mod dpi;
pub mod pdu;
pub mod v1;
pub mod v3;

use mi::Job;
use snmp::client::ClientError;
use snmp::usm::UsmError;

use crate::consts::*;
use crate::state::{self, State};

/// Runs `f` over the job's state.
pub fn with<T>(j: &mut Job, f: impl FnOnce(&mut State, &mut Job) -> T) -> T {
    let st = state::of(j);
    let mut s = st.borrow_mut();
    f(&mut s, j)
}

/// An `int` result.
#[must_use]
pub fn ret(code: i32) -> i64 {
    i64::from(code)
}

/// `snmpUnknownContexts`, the Report of a context the agent does not
/// have (RFC 3413).
const UNKNOWN_CONTEXTS: &[u32] = &[1, 3, 6, 1, 6, 3, 12, 1, 5];

/// The return code of a client error.
#[must_use]
pub fn client_rc(e: &ClientError) -> i32 {
    tracing::debug!(error = %e, "snmp manager request failed");
    match e {
        ClientError::Io(_) => API_RC_SOCKET_ERROR,
        // An agent that drops a request it cannot authenticate looks the
        // same; IBM documents a time-out for both.
        ClientError::Timeout
        | ClientError::Usm(
            UsmError::NotInTimeWindow
            | UsmError::UnknownUserName
            | UsmError::WrongDigest
            | UsmError::DecryptionError,
        ) => API_RC_TIMEOUT,
        ClientError::Request(_) => API_RC_ENCODE_ERROR,
        ClientError::Usm(UsmError::UnsupportedSecLevel) => API_RC_USM_UNSUPPORTED_SECLEVEL,
        ClientError::Usm(UsmError::UnknownEngineId) => API_RC_INVALID_AUTH_CB,
        ClientError::Report(oid) if oid.arcs().starts_with(UNKNOWN_CONTEXTS) => {
            API_RC_UNKNOWN_CONTEXT
        }
        _ => API_RC_NOT_OK,
    }
}
