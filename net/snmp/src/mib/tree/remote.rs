// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A subtree answered elsewhere: the agent forwards the subtrees the
//! subagent `QSNMPSA` registers (docs/SNMP.md §4). The forwarding is the
//! agent's; the tree only asks.

use crate::oid::Oid;
use crate::value::{Value, VarBind};

/// Why a remote subtree did not answer. The agent answers `genErr`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RemoteError {
    /// No answer within the subagent's timeout.
    #[error("the subagent did not answer in time")]
    Timeout,
    /// The subagent is not connected.
    #[error("the subagent is not connected")]
    Gone,
    /// Anything else, in the remote side's words.
    #[error("the subagent failed: {0}")]
    Failed(String),
}

/// A subtree whose instances another process holds. Its objects are
/// never writable: a `SET` below it answers `notWritable`.
pub trait Remote: Send + Sync {
    /// The instance `oid` (below the subtree): its value, or
    /// `noSuchObject` or `noSuchInstance`.
    ///
    /// # Errors
    /// [`RemoteError`] when the other side does not answer.
    fn get(&self, oid: &Oid) -> Result<Value, RemoteError>;

    /// The first instance in the subtree after `oid`; `None` past the
    /// subtree's last. `oid` may be before the subtree.
    ///
    /// # Errors
    /// [`RemoteError`] when the other side does not answer.
    fn next(&self, oid: &Oid) -> Result<Option<VarBind>, RemoteError>;
}
