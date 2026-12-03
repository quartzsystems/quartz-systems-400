// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! What the APIs ask the system: whether the SNMP attributes allow each
//! version (`CHGSNMPA ALWSNMPV3`), and an SNMP user's keys localized to
//! an agent's engine. The job sets the source ([`set_source`]); keys
//! made from passwords never leave the storage service, only their
//! localized form does.

use std::cell::RefCell;
use std::rc::Rc;

use snmp::usm::{AuthProtocol, PrivProtocol};

/// The versions the SNMP attributes allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allowed {
    /// SNMP v1 (`snmpGet`, `snmpGetnext`, `snmpSet`).
    pub v1: bool,
    /// SNMP v3 (the `_v3` functions).
    pub v3: bool,
}

impl Allowed {
    /// From `ALWSNMPV3`'s value: `*NO` v1 only, `*YES` both, `*V3ONLY`
    /// and `*V3AGENT` v3 only.
    #[must_use]
    pub fn from_keyword(v: &str) -> Self {
        match v.trim().to_ascii_uppercase().as_str() {
            "*YES" => Self { v1: true, v3: true },
            "*V3ONLY" | "*V3AGENT" => Self {
                v1: false,
                v3: true,
            },
            _ => Self {
                v1: true,
                v3: false,
            },
        }
    }
}

/// A user's keys, localized to the engine asked about.
#[derive(Clone)]
pub struct UserKeys {
    /// Authentication: the protocol and its localized key.
    pub auth: Option<(AuthProtocol, Vec<u8>)>,
    /// Privacy: the protocol and its localized key.
    pub privacy: Option<(PrivProtocol, Vec<u8>)>,
}

impl std::fmt::Debug for UserKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserKeys")
            .field("auth", &self.auth.as_ref().map(|a| a.0))
            .field("privacy", &self.privacy.as_ref().map(|p| p.0))
            .finish()
    }
}

/// The answer about a user.
#[derive(Debug, Clone)]
pub enum UserAnswer {
    /// Its keys for the engine.
    Keys(UserKeys),
    /// No such SNMP user (`API_RC_UNKNOWN_USM_USER`).
    Unknown,
    /// Its keys were given localized to this system's engine
    /// (`API_RC_LOCALIZED_USM_USER`).
    Localized,
    /// The system could not answer.
    Failed(String),
}

/// Where the APIs ask.
pub trait Source {
    /// The versions allowed; `Err` when the attributes cannot be read.
    ///
    /// # Errors
    /// Why the attributes cannot be read.
    fn allowed(&self) -> Result<Allowed, String>;
    /// User `name`'s keys localized to `engine_id`.
    fn user(&self, name: &str, engine_id: &[u8]) -> UserAnswer;
}

thread_local! {
    static SOURCE: RefCell<Option<Rc<dyn Source>>> = const { RefCell::new(None) };
}

/// Sets the source (the job sets it as it starts).
pub fn set_source(s: Option<Rc<dyn Source>>) {
    SOURCE.with(|c| *c.borrow_mut() = s);
}

/// The source; `None` until the job sets one.
#[must_use]
pub fn source() -> Option<Rc<dyn Source>> {
    SOURCE.with(|c| c.borrow().clone())
}

/// `AUTPCL`'s keyword as the USM's protocol; `None` for `*NONE` or one
/// unknown.
#[must_use]
pub fn auth_protocol(keyword: &str) -> Option<AuthProtocol> {
    match keyword.trim().to_ascii_uppercase().as_str() {
        "*HMACMD5" => Some(AuthProtocol::Md5),
        "*HMACSHA" => Some(AuthProtocol::Sha1),
        "*HMACSHA256" => Some(AuthProtocol::Sha256),
        "*HMACSHA512" => Some(AuthProtocol::Sha512),
        _ => None,
    }
}

/// `PVYPCL`'s keyword as the USM's protocol.
#[must_use]
pub fn priv_protocol(keyword: &str) -> Option<PrivProtocol> {
    match keyword.trim().to_ascii_uppercase().as_str() {
        "*CBCDES" => Some(PrivProtocol::Des),
        "*CFBAES" => Some(PrivProtocol::Aes128),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keywords() {
        assert_eq!(
            Allowed::from_keyword("*NO"),
            Allowed {
                v1: true,
                v3: false
            }
        );
        assert!(Allowed::from_keyword("*yes").v3);
        assert!(!Allowed::from_keyword("*V3AGENT").v1);
        assert_eq!(auth_protocol("*HMACSHA256"), Some(AuthProtocol::Sha256));
        assert_eq!(auth_protocol("*NONE"), None);
        assert_eq!(priv_protocol("*CFBAES"), Some(PrivProtocol::Aes128));
    }
}
