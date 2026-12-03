// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The SNMP test manager and its scenarios (`docs/SNMP.md` section 13).
//!
//! Nothing here depends on `net/snmp` or any crate of the workspace: BER and
//! the message types are `rasn-snmp`'s (other authors than the agent), the
//! USM is written here from RFC 3414, RFC 3826 and RFC 7860 over `RustCrypto`'s
//! hashes and ciphers, so a misreading cannot hide in both the agent and
//! this manager.

#![deny(missing_docs)]

pub mod bench;
pub mod cli;
pub mod client;
pub mod error;
pub mod notify;
pub mod report;
pub mod scenarios;
pub mod structure;
pub mod target;
pub mod usm;
pub mod wire;

pub use error::Error;
pub use report::{Outcome, Report};
