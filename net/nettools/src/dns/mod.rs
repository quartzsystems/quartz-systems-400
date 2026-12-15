// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The DNS tools' one engine: QSH's `nslookup`, `dig` and `host`, the
//! `NSLOOKUP`, `DIG`, `HOST` and `NSUPDATE` commands and the SQL
//! services `DNS_LOOKUP` and `DNS_LOOKUP_IP` ask and print through it.
//!
//! - [`wire`]: messages in wire form, every record type the tools print.
//! - [`name`]: names and reverse names.
//! - [`text`]: record data in presentation form, and back.
//! - [`client`]: UDP with retries and TCP fallback, transfers, search.
//! - [`tsig`]: transaction signatures and key files.
//! - [`update`]: `nsupdate`'s language and the update it sends.
//! - [`dig`], [`host`], [`nslookup`]: what each tool prints.
//! - [`resolve`]: names to addresses and back (the SQL services).
//! - [`run`]: `dig`, `host`, `nslookup` and `nsupdate` from an argument
//!   list, as BIND runs them (the CL commands build one, as IBM's do).
//! - [`fuzzing`]: the fuzz target `dns-response` and its seeds.
//! - [`fixture`]: a small server for the tests and the QEMU steps.

pub mod client;
pub mod dig;
pub mod fixture;
pub mod fuzzing;
pub mod host;
pub mod name;
pub mod nslookup;
pub mod resolve;
pub mod run;
pub mod text;
pub mod tsig;
pub mod types;
pub mod update;
pub mod wire;

pub use name::Name;
pub use wire::{Message, Rdata, Record, WireError};
