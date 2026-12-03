// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The user-based security model (RFC 3414, 3826, 7860): keys from
//! passwords, localization, authentication, privacy, timeliness, and
//! the processing of a message in and out ([`process`]).
//!
//! An agent calls [`process_incoming`] with each v3 datagram, a
//! [`UserLookup`] and its own [`EngineState`]. It gets an [`Incoming`]
//! (answered with [`Incoming::respond`]) or an [`InError`]: a parse
//! error to count and drop, or a [`UsmFailure`] to count in `usmStats`
//! and answer with [`UsmFailure::report`]. Traps and informs are built
//! with [`secure`]. A manager does the same in the
//! [`Role::NonAuthoritative`] role, with a [`TimeCache`].

pub mod key;
pub mod params;
pub mod privacy;
mod process;
pub mod proto;
pub mod time;
mod user;

pub use params::UsmParams;
pub use privacy::Salt;
pub use process::{
    InError, Incoming, Outgoing, Role, UserLookup, UsmError, UsmFailure, process_incoming, secure,
};
pub use proto::{AuthProtocol, PrivProtocol};
pub use time::{EngineState, TIME_WINDOW, TimeCache};
pub use user::{AuthKey, KeyError, PrivKey, UsmUser};

use crate::msg::MsgFlags;

/// A message's security level (RFC 3411 `SnmpSecurityLevel`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SecurityLevel {
    /// `noAuthNoPriv(1)`.
    NoAuthNoPriv = 1,
    /// `authNoPriv(2)`.
    AuthNoPriv = 2,
    /// `authPriv(3)`.
    AuthPriv = 3,
}

impl SecurityLevel {
    /// The level of a message's flags.
    #[must_use]
    pub fn from_flags(f: MsgFlags) -> Self {
        match (f.auth, f.privacy) {
            (true, true) => Self::AuthPriv,
            (true, false) => Self::AuthNoPriv,
            _ => Self::NoAuthNoPriv,
        }
    }

    /// Whether messages at this level are authenticated.
    #[must_use]
    pub fn auth(self) -> bool {
        self >= Self::AuthNoPriv
    }

    /// Whether messages at this level are encrypted.
    #[must_use]
    pub fn privacy(self) -> bool {
        self == Self::AuthPriv
    }
}

#[cfg(test)]
mod tests;
