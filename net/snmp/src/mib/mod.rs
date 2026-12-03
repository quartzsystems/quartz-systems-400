// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The MIB tree and its modules, each answering from a [`host::Host`]
//! snapshot (docs/SNMP.md §5).
//!
//! - [`Tree`]: modules' instances in order, remote subtrees, `get`,
//!   `next`, the two-phase `SET`.
//! - [`index`]: table index encodings.
//! - [`host`]: the data the modules read, in groups, and [`host::MemHost`].
//! - [`modules`]: every MIB module and the agent's and subagent's sets.
//! - [`linux`]: the readers of what Linux knows.

pub mod doc;
pub mod host;
pub mod index;
pub mod linux;
pub mod modules;
mod tree;

pub use tree::module::{Capability, Cell, Instances, Module, Row};
pub use tree::object::{Access, Obj, State, Syntax, Write};
pub use tree::remote::{Remote, RemoteError};
pub use tree::status::ErrorStatus;
pub use tree::{Change, SetError, SetSink, Tree, TreeError};

use crate::oid::QUARTZ_PEN;

/// `sysObjectID`: QS/400's agent, `qs400Agent` in QS400-MIB
/// (`qs400.4.1`).
pub const AGENT_OID: &[u32] = &[1, 3, 6, 1, 4, 1, QUARTZ_PEN, 400, 4, 1];

#[cfg(test)]
mod tests;
