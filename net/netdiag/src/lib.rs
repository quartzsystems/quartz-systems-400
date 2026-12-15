// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Network diagnostics for a page (Navigator's Network > Diagnostics)
//! or a client (QAP's `NetDiag` service): ping, trace route, a DNS
//! lookup and a connection test as runs that can be followed while they
//! go and cancelled, within hard limits; the connections and listeners,
//! the neighbour cache, and the communications trace through its
//! commands.
//!
//! - [`model`]: the tools, a run, the lists, a refusal.
//! - [`check`]: the forms' values checked, the limits.
//! - [`jobs`]: the runs on threads, cancel, time limit, rate limit.
//! - [`engines`]: ping and trace route over `nettools`, names through
//!   the caller.
//! - [`connect`]: the connection test, TCP and TLS.
//! - [`api`]: [`api::Diag`], what a page or client calls.
//! - [`mem`]: a sample system's diagnostics.
//! - [`msg`]: the runs' own message identifiers.
//! - [`fuzzing`]: the forms' inputs for the fuzzer.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

pub mod api;
pub mod check;
pub mod connect;
pub mod engines;
pub mod fuzzing;
pub mod jobs;
pub mod mem;
pub mod model;
pub mod msg;

pub use api::Diag;
pub use model::{Refusal, Run, State, Tool, Why};
