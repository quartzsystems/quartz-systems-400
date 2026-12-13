// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! QS/400 security: user profiles ([`profile`]), passwords
//! ([`password`]), and the authority every object operation is checked
//! against. `docs/SECURITY.md` describes the model and the layouts.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod api;
pub mod audit;
pub mod auth;
pub mod cmd;
mod error;
pub mod fcnusg;
pub mod guard;
pub mod level;
pub mod netsvr;
pub mod password;
pub mod prfexit;
pub mod profile;
pub mod random;
pub mod rec;
pub mod seca;
pub mod signon;
pub mod spec;
pub mod sysval;
pub mod textspace;

pub use error::{Result, SecError};
