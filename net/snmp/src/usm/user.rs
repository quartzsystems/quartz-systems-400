// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A USM user as the security model needs it: the name and the keys
//! localized to one engine.

use std::fmt;

use super::SecurityLevel;
use super::key::{EmptyPassword, localize, password_to_key, privacy_key};
use super::params::MAX_USER_NAME;
use super::proto::{AuthProtocol, PrivProtocol};

/// Why a user cannot be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    /// A password is empty.
    #[error(transparent)]
    EmptyPassword(#[from] EmptyPassword),
    /// Privacy without authentication (RFC 3414 §3.1 step 1).
    #[error("privacy needs authentication")]
    PrivacyWithoutAuth,
    /// A key is not the protocol's length.
    #[error("the key is not the protocol's length")]
    KeyLength,
    /// The name is longer than 32 bytes.
    #[error("the user name is longer than 32 bytes")]
    NameLength,
}

/// An authentication key localized to an engine.
#[derive(Clone, PartialEq, Eq)]
pub struct AuthKey {
    /// The protocol.
    pub protocol: AuthProtocol,
    /// `Kul`, [`AuthProtocol::key_len`] bytes.
    pub key: Vec<u8>,
}

/// A privacy key localized to an engine.
#[derive(Clone, PartialEq, Eq)]
pub struct PrivKey {
    /// The protocol.
    pub protocol: PrivProtocol,
    /// The localized key cut or extended to [`PrivProtocol::key_len`].
    pub key: Vec<u8>,
}

/// A user with keys for one engine.
#[derive(Clone, PartialEq, Eq)]
pub struct UsmUser {
    /// `usmUserName` (also the security name).
    pub name: Vec<u8>,
    /// The authentication key, when the user has one.
    pub auth: Option<AuthKey>,
    /// The privacy key, when the user has one.
    pub privacy: Option<PrivKey>,
}

impl fmt::Debug for AuthKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AuthKey({:?})", self.protocol)
    }
}

impl fmt::Debug for PrivKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PrivKey({:?})", self.protocol)
    }
}

impl fmt::Debug for UsmUser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UsmUser")
            .field("name", &String::from_utf8_lossy(&self.name))
            .field("auth", &self.auth)
            .field("privacy", &self.privacy)
            .finish()
    }
}

impl UsmUser {
    /// A user without keys (`noAuthNoPriv` only).
    #[must_use]
    pub fn no_auth(name: &[u8]) -> Self {
        Self {
            name: name.to_vec(),
            auth: None,
            privacy: None,
        }
    }

    /// A user from passwords, localized to `engine_id`. The privacy key
    /// comes from its password through the authentication hash.
    ///
    /// # Errors
    /// [`KeyError`].
    pub fn from_passwords(
        name: &[u8],
        auth: Option<(AuthProtocol, &[u8])>,
        privacy: Option<(PrivProtocol, &[u8])>,
        engine_id: &[u8],
    ) -> Result<Self, KeyError> {
        let ap = auth.map(|(p, _)| p);
        let aku = auth
            .map(|(p, pw)| password_to_key(p, pw).map(|k| (p, k)))
            .transpose()?;
        let pku = match (privacy, ap) {
            (Some(_), None) => return Err(KeyError::PrivacyWithoutAuth),
            (Some((pp, pw)), Some(a)) => Some((pp, password_to_key(a, pw)?)),
            (None, _) => None,
        };
        Self::from_keys(
            name,
            aku.as_ref().map(|(p, k)| (*p, k.as_slice())),
            pku.as_ref().map(|(p, k)| (*p, k.as_slice())),
            engine_id,
        )
    }

    /// A user from keys not yet localized (`Ku`, as `KEYTYPE
    /// (*NONLOCALIZED)` keeps them), localized to `engine_id`.
    ///
    /// # Errors
    /// [`KeyError`].
    pub fn from_keys(
        name: &[u8],
        auth: Option<(AuthProtocol, &[u8])>,
        privacy: Option<(PrivProtocol, &[u8])>,
        engine_id: &[u8],
    ) -> Result<Self, KeyError> {
        let a = auth
            .map(|(p, ku)| {
                if ku.len() == p.key_len() {
                    Ok((p, localize(p, ku, engine_id)))
                } else {
                    Err(KeyError::KeyLength)
                }
            })
            .transpose()?;
        let pr = match (privacy, a.as_ref()) {
            (Some(_), None) => return Err(KeyError::PrivacyWithoutAuth),
            (Some((pp, ku)), Some((ap, _))) => {
                if ku.len() != ap.key_len() {
                    return Err(KeyError::KeyLength);
                }
                Some((pp, localize(*ap, ku, engine_id)))
            }
            (None, _) => None,
        };
        Self::from_localized(name, a, pr)
    }

    /// A user from localized keys (`KEYTYPE(*LOCALIZED)`): the
    /// authentication key at its hash's length, the privacy key as
    /// localized (the hash's length; it is cut or extended here).
    ///
    /// # Errors
    /// [`KeyError`].
    pub fn from_localized(
        name: &[u8],
        auth: Option<(AuthProtocol, Vec<u8>)>,
        privacy: Option<(PrivProtocol, Vec<u8>)>,
    ) -> Result<Self, KeyError> {
        if name.len() > MAX_USER_NAME {
            return Err(KeyError::NameLength);
        }
        if let Some((p, k)) = &auth
            && k.len() != p.key_len()
        {
            return Err(KeyError::KeyLength);
        }
        let privacy = match (privacy, &auth) {
            (Some(_), None) => return Err(KeyError::PrivacyWithoutAuth),
            (Some((pp, kul)), Some((ap, _))) => {
                if kul.len() != ap.key_len() {
                    return Err(KeyError::KeyLength);
                }
                Some(PrivKey {
                    protocol: pp,
                    key: privacy_key(*ap, pp, &kul),
                })
            }
            (None, _) => None,
        };
        Ok(Self {
            name: name.to_vec(),
            auth: auth.map(|(protocol, key)| AuthKey { protocol, key }),
            privacy,
        })
    }

    /// The highest level the user's keys allow.
    #[must_use]
    pub fn max_level(&self) -> SecurityLevel {
        match (&self.auth, &self.privacy) {
            (Some(_), Some(_)) => SecurityLevel::AuthPriv,
            (Some(_), None) => SecurityLevel::AuthNoPriv,
            _ => SecurityLevel::NoAuthNoPriv,
        }
    }
}
