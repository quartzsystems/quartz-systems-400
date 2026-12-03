// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `UsmSecurityParameters` (RFC 3414 §2.4).

use crate::ber::{BerError, Reader, Writer, tag};

/// The longest engine ID (RFC 3411 `SnmpEngineID`).
pub const MAX_ENGINE_ID: usize = 32;
/// The longest user name (`SnmpAdminString (SIZE(0..32))`).
pub const MAX_USER_NAME: usize = 32;
/// The largest boots or time (2^31-1).
pub const MAX_BOOTS: u32 = 2_147_483_647;

/// USM's security parameters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UsmParams {
    /// `msgAuthoritativeEngineID`.
    pub engine_id: Vec<u8>,
    /// `msgAuthoritativeEngineBoots`.
    pub boots: u32,
    /// `msgAuthoritativeEngineTime`.
    pub time: u32,
    /// `msgUserName`.
    pub user_name: Vec<u8>,
    /// `msgAuthenticationParameters`.
    pub auth: Vec<u8>,
    /// `msgPrivacyParameters`.
    pub privacy: Vec<u8>,
}

impl UsmParams {
    /// Their bytes (the content of `msgSecurityParameters`).
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::new();
        w.constructed(tag::SEQUENCE, |w| {
            w.octets(tag::OCTET_STRING, &self.engine_id);
            w.integer(tag::INTEGER, i64::from(self.boots));
            w.integer(tag::INTEGER, i64::from(self.time));
            w.octets(tag::OCTET_STRING, &self.user_name);
            w.octets(tag::OCTET_STRING, &self.auth);
            w.octets(tag::OCTET_STRING, &self.privacy);
        });
        w.into_bytes()
    }

    /// Reads them from `bytes`, found at `base` in the message, and says
    /// where the authentication parameters' content starts in the
    /// message.
    ///
    /// # Errors
    /// [`BerError`], with [`BerError::Range`] for a value outside its
    /// size or range.
    pub fn decode(bytes: &[u8], base: usize) -> Result<(Self, usize), BerError> {
        let mut r = Reader::at(bytes, base, 2);
        let mut s = r.sequence(tag::SEQUENCE)?;
        r.finish()?;
        let engine_id = s.octets(tag::OCTET_STRING)?.to_vec();
        let boots = s.integer(tag::INTEGER)?;
        let time = s.integer(tag::INTEGER)?;
        let user_name = s.octets(tag::OCTET_STRING)?.to_vec();
        let (auth, auth_off) = s.expect(tag::OCTET_STRING)?;
        let privacy = s.octets(tag::OCTET_STRING)?.to_vec();
        s.finish()?;
        if engine_id.len() > MAX_ENGINE_ID || user_name.len() > MAX_USER_NAME {
            return Err(BerError::Range);
        }
        let boots = u32::try_from(boots).map_err(|_| BerError::Range)?;
        let time = u32::try_from(time).map_err(|_| BerError::Range)?;
        Ok((
            Self {
                engine_id,
                boots,
                time,
                user_name,
                auth: auth.to_vec(),
                privacy,
            },
            auth_off,
        ))
    }
}
