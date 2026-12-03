// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SNMP for QS/400 (docs/SNMP.md), without the store or the job:
//!
//! - [`oid`], [`value`]: object identifiers and SMI values, the types
//!   every other module shares.
//! - [`ber`]: the BER subset SNMP uses.
//! - [`pdu`], [`msg`]: PDUs and v1, v2c and v3 messages.
//! - [`usm`]: the user-based security model (RFC 3414, 3826, 7860).
//! - [`vacm`]: the view-based access control model (RFC 3415).
//! - [`engine`]: engine IDs, boots and time.
//! - [`client`]: a manager's requests, discovery and walks.
//! - [`mib`]: the MIB tree and its modules over a `Host`.
//! - [`agent`]: message processing, dispatch, the subagent channel, traps.
//! - [`trapmgr`]: the local trap manager's receiver.
//! - [`config`]: the configuration model and `QATOSCFG`'s records.
//! - [`admin`]: the administration interface Navigator and QAP use.
//! - [`fuzzing`]: the entry points of the fuzz targets.

#![deny(missing_docs)]
#![forbid(unsafe_code)]
// Codecs read best with short names for readers, writers and tags; the
// RFCs' names (GetBulk, SNMPv3, IpAddress) read as words in the docs.
#![allow(
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::doc_markdown
)]

pub mod admin;
pub mod agent;
pub mod ber;
pub mod client;
pub mod config;
pub mod engine;
pub mod fuzzing;
pub mod mib;
pub mod msg;
pub mod oid;
pub mod pdu;
pub mod trapmgr;
pub mod usm;
pub mod vacm;
pub mod value;

pub use oid::Oid;
pub use value::Value;
