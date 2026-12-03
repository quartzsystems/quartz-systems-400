// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A v3 user as the command line names it, and its keys for one engine.

use super::{AuthProto, PrivProto, key};
use crate::Error;

/// A security level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// `noAuthNoPriv`.
    NoAuthNoPriv,
    /// `authNoPriv`.
    AuthNoPriv,
    /// `authPriv`.
    AuthPriv,
}

impl Level {
    /// The `msgFlags` bits of the level (without `reportable`).
    pub fn flags(self) -> u8 {
        match self {
            Level::NoAuthNoPriv => 0,
            Level::AuthNoPriv => 1,
            Level::AuthPriv => 3,
        }
    }

    /// Net-SNMP's name.
    pub fn name(self) -> &'static str {
        match self {
            Level::NoAuthNoPriv => "noAuthNoPriv",
            Level::AuthNoPriv => "authNoPriv",
            Level::AuthPriv => "authPriv",
        }
    }
}

/// A user: name, protocols and passwords.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    /// `usmUserName`.
    pub name: String,
    /// The authentication protocol.
    pub auth: AuthProto,
    /// Its password.
    pub auth_pw: String,
    /// The privacy protocol.
    pub privacy: PrivProto,
    /// Its password.
    pub priv_pw: String,
}

/// A user's keys localized to one engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keys {
    /// The authentication key.
    pub auth: Vec<u8>,
    /// The privacy key, extended to the cipher's length when needed.
    pub privacy: Vec<u8>,
}

impl User {
    /// A user with no authentication.
    pub fn no_auth(name: &str) -> User {
        User {
            name: name.into(),
            auth: AuthProto::None,
            auth_pw: String::new(),
            privacy: PrivProto::None,
            priv_pw: String::new(),
        }
    }

    /// Parses `NAME[:AUTH:AUTHPW[:PRIV:PRIVPW]]`.
    pub fn parse(spec: &str) -> Result<User, Error> {
        let f: Vec<&str> = spec.splitn(5, ':').collect();
        let bad = || Error::Usage(format!("user {spec}: NAME[:AUTH:AUTHPW[:PRIV:PRIVPW]]"));
        let name = (*f.first().ok_or_else(bad)?).to_string();
        if name.is_empty() {
            return Err(bad());
        }
        let mut u = User::no_auth(&name);
        match f.len() {
            1 => {}
            3 | 5 => {
                u.auth = AuthProto::parse(f[1])?;
                u.auth_pw = f[2].into();
                if f.len() == 5 {
                    u.privacy = PrivProto::parse(f[3])?;
                    u.priv_pw = f[4].into();
                }
            }
            _ => return Err(bad()),
        }
        if u.auth == AuthProto::None && u.privacy != PrivProto::None {
            return Err(Error::Usage(format!(
                "user {name}: privacy needs authentication"
            )));
        }
        Ok(u)
    }

    /// The highest level the user can use.
    pub fn level(&self) -> Level {
        match (self.auth, self.privacy) {
            (AuthProto::None, _) => Level::NoAuthNoPriv,
            (_, PrivProto::None) => Level::AuthNoPriv,
            _ => Level::AuthPriv,
        }
    }

    /// The keys for an engine (each a megabyte of hashing).
    pub fn keys(&self, engine_id: &[u8]) -> Keys {
        let auth = if self.auth == AuthProto::None {
            Vec::new()
        } else {
            key::localized(self.auth, self.auth_pw.as_bytes(), engine_id)
        };
        let privacy = if self.privacy == PrivProto::None {
            Vec::new()
        } else {
            let k = key::localized(self.auth, self.priv_pw.as_bytes(), engine_id);
            key::extend_blumenthal(self.auth, &k, self.privacy.key_len())
        };
        Keys { auth, privacy }
    }

    /// Its spec as [`User::parse`] reads it.
    pub fn spec(&self) -> String {
        match self.level() {
            Level::NoAuthNoPriv => self.name.clone(),
            Level::AuthNoPriv => format!("{}:{}:{}", self.name, self.auth.name(), self.auth_pw),
            Level::AuthPriv => format!(
                "{}:{}:{}:{}:{}",
                self.name,
                self.auth.name(),
                self.auth_pw,
                self.privacy.name(),
                self.priv_pw
            ),
        }
    }
}

/// The users the `v3` suite expects by default: one without authentication
/// and one for every authentication and privacy pair, each named for its
/// protocols (`STMD5`, `STSHA256AES192`), with passwords made from the name.
pub fn matrix() -> Vec<User> {
    let mut v = vec![User::no_auth("STNOAUTH")];
    for a in AuthProto::ALL {
        for p in std::iter::once(PrivProto::None).chain(PrivProto::ALL) {
            let mut name = format!("ST{}", a.name().to_ascii_uppercase());
            if p != PrivProto::None {
                name.push_str(&p.name().to_ascii_uppercase());
            }
            let lower = name.to_ascii_lowercase();
            v.push(User {
                auth: a,
                auth_pw: format!("auth-{lower}"),
                privacy: p,
                priv_pw: if p == PrivProto::None {
                    String::new()
                } else {
                    format!("priv-{lower}")
                },
                name,
            });
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_specs() {
        let u = User::parse("bob:sha256:secret12:aes192:other123").unwrap();
        assert_eq!(u.auth, AuthProto::Sha256);
        assert_eq!(u.privacy, PrivProto::Aes192);
        assert_eq!(u.level(), Level::AuthPriv);
        assert_eq!(User::parse(&u.spec()).unwrap(), u);
        assert_eq!(User::parse("x").unwrap().level(), Level::NoAuthNoPriv);
        assert_eq!(User::parse("x:md5:p:des:c:d").unwrap().priv_pw, "c:d");
        assert!(User::parse("x:md5").is_err());
        assert!(User::parse(":md5:a").is_err());
        assert!(User::parse("x:none::des:p").is_err());
    }

    #[test]
    fn matrix_names() {
        let m = matrix();
        assert_eq!(m.len(), 1 + 6 * 5);
        assert!(m.iter().any(|u| u.name == "STSHA512AES256"));
        assert!(m.iter().all(|u| u.name.len() <= 32));
    }

    #[test]
    fn keys_have_cipher_length() {
        let u = User::parse("u:md5:maplesyrup:aes256:maplesyrup").unwrap();
        let k = u.keys(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2]);
        assert_eq!(k.auth.len(), 16);
        assert_eq!(k.privacy.len(), 32);
        assert_eq!(k.privacy[..16], k.auth[..]);
    }
}
