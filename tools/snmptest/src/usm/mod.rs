// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The User-based Security Model (RFC 3414), written from the RFCs: the
//! protocols, keys from passwords, HMACs and the privacy ciphers.

pub mod auth;
pub mod key;
pub mod privacy;
pub mod user;

pub use auth::AuthProto;
pub use privacy::PrivProto;
pub use user::{Keys, Level, User};

/// `usmStats` (1.3.6.1.6.3.15.1.1), the counters a Report names.
pub mod stats {
    /// `usmStatsUnsupportedSecLevels.0`.
    pub const UNSUPPORTED_SEC_LEVELS: &[u32] = &[1, 3, 6, 1, 6, 3, 15, 1, 1, 1, 0];
    /// `usmStatsNotInTimeWindows.0`.
    pub const NOT_IN_TIME_WINDOWS: &[u32] = &[1, 3, 6, 1, 6, 3, 15, 1, 1, 2, 0];
    /// `usmStatsUnknownUserNames.0`.
    pub const UNKNOWN_USER_NAMES: &[u32] = &[1, 3, 6, 1, 6, 3, 15, 1, 1, 3, 0];
    /// `usmStatsUnknownEngineIDs.0`.
    pub const UNKNOWN_ENGINE_IDS: &[u32] = &[1, 3, 6, 1, 6, 3, 15, 1, 1, 4, 0];
    /// `usmStatsWrongDigests.0`.
    pub const WRONG_DIGESTS: &[u32] = &[1, 3, 6, 1, 6, 3, 15, 1, 1, 5, 0];
    /// `usmStatsDecryptionErrors.0`.
    pub const DECRYPTION_ERRORS: &[u32] = &[1, 3, 6, 1, 6, 3, 15, 1, 1, 6, 0];
}
