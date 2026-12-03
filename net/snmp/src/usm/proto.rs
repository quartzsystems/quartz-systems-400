// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The authentication and privacy protocols, their OIDs and sizes.

use crate::oid::Oid;

/// An authentication protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AuthProtocol {
    /// `usmHMACMD5AuthProtocol` (RFC 3414).
    Md5,
    /// `usmHMACSHAAuthProtocol` (RFC 3414).
    Sha1,
    /// `usmHMAC128SHA224AuthProtocol` (RFC 7860).
    Sha224,
    /// `usmHMAC192SHA256AuthProtocol` (RFC 7860).
    Sha256,
    /// `usmHMAC256SHA384AuthProtocol` (RFC 7860).
    Sha384,
    /// `usmHMAC384SHA512AuthProtocol` (RFC 7860).
    Sha512,
}

/// Every authentication protocol.
pub const AUTH_PROTOCOLS: [AuthProtocol; 6] = [
    AuthProtocol::Md5,
    AuthProtocol::Sha1,
    AuthProtocol::Sha224,
    AuthProtocol::Sha256,
    AuthProtocol::Sha384,
    AuthProtocol::Sha512,
];

/// `usmNoAuthProtocol`.
pub const NO_AUTH_OID: &[u32] = &[1, 3, 6, 1, 6, 3, 10, 1, 1, 1];
/// `usmNoPrivProtocol`.
pub const NO_PRIV_OID: &[u32] = &[1, 3, 6, 1, 6, 3, 10, 1, 2, 1];

impl AuthProtocol {
    /// The protocol's OID (`usmUserAuthProtocol`).
    #[must_use]
    pub fn oid(self) -> Oid {
        let last = match self {
            Self::Md5 => 2,
            Self::Sha1 => 3,
            Self::Sha224 => 4,
            Self::Sha256 => 5,
            Self::Sha384 => 6,
            Self::Sha512 => 7,
        };
        Oid::from_slice(&[1, 3, 6, 1, 6, 3, 10, 1, 1, last])
    }

    /// The protocol of an OID.
    #[must_use]
    pub fn from_oid(oid: &Oid) -> Option<Self> {
        AUTH_PROTOCOLS.into_iter().find(|p| &p.oid() == oid)
    }

    /// The digest's length: the length of its keys.
    #[must_use]
    pub fn key_len(self) -> usize {
        match self {
            Self::Md5 => 16,
            Self::Sha1 => 20,
            Self::Sha224 => 28,
            Self::Sha256 => 32,
            Self::Sha384 => 48,
            Self::Sha512 => 64,
        }
    }

    /// The length of `msgAuthenticationParameters`: the HMAC truncated.
    #[must_use]
    pub fn mac_len(self) -> usize {
        match self {
            Self::Md5 | Self::Sha1 => 12,
            Self::Sha224 => 16,
            Self::Sha256 => 24,
            Self::Sha384 => 32,
            Self::Sha512 => 48,
        }
    }
}

/// A privacy protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrivProtocol {
    /// `usmDESPrivProtocol`, DES-CBC (RFC 3414 §8).
    Des,
    /// `usmAesCfb128Protocol` (RFC 3826).
    Aes128,
    /// AES-192 in CFB-128, `1.3.6.1.4.1.14832.1.3`, the key extended as
    /// draft-blumenthal-aes-usm-04 §3.1.2.1 says (Net-SNMP's `AES192`).
    Aes192,
    /// AES-256 in CFB-128, `1.3.6.1.4.1.14832.1.4`, likewise (Net-SNMP's
    /// `AES256`).
    Aes256,
}

/// Every privacy protocol.
pub const PRIV_PROTOCOLS: [PrivProtocol; 4] = [
    PrivProtocol::Des,
    PrivProtocol::Aes128,
    PrivProtocol::Aes192,
    PrivProtocol::Aes256,
];

impl PrivProtocol {
    /// The protocol's OID (`usmUserPrivProtocol`).
    #[must_use]
    pub fn oid(self) -> Oid {
        Oid::from_slice(match self {
            Self::Des => &[1, 3, 6, 1, 6, 3, 10, 1, 2, 2],
            Self::Aes128 => &[1, 3, 6, 1, 6, 3, 10, 1, 2, 4],
            Self::Aes192 => &[1, 3, 6, 1, 4, 1, 14832, 1, 3],
            Self::Aes256 => &[1, 3, 6, 1, 4, 1, 14832, 1, 4],
        })
    }

    /// The protocol of an OID.
    #[must_use]
    pub fn from_oid(oid: &Oid) -> Option<Self> {
        PRIV_PROTOCOLS.into_iter().find(|p| &p.oid() == oid)
    }

    /// The bytes of the localized privacy key the protocol uses: DES's
    /// key and pre-IV, or the AES key.
    #[must_use]
    pub fn key_len(self) -> usize {
        match self {
            Self::Des | Self::Aes128 => 16,
            Self::Aes192 => 24,
            Self::Aes256 => 32,
        }
    }
}
