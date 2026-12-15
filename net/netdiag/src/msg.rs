// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The messages of the runs themselves (QS/400's, `QTCPMSG`'s `TCP1D2x`
//! family; the texts are in `runtime/msgf/msgs/qtcpmsg.toml`). The
//! tools' own messages are the commands' (`nettools::msg`).

/// Too many runs started this minute.
pub const TOO_FAST: &str = "TCP1D20";
/// The user has as many runs going as allowed.
pub const TOO_MANY: &str = "TCP1D21";
/// No such run.
pub const NO_RUN: &str = "TCP1D22";
/// A run was cancelled.
pub const CANCELLED: &str = "TCP1D23";
/// A run stopped at its time limit.
pub const TIMED_OUT: &str = "TCP1D24";
/// The connection test connected.
pub const CONNECTED: &str = "TCP1D25";
/// The connection test's connection failed.
pub const CONNECT_FAILED: &str = "TCP1D26";
/// Nothing answered within the time-out.
pub const CONNECT_TIMEOUT: &str = "TCP1D27";
/// The TLS handshake completed.
pub const TLS_DONE: &str = "TCP1D28";
/// The TLS handshake failed.
pub const TLS_FAILED: &str = "TCP1D29";

/// Every identifier, for the message file's test.
pub const ALL: &[&str] = &[
    TOO_FAST,
    TOO_MANY,
    NO_RUN,
    CANCELLED,
    TIMED_OUT,
    CONNECTED,
    CONNECT_FAILED,
    CONNECT_TIMEOUT,
    TLS_DONE,
    TLS_FAILED,
];

#[cfg(test)]
mod tests {
    #[test]
    fn every_id_is_in_qtcpmsg() {
        let f = include_str!("../../../runtime/msgf/msgs/qtcpmsg.toml");
        for id in super::ALL {
            assert!(f.contains(&format!("id = \"{id}\"")), "{id}");
        }
    }
}
