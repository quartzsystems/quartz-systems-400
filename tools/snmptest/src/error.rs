// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The errors of requests and of the command line.

use std::time::Duration;

use crate::wire::{Oid, Value};

/// What can go wrong.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A bad command line.
    #[error("{0}")]
    Usage(String),
    /// A socket or file error.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// No answer within the timeout (after every retry).
    #[error("no answer within {0:?}")]
    Timeout(Duration),
    /// A message could not be encoded.
    #[error("encode: {0}")]
    Encode(String),
    /// A message could not be decoded.
    #[error("decode: {0}")]
    Decode(String),
    /// A key, digest or cipher problem.
    #[error("{0}")]
    Crypto(String),
    /// The agent answered with a Report (v3): its first variable.
    #[error("report {oid} = {value}")]
    Report {
        /// The counter the Report names.
        oid: Oid,
        /// Its value.
        value: Value,
    },
    /// The answer broke the protocol.
    #[error("{0}")]
    Protocol(String),
    /// A scenario's expectation was not met.
    #[error("{0}")]
    Check(String),
    /// A scenario cannot run against this target.
    #[error("{0}")]
    Skip(String),
}

/// Fails a scenario.
pub fn fail<T>(why: impl Into<String>) -> Result<T, Error> {
    Err(Error::Check(why.into()))
}

/// Skips a scenario.
pub fn skip<T>(why: impl Into<String>) -> Result<T, Error> {
    Err(Error::Skip(why.into()))
}

impl Error {
    /// The OID of a Report, if this is one.
    pub fn report_oid(&self) -> Option<&Oid> {
        match self {
            Error::Report { oid, .. } => Some(oid),
            _ => None,
        }
    }

    /// Whether this is a timeout.
    pub fn is_timeout(&self) -> bool {
        matches!(self, Error::Timeout(_))
    }
}
