// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Messages: v1 and v2c community messages (RFC 1157, 1901) and v3
//! messages (RFC 3412 §6), and the counters a message that fails to
//! parse moves (RFC 3412 §7.2, RFC 3418).

mod v3;

pub use v3::{HeaderData, MsgFlags, ScopedPdu, ScopedPduData, V3Message};

use crate::ber::{BerError, Reader, Writer, tag};
use crate::pdu::{AnyPdu, PduType};
use crate::value::Value;

/// The largest message QS/400 reads or builds: the largest UDP payload
/// over IPv4.
pub const MAX_MESSAGE: usize = 65_507;

/// The smallest `msgMaxSize` (RFC 3412 §6; RFC 3417's 484).
pub const MIN_MAX_SIZE: i32 = 484;

/// The `msgSecurityModel` of USM.
pub const USM_MODEL: i32 = 3;

/// The message's version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Version {
    /// SNMPv1, `version-1(0)`.
    V1,
    /// SNMPv2c, `version-2c(1)`.
    V2c,
    /// SNMPv3, `snmpv3(3)`.
    V3,
}

impl Version {
    /// The number on the wire.
    #[must_use]
    pub fn number(self) -> i64 {
        match self {
            Self::V1 => 0,
            Self::V2c => 1,
            Self::V3 => 3,
        }
    }
}

/// Why a message could not be read, by the counter it moves.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MsgError {
    /// Bad BER (`snmpInASNParseErrs`).
    #[error("the message is not valid BER: {0}")]
    Ber(#[from] BerError),
    /// A version other than 0, 1 or 3 (`snmpInBadVersions`).
    #[error("version {0} is not supported")]
    BadVersion(i64),
    /// A v3 header that breaks RFC 3412's rules (`snmpInvalidMsgs`).
    #[error("the message header is not valid: {0}")]
    Invalid(&'static str),
    /// A security model other than USM (`snmpUnknownSecurityModels`).
    #[error("security model {0} is not supported")]
    UnknownSecurityModel(i32),
    /// A PDU or value the version does not have (`snmpInASNParseErrs`).
    #[error("the PDU is not valid in this version")]
    NotInVersion,
    /// Longer than [`MAX_MESSAGE`] (`snmpInASNParseErrs`).
    #[error("the message is too long")]
    TooLong,
}

/// The counters of RFC 3412 and RFC 3418 a failed message moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MpdCounter {
    /// `snmpInASNParseErrs`.
    InAsnParseErrs,
    /// `snmpInBadVersions`.
    InBadVersions,
    /// `snmpInvalidMsgs`.
    InvalidMsgs,
    /// `snmpUnknownSecurityModels`.
    UnknownSecurityModels,
}

impl MsgError {
    /// The counter this failure moves.
    #[must_use]
    pub fn counter(&self) -> MpdCounter {
        match self {
            Self::Ber(_) | Self::NotInVersion | Self::TooLong => MpdCounter::InAsnParseErrs,
            Self::BadVersion(_) => MpdCounter::InBadVersions,
            Self::Invalid(_) => MpdCounter::InvalidMsgs,
            Self::UnknownSecurityModel(_) => MpdCounter::UnknownSecurityModels,
        }
    }
}

/// A v1 or v2c message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunityMessage {
    /// [`Version::V1`] or [`Version::V2c`].
    pub version: Version,
    /// The community, as bytes.
    pub community: Vec<u8>,
    /// The PDU.
    pub pdu: AnyPdu,
}

impl CommunityMessage {
    /// The message's bytes.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.constructed(tag::SEQUENCE, |w| {
            w.integer(tag::INTEGER, self.version.number());
            w.octets(tag::OCTET_STRING, &self.community);
            self.pdu.encode(w);
        });
        w.into_bytes()
    }
}

/// Any message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// v1 or v2c.
    Community(CommunityMessage),
    /// v3.
    V3(V3Message),
}

impl Message {
    /// The version.
    #[must_use]
    pub fn version(&self) -> Version {
        match self {
            Self::Community(c) => c.version,
            Self::V3(_) => Version::V3,
        }
    }

    /// The message's bytes.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Community(c) => c.encode(),
            Self::V3(m) => m.encode(),
        }
    }

    /// Reads a message.
    ///
    /// # Errors
    /// [`MsgError`], whose [`MsgError::counter`] says what to count.
    pub fn decode(raw: &[u8]) -> Result<Self, MsgError> {
        match peek_version(raw)? {
            Version::V3 => Ok(Self::V3(V3Message::decode(raw)?)),
            v => decode_community(raw, v).map(Self::Community),
        }
    }
}

/// The version of a message, read without the rest.
///
/// # Errors
/// [`MsgError::Ber`] or [`MsgError::BadVersion`].
pub fn peek_version(raw: &[u8]) -> Result<Version, MsgError> {
    if raw.len() > MAX_MESSAGE {
        return Err(MsgError::TooLong);
    }
    let mut r = Reader::new(raw);
    let mut m = r.sequence(tag::SEQUENCE)?;
    r.finish()?;
    match m.integer64(tag::INTEGER)? {
        0 => Ok(Version::V1),
        1 => Ok(Version::V2c),
        3 => Ok(Version::V3),
        n => Err(MsgError::BadVersion(n)),
    }
}

fn decode_community(raw: &[u8], version: Version) -> Result<CommunityMessage, MsgError> {
    let mut r = Reader::new(raw);
    let mut m = r.sequence(tag::SEQUENCE)?;
    m.integer64(tag::INTEGER)?;
    let community = m.octets(tag::OCTET_STRING)?.to_vec();
    let pdu = AnyPdu::decode(&mut m)?;
    m.finish()?;
    let v1 = version == Version::V1;
    let fits = if v1 {
        pdu.kind().in_v1()
    } else {
        pdu.kind() != PduType::TrapV1
    };
    if !fits {
        return Err(MsgError::NotInVersion);
    }
    if v1
        && pdu
            .varbinds()
            .iter()
            .any(|vb| vb.value.is_exception() || matches!(vb.value, Value::Counter64(_)))
    {
        return Err(MsgError::NotInVersion);
    }
    Ok(CommunityMessage {
        version,
        community,
        pdu,
    })
}

#[cfg(test)]
mod tests;
