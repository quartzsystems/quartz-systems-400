// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SNMP v3 users (`ADDUSRSNMP`, `CHGUSRSNMP`, `RMVUSRSNMP`): the
//! protocols, the keys and how they are kept. Passwords are never
//! kept: the service turns them into keys and seals those under the
//! LIC's stash key; the model holds the sealed bytes as they are.

use std::fmt::Write as _;

use super::attrs::quote;
use super::check::{self, reason};
use super::{Inherit, Refusal};

/// Authentication password required.
pub const AUTH_PWD_REQUIRED: &str = "TCP401A";
/// Privacy password required.
pub const PRIV_PWD_REQUIRED: &str = "TCP401B";
/// Privacy needs authentication.
pub const PRIV_NEEDS_AUTH: &str = "TCP401C";
/// The two passwords are the same (a warning).
pub const SAME_PASSWORDS: &str = "TCP401D";
/// Authentication password not allowed.
pub const AUTH_PWD_NOT_ALLOWED: &str = "TCP402A";
/// Privacy password not allowed.
pub const PRIV_PWD_NOT_ALLOWED: &str = "TCP402B";
/// The shortest password RFC 3414 §11.2 allows.
pub const MIN_PASSWORD: usize = 8;

/// `AUTPCL`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AuthProtocol {
    /// `*NONE`: noAuthNoPriv.
    None,
    /// `*HMACMD5`: `usmHMACMD5AuthProtocol`.
    HmacMd5,
    /// `*HMACSHA`: `usmHMACSHAAuthProtocol`.
    #[default]
    HmacSha,
    /// `*HMACSHA256`: `usmHMAC192SHA256AuthProtocol` (RFC 7860).
    HmacSha256,
    /// `*HMACSHA512`: `usmHMAC384SHA512AuthProtocol` (RFC 7860).
    HmacSha512,
}

impl AuthProtocol {
    /// From the command's value.
    #[must_use]
    pub fn parse(v: &str) -> Option<Self> {
        match v.trim().to_ascii_uppercase().as_str() {
            "*NONE" => Some(Self::None),
            "*HMACMD5" => Some(Self::HmacMd5),
            "*HMACSHA" => Some(Self::HmacSha),
            "*HMACSHA256" => Some(Self::HmacSha256),
            "*HMACSHA512" => Some(Self::HmacSha512),
            _ => None,
        }
    }

    /// The command's value.
    #[must_use]
    pub fn keyword(self) -> &'static str {
        match self {
            Self::None => "*NONE",
            Self::HmacMd5 => "*HMACMD5",
            Self::HmacSha => "*HMACSHA",
            Self::HmacSha256 => "*HMACSHA256",
            Self::HmacSha512 => "*HMACSHA512",
        }
    }

    /// The length of its keys: the hash's digest (RFC 3414, 7860).
    #[must_use]
    pub fn key_len(self) -> usize {
        match self {
            Self::None => 0,
            Self::HmacMd5 => 16,
            Self::HmacSha => 20,
            Self::HmacSha256 => 32,
            Self::HmacSha512 => 64,
        }
    }

    /// The USM's protocol; `None` for `*NONE`.
    #[must_use]
    pub fn usm(self) -> Option<crate::usm::AuthProtocol> {
        use crate::usm::AuthProtocol as P;
        match self {
            Self::None => None,
            Self::HmacMd5 => Some(P::Md5),
            Self::HmacSha => Some(P::Sha1),
            Self::HmacSha256 => Some(P::Sha256),
            Self::HmacSha512 => Some(P::Sha512),
        }
    }
}

/// `PVYPCL`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PrivProtocol {
    /// `*NONE`: no privacy.
    None,
    /// `*CBCDES`: `usmDESPrivProtocol` (RFC 3414).
    CbcDes,
    /// `*CFBAES`: `usmAesCfb128Protocol` (RFC 3826).
    #[default]
    CfbAes,
}

impl PrivProtocol {
    /// From the command's value.
    #[must_use]
    pub fn parse(v: &str) -> Option<Self> {
        match v.trim().to_ascii_uppercase().as_str() {
            "*NONE" => Some(Self::None),
            "*CBCDES" => Some(Self::CbcDes),
            "*CFBAES" => Some(Self::CfbAes),
            _ => None,
        }
    }

    /// The command's value.
    #[must_use]
    pub fn keyword(self) -> &'static str {
        match self {
            Self::None => "*NONE",
            Self::CbcDes => "*CBCDES",
            Self::CfbAes => "*CFBAES",
        }
    }

    /// The USM's protocol; `None` for `*NONE`.
    #[must_use]
    pub fn usm(self) -> Option<crate::usm::PrivProtocol> {
        use crate::usm::PrivProtocol as P;
        match self {
            Self::None => None,
            Self::CbcDes => Some(P::Des),
            Self::CfbAes => Some(P::Aes128),
        }
    }
}

/// `KEYTYPE`: what the commands' password parameters hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum KeyType {
    /// `*LOCALIZED`: `AUTPWD` and `PVYPWD` are keys already localized to
    /// the agent's engine ID, in hexadecimal; kept as given, and no
    /// longer usable when the engine ID changes.
    Localized,
    /// `*NONLOCALIZED`: they are passwords; the keys are made from them
    /// (RFC 3414 §A.2) and localized to each engine ID in turn.
    #[default]
    NonLocalized,
}

impl KeyType {
    /// From the command's value.
    #[must_use]
    pub fn parse(v: &str) -> Option<Self> {
        match v.trim().to_ascii_uppercase().as_str() {
            "*LOCALIZED" => Some(Self::Localized),
            "*NONLOCALIZED" => Some(Self::NonLocalized),
            _ => None,
        }
    }

    /// The command's value.
    #[must_use]
    pub fn keyword(self) -> &'static str {
        match self {
            Self::Localized => "*LOCALIZED",
            Self::NonLocalized => "*NONLOCALIZED",
        }
    }
}

/// `STGTYPE` (`usmUserStorageType`, RFC 2579 `StorageType`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StorageType {
    /// `*NONVOLATILE`.
    #[default]
    NonVolatile,
    /// `*PERMANENT`: a manager may not remove it.
    Permanent,
    /// `*READONLY`: a manager may not change it.
    ReadOnly,
}

impl StorageType {
    /// From the command's value.
    #[must_use]
    pub fn parse(v: &str) -> Option<Self> {
        match v.trim().to_ascii_uppercase().as_str() {
            "*NONVOLATILE" => Some(Self::NonVolatile),
            "*PERMANENT" => Some(Self::Permanent),
            "*READONLY" => Some(Self::ReadOnly),
            _ => None,
        }
    }

    /// The command's value.
    #[must_use]
    pub fn keyword(self) -> &'static str {
        match self {
            Self::NonVolatile => "*NONVOLATILE",
            Self::Permanent => "*PERMANENT",
            Self::ReadOnly => "*READONLY",
        }
    }

    /// RFC 2579's number: nonVolatile(3), permanent(4), readOnly(5).
    #[must_use]
    pub fn mib_value(self) -> i32 {
        match self {
            Self::NonVolatile => 3,
            Self::Permanent => 4,
            Self::ReadOnly => 5,
        }
    }
}

/// A user's keys, as kept: sealed by the service (opaque here).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SealedKeys {
    /// The stash key's generation they were sealed with.
    pub generation: u32,
    /// The engine ID the keys are localized to; empty when they are the
    /// password-derived keys, not yet localized (`*NONLOCALIZED`).
    pub engine_id: Vec<u8>,
    /// The authentication key, sealed; empty without authentication.
    pub auth: Vec<u8>,
    /// The privacy key, sealed; empty without privacy.
    pub privacy: Vec<u8>,
}

/// An SNMP v3 user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    /// `USRNAME`, case kept.
    pub name: String,
    /// `AUTPCL`.
    pub auth: AuthProtocol,
    /// `PVYPCL`.
    pub privacy: PrivProtocol,
    /// `KEYTYPE` as last given.
    pub key_type: KeyType,
    /// `STGTYPE`.
    pub storage: StorageType,
    /// `LOGSET`.
    pub log_set: Inherit,
    /// `LOGGET`.
    pub log_get: Inherit,
    /// The keys.
    pub keys: SealedKeys,
}

impl User {
    /// `ADDUSRSNMP`'s defaults for `name`, without keys.
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            auth: AuthProtocol::HmacSha,
            privacy: PrivProtocol::CfbAes,
            key_type: KeyType::NonLocalized,
            storage: StorageType::NonVolatile,
            log_set: Inherit::SnmpAttr,
            log_get: Inherit::SnmpAttr,
            keys: SealedKeys::default(),
        }
    }

    /// The RFC 3414 security level: 1 noAuthNoPriv, 2 authNoPriv, 3
    /// authPriv.
    #[must_use]
    pub fn level(&self) -> u8 {
        match (self.auth, self.privacy) {
            (AuthProtocol::None, _) => 1,
            (_, PrivProtocol::None) => 2,
            _ => 3,
        }
    }

    /// The values in keyword form, as `CHGUSRSNMP`'s prompt override
    /// (`QTOSCAUP`) gives them; passwords show as `*SAME`.
    #[must_use]
    pub fn keyword_form(&self) -> String {
        let mut s = String::new();
        let _ = write!(
            s,
            "USRNAME({}) AUTPCL({}) AUTPWD(*SAME) PVYPCL({}) PVYPWD(*SAME) STGTYPE({}) \
             LOGSET({}) LOGGET({})",
            quote(&self.name),
            self.auth.keyword(),
            self.privacy.keyword(),
            self.storage.keyword(),
            self.log_set.keyword(),
            self.log_get.keyword()
        );
        s
    }
}

/// What the commands give for one key: a password, a localized key in
/// hexadecimal, or nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Secret {
    /// None given (`*NONE` protocol or the parameter left out).
    Absent,
    /// The text of `AUTPWD` or `PVYPWD`.
    Given(String),
}

/// The checks `ADDUSRSNMP` and `CHGUSRSNMP` make on the protocols and
/// what was given for the keys; `Ok` holds the warnings to send
/// (`TCP401D`). `auth_secret` and `priv_secret` are only what this
/// command gave; `has_auth` and `has_priv` say whether the user already
/// has keys that stand (`CHGUSRSNMP` with `*SAME`).
///
/// # Errors
/// The first refusal.
pub fn check_secrets(
    u: &User,
    auth_secret: &Secret,
    priv_secret: &Secret,
    has_auth: bool,
    has_priv: bool,
) -> Result<Vec<Refusal>, Refusal> {
    let name = u.name.as_str();
    check::user_name("USRNAME", name)?;
    if u.auth == AuthProtocol::None && u.privacy != PrivProtocol::None {
        return Err(Refusal::new(PRIV_NEEDS_AUTH, &[name]));
    }
    match (u.auth, auth_secret) {
        (AuthProtocol::None, Secret::Given(_)) => {
            return Err(Refusal::new(AUTH_PWD_NOT_ALLOWED, &[name]));
        }
        (AuthProtocol::None, Secret::Absent) => {}
        (_, Secret::Absent) if !has_auth => {
            return Err(Refusal::new(AUTH_PWD_REQUIRED, &[name]));
        }
        (_, Secret::Absent) => {}
        (p, Secret::Given(t)) => secret("AUTPWD", u.key_type, p.key_len(), t)?,
    }
    match (u.privacy, priv_secret) {
        (PrivProtocol::None, Secret::Given(_)) => {
            return Err(Refusal::new(PRIV_PWD_NOT_ALLOWED, &[name]));
        }
        (PrivProtocol::None, Secret::Absent) => {}
        (_, Secret::Absent) if !has_priv => {
            return Err(Refusal::new(PRIV_PWD_REQUIRED, &[name]));
        }
        (_, Secret::Absent) => {}
        (_, Secret::Given(t)) => secret("PVYPWD", u.key_type, u.auth.key_len(), t)?,
    }
    let mut warn = Vec::new();
    if let (Secret::Given(a), Secret::Given(p)) = (auth_secret, priv_secret)
        && a == p
    {
        warn.push(Refusal::new(SAME_PASSWORDS, &[name]));
    }
    Ok(warn)
}

/// One password or localized key.
fn secret(kwd: &str, t: KeyType, key_len: usize, text: &str) -> Result<(), Refusal> {
    match t {
        KeyType::NonLocalized if text.chars().count() < MIN_PASSWORD => {
            Err(Refusal::parm(kwd, reason::PASSWORD_SHORT))
        }
        KeyType::NonLocalized => Ok(()),
        KeyType::Localized => match check::hex(text) {
            Some(k) if k.len() == key_len => Ok(()),
            _ => Err(Refusal::parm(kwd, reason::KEY)),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(s: &str) -> Secret {
        Secret::Given(s.into())
    }

    #[test]
    fn secrets() {
        let u = User::new("mon");
        assert_eq!(
            check_secrets(&u, &Secret::Absent, &Secret::Absent, false, false)
                .unwrap_err()
                .id,
            AUTH_PWD_REQUIRED
        );
        assert_eq!(
            check_secrets(&u, &given("abcdefgh"), &Secret::Absent, false, false)
                .unwrap_err()
                .id,
            PRIV_PWD_REQUIRED
        );
        assert_eq!(
            check_secrets(&u, &given("abcdefgh"), &given("abcdefgh"), false, false).unwrap()[0].id,
            SAME_PASSWORDS
        );
        assert_eq!(
            check_secrets(&u, &given("short"), &given("abcdefgh"), false, false).unwrap_err(),
            Refusal::parm("AUTPWD", reason::PASSWORD_SHORT)
        );
        assert!(check_secrets(&u, &Secret::Absent, &Secret::Absent, true, true).is_ok());
        let none = User {
            auth: AuthProtocol::None,
            privacy: PrivProtocol::None,
            ..User::new("anon")
        };
        assert!(check_secrets(&none, &Secret::Absent, &Secret::Absent, false, false).is_ok());
        assert_eq!(
            check_secrets(&none, &given("abcdefgh"), &Secret::Absent, false, false)
                .unwrap_err()
                .id,
            AUTH_PWD_NOT_ALLOWED
        );
        let bad = User {
            auth: AuthProtocol::None,
            ..User::new("x")
        };
        assert_eq!(
            check_secrets(&bad, &Secret::Absent, &Secret::Absent, false, false)
                .unwrap_err()
                .id,
            PRIV_NEEDS_AUTH
        );
        let loc = User {
            key_type: KeyType::Localized,
            auth: AuthProtocol::HmacMd5,
            ..User::new("loc")
        };
        let k = "00112233445566778899AABBCCDDEEFF";
        assert!(check_secrets(&loc, &given(k), &given(k), false, false).is_ok());
        assert_eq!(
            check_secrets(&loc, &given("0011"), &given(k), false, false).unwrap_err(),
            Refusal::parm("AUTPWD", reason::KEY)
        );
    }

    #[test]
    fn levels() {
        assert_eq!(User::new("a").level(), 3);
        let u = User {
            privacy: PrivProtocol::None,
            ..User::new("a")
        };
        assert_eq!(u.level(), 2);
    }
}
