// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The connection trace (`TRCCNN`), the application trace
//! (`TRCTCPAPP`) and the pcap form of a communications trace
//! (`DMPCMNTRC FORMAT(*PCAP)`).
//!
//! - [`filter`]: `TCPDTA`, which packets a connection trace keeps.
//! - [`cnn`]: the trace tables and their rules.
//! - [`listing`]: the connection trace's listing.
//! - [`app`]: the application traces every server feeds, their filters
//!   and listing.
//! - [`pcap`]: classic pcap, written and read.
//! - [`msg`]: the commands' messages.

pub mod app;
pub mod cnn;
pub mod filter;
pub mod listing;
pub mod msg;
pub mod pcap;
