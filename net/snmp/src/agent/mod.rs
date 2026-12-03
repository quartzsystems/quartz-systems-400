// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The agent (docs/SNMP.md §4, §6, §7): message processing and dispatch
//! over the MIB tree, the subagent channel, notifications and the
//! logging hooks.
//!
//! - [`config`]: what the agent runs with ([`AgentConfig`]), filled by
//!   the configuration's reader.
//! - [`Agent`]: a datagram in, an answer out; [`udp::Listener`] runs it
//!   on sockets.
//! - [`mibs`]: the agent's own objects (engine, MPD, USM, VACM).
//! - [`sub`]: the channel to the subagent and the subagent's side.
//! - [`trap`]: the generic traps and a sender.
//! - [`model`]: the service's configuration made into [`AgentConfig`].
//! - [`log`]: the logging hooks.
//! - [`testing`]: the tests' fixture.

pub mod config;
mod dispatch;
pub mod log;
pub mod mibs;
pub mod model;
pub mod state;
pub mod sub;
pub mod testing;
pub mod trap;
pub mod udp;

pub use config::{
    AgentConfig, Attributes, CommunityCfg, MasterKeys, TrapSecurity, TrapTarget, V3User,
};
pub use dispatch::{Agent, NoPersist, Persist, Principal, REFRESH, TextAttr};

#[cfg(test)]
mod tests;
