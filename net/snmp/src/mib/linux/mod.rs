// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! What the SNMP jobs read from Linux: the network for the agent
//! (`QTMSNMP`), memory, processors and uptime for the subagent.
//!
//! - [`proc`]: parsers of `/proc/net/snmp`, `netstat`, `snmp6`, `dev`,
//!   `/proc/meminfo`, `stat` and `uptime` (pure).
//! - [`map`]: netlink's links, addresses, routes and neighbours and
//!   `netlink::procnet`'s sockets as the MIBs count them (pure).
//! - `read` (Linux only): the readers over both.
//!
//! `ifDescr` is the line description over a link, as communications
//! configuration names it (`LIND(ETHLINE)` over `eth0`); the caller
//! answers that ([`map::descr`]). `ifName` is the kernel's name.

pub mod map;
pub mod proc;
#[cfg(target_os = "linux")]
mod read;

#[cfg(target_os = "linux")]
pub use read::{cpu_times, memory_kb, network, uptime};

/// Why a reader failed.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    /// A netlink request failed.
    #[error(transparent)]
    Netlink(#[from] netlink::Error),
    /// A file could not be read.
    #[error("{0}: {1}")]
    File(String, #[source] std::io::Error),
    /// A file lacked what was looked for.
    #[error("{0} was not found")]
    Missing(&'static str),
}
