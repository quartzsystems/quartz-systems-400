// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! v3 messages through the USM: authenticated and encrypted on the way
//! out, checked and decrypted on the way in (RFC 3414 3.1 and 3.2).

use super::msg::{self, Message, Scoped, ScopedPdu, UsmParams, V3Message};
use crate::Error;
use crate::usm::{Keys, Level, User};

/// The `reportable` flag.
pub const REPORTABLE: u8 = 4;

/// What a sealed message carries besides its PDU.
#[derive(Clone, Debug)]
pub struct Outgoing<'a> {
    /// The user (its protocols; its name unless `user_name` says otherwise).
    pub user: &'a User,
    /// Its keys for the authoritative engine.
    pub keys: &'a Keys,
    /// The level to send at.
    pub level: Level,
    /// The name sent (normally the user's).
    pub user_name: Vec<u8>,
    /// `msgAuthoritativeEngineID`.
    pub engine_id: Vec<u8>,
    /// `msgAuthoritativeEngineBoots`.
    pub boots: i64,
    /// `msgAuthoritativeEngineTime`.
    pub time: i64,
    /// `msgID`.
    pub msg_id: i64,
    /// `msgMaxSize`.
    pub max_size: i64,
    /// Whether to set `reportable`.
    pub reportable: bool,
    /// The salt: DES takes boots and the low 32 bits, AES all 64.
    pub salt: u64,
    /// `msgPrivacyParameters` sent instead of the salt (a test of the agent).
    pub privacy_override: Option<Vec<u8>>,
}

/// Seals `scoped` as a v3 message.
pub fn seal(o: &Outgoing<'_>, scoped: &ScopedPdu) -> Result<Vec<u8>, Error> {
    let auth = o.level >= Level::AuthNoPriv;
    let privacy = o.level == Level::AuthPriv;
    let mut usm = UsmParams {
        engine_id: o.engine_id.clone(),
        boots: o.boots,
        time: o.time,
        user: o.user_name.clone(),
        auth: if auth {
            vec![0; o.user.auth.mac_len()]
        } else {
            Vec::new()
        },
        privacy: Vec::new(),
    };
    let data = if privacy {
        let salt: [u8; 8] = match o.user.privacy {
            crate::usm::PrivProto::Des => {
                let mut s = [0u8; 8];
                s[..4].copy_from_slice(&(o.boots as u32).to_be_bytes());
                s[4..].copy_from_slice(&(o.salt as u32).to_be_bytes());
                s
            }
            _ => o.salt.to_be_bytes(),
        };
        let plain = msg::encode_scoped(scoped)?;
        let ct = o.user.privacy.encrypt(
            &o.keys.privacy,
            o.boots as u32,
            o.time as u32,
            &salt,
            &plain,
        );
        usm.privacy = o.privacy_override.clone().unwrap_or_else(|| salt.to_vec());
        Scoped::Encrypted(ct)
    } else {
        if let Some(p) = &o.privacy_override {
            usm.privacy.clone_from(p);
        }
        Scoped::Plain(scoped.clone())
    };
    let m = Message::V3(V3Message {
        msg_id: o.msg_id,
        max_size: o.max_size,
        flags: o.level.flags() | if o.reportable { REPORTABLE } else { 0 },
        security_model: 3,
        usm: usm.clone(),
        scoped: data,
    });
    let mut bytes = msg::encode(&m)?;
    if auth {
        let at = auth_offset(&bytes, &usm)?;
        let mac = o.user.auth.mac(&o.keys.auth, &bytes);
        bytes[at..at + mac.len()].copy_from_slice(&mac);
    }
    Ok(bytes)
}

/// Where the zeroed authentication parameters sit in an encoded message.
fn auth_offset(bytes: &[u8], usm: &UsmParams) -> Result<usize, Error> {
    let raw = msg::encode_usm(usm)?;
    let start = find(bytes, &raw)
        .ok_or_else(|| Error::Encode("security parameters not found in the message".into()))?;
    let mut tail = vec![0x04];
    msg::push_len(&mut tail, usm.privacy.len());
    let end = raw.len() - tail.len() - usm.privacy.len();
    Ok(start + end - usm.auth.len())
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Whether the message's digest is right for `keys` (RFC 3414 3.2.6): the
/// digest's bytes are found in the message, zeroed and the HMAC compared.
pub fn verify(bytes: &[u8], user: &User, keys: &Keys, got: &[u8]) -> Result<bool, Error> {
    if got.len() != user.auth.mac_len() {
        return Ok(false);
    }
    let at = find(bytes, got).ok_or_else(|| Error::Decode("digest not in the message".into()))?;
    if find(&bytes[at + 1..], got).is_some() {
        return Err(Error::Decode("digest found twice in the message".into()));
    }
    let mut copy = bytes.to_vec();
    copy[at..at + got.len()].fill(0);
    Ok(user.auth.mac(&keys.auth, &copy) == got)
}

/// A received v3 message, opened.
#[derive(Clone, Debug)]
pub struct Opened {
    /// The message with its data in the clear.
    pub msg: V3Message,
    /// The scoped PDU.
    pub scoped: ScopedPdu,
}

/// Checks and decrypts a v3 message. `keys` gives the user and keys for a
/// user name and engine ID, or `None` when unknown.
pub fn open(
    bytes: &[u8],
    keys: &mut dyn FnMut(&[u8], &[u8]) -> Option<(User, Keys)>,
) -> Result<Opened, Error> {
    let Message::V3(m) = msg::decode(bytes)? else {
        return Err(Error::Decode("not a v3 message".into()));
    };
    let auth = m.flags & 1 != 0;
    let privacy = m.flags & 2 != 0;
    if privacy && !auth {
        return Err(Error::Protocol(
            "msgFlags privacy without authentication".into(),
        ));
    }
    let scoped = if auth {
        let (user, k) = keys(&m.usm.user, &m.usm.engine_id).ok_or_else(|| {
            Error::Protocol(format!(
                "authenticated message for unknown user {}",
                String::from_utf8_lossy(&m.usm.user)
            ))
        })?;
        if !verify(bytes, &user, &k, &m.usm.auth)? {
            return Err(Error::Crypto("wrong digest".into()));
        }
        match &m.scoped {
            Scoped::Plain(s) if !privacy => s.clone(),
            Scoped::Encrypted(ct) if privacy => {
                let plain = user.privacy.decrypt(
                    &k.privacy,
                    m.usm.boots as u32,
                    m.usm.time as u32,
                    &m.usm.privacy,
                    ct,
                )?;
                msg::decode_scoped(&plain)?
            }
            _ => return Err(Error::Protocol("msgFlags disagree with the data".into())),
        }
    } else {
        match &m.scoped {
            Scoped::Plain(s) => s.clone(),
            Scoped::Encrypted(_) => {
                return Err(Error::Protocol(
                    "encrypted data without msgFlags privacy".into(),
                ));
            }
        }
    };
    Ok(Opened { msg: m, scoped })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{Oid, Pdu, PduKind};

    fn scoped() -> ScopedPdu {
        ScopedPdu {
            context_engine_id: b"engine".to_vec(),
            context_name: Vec::new(),
            pdu: Pdu::request(PduKind::Get, 5, &[Oid::parse("1.3.6.1.2.1.1.1.0").unwrap()]),
        }
    }

    #[test]
    fn every_pair_seals_and_opens() {
        let engine = b"\x80\x00\x7e\xd9\x04QS400-TEST".to_vec();
        for u in crate::usm::user::matrix() {
            let k = u.keys(&engine);
            let o = Outgoing {
                user: &u,
                keys: &k,
                level: u.level(),
                user_name: u.name.as_bytes().to_vec(),
                engine_id: engine.clone(),
                boots: 3,
                time: 1000,
                msg_id: 77,
                max_size: 65507,
                reportable: true,
                salt: 0x0102_0304_0506_0708,
                privacy_override: None,
            };
            let b = seal(&o, &scoped()).unwrap();
            let got = open(&b, &mut |_, _| Some((u.clone(), k.clone()))).unwrap();
            assert_eq!(got.scoped, scoped(), "{}", u.name);
            assert_eq!(got.msg.flags & 3, u.level().flags());
            if u.level() >= Level::AuthNoPriv {
                // One flipped bit anywhere fails the digest.
                let mut bad = b.clone();
                let n = bad.len();
                bad[n - 1] ^= 1;
                assert!(open(&bad, &mut |_, _| Some((u.clone(), k.clone()))).is_err());
                // The wrong key fails it too.
                let other = User {
                    auth_pw: "something-else".into(),
                    ..u.clone()
                };
                let ok = other.keys(&engine);
                assert!(open(&b, &mut |_, _| Some((other.clone(), ok.clone()))).is_err());
            }
        }
    }
}
