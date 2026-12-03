// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SNMP v3 users' keys (docs/SNMP.md section 3.3): made from the
//! commands' passwords, sealed under the LIC's stash key, localized to
//! the engine ID in effect when the agent asks. A password is never
//! kept: only the key made from it, sealed.

use certs::stash::Sealer;
use snmp::config::user::{AuthProtocol, KeyType, SealedKeys, Secret};

/// The key a password makes for `auth` (`Ku`, RFC 3414 section A.2).
fn password_key(auth: AuthProtocol, password: &[u8]) -> Result<Vec<u8>, KeyError> {
    let p = auth.usm().ok_or(KeyError::NoProtocol)?;
    snmp::usm::key::password_to_key(p, password).map_err(|_| KeyError::Empty)
}

/// `ku` localized to `engine_id` (`Kul`, RFC 3414 section 2.6).
fn localize(auth: AuthProtocol, ku: &[u8], engine_id: &[u8]) -> Option<Vec<u8>> {
    auth.usm()
        .map(|p| snmp::usm::key::localize(p, ku, engine_id))
}

/// Why keys could not be made or opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyError {
    /// The LIC has no stash key.
    NoStash,
    /// A password is empty.
    Empty,
    /// A key for the protocol `*NONE`.
    NoProtocol,
    /// A key given in hexadecimal is not one.
    NotHex,
    /// Sealing or unsealing failed.
    Seal,
}

/// What a key is for.
#[derive(Clone, Copy)]
enum Which {
    Auth,
    Privacy,
}

/// The authenticated data a key is sealed with: the user, which key and
/// the engine ID, so a sealed key moved to another user, key or engine
/// does not open.
fn aad(user: &str, which: Which, engine_id: &[u8]) -> Vec<u8> {
    let mut v = b"QS400-SNMP-USM\0".to_vec();
    v.extend_from_slice(user.as_bytes());
    v.push(0);
    v.push(match which {
        Which::Auth => b'A',
        Which::Privacy => b'P',
    });
    v.extend_from_slice(engine_id);
    v
}

/// One key from a command's secret: the hexadecimal key as given, or
/// the key the password makes. `None` for no secret.
fn key_of(
    key_type: KeyType,
    auth: AuthProtocol,
    secret: &Secret,
) -> Result<Option<Vec<u8>>, KeyError> {
    let Secret::Given(text) = secret else {
        return Ok(None);
    };
    match key_type {
        KeyType::Localized => snmp::config::check::hex(text)
            .map(Some)
            .ok_or(KeyError::NotHex),
        KeyType::NonLocalized => password_key(auth, text.as_bytes()).map(Some),
    }
}

/// The user's keys after a command: the secrets given made into keys and
/// sealed, a key not given kept from `old`. Localized keys are kept
/// with `engine_id`, keys from passwords with none (they are localized
/// when the agent asks). When the key type changes or a protocol is
/// `*NONE`, the old keys go.
///
/// # Errors
/// No stash key, an empty password, or a seal failure.
#[allow(clippy::too_many_arguments)] // the command's values, one each
pub fn make(
    sealer: &dyn Sealer,
    user: &str,
    auth: AuthProtocol,
    has_privacy: bool,
    key_type: KeyType,
    secrets: (&Secret, &Secret),
    engine_id: &[u8],
    old: &SealedKeys,
) -> Result<SealedKeys, KeyError> {
    let a = key_of(key_type, auth, secrets.0)?;
    let p = key_of(key_type, auth, secrets.1)?;
    let bound = match key_type {
        KeyType::Localized => engine_id.to_vec(),
        KeyType::NonLocalized => Vec::new(),
    };
    // A kept key must have been made the same way.
    let same_kind = old.engine_id == bound;
    let mut out = SealedKeys {
        generation: sealer.generation(),
        engine_id: bound.clone(),
        auth: Vec::new(),
        privacy: Vec::new(),
    };
    let seal = |which, k: &[u8]| {
        sealer
            .seal(&aad(user, which, &bound), k)
            .map_err(|_| KeyError::Seal)
    };
    // A kept key sealed under an older generation is sealed again.
    let reseal = |which, s: &[u8]| -> Result<Vec<u8>, KeyError> {
        let plain = sealer
            .unseal(&aad(user, which, &old.engine_id), s)
            .map_err(|_| KeyError::Seal)?;
        seal(which, &plain)
    };
    if auth != AuthProtocol::None {
        out.auth = match (&a, same_kind && !old.auth.is_empty()) {
            (Some(k), _) => seal(Which::Auth, k)?,
            (None, true) => reseal(Which::Auth, &old.auth)?,
            (None, false) => Vec::new(),
        };
        if has_privacy {
            out.privacy = match (&p, same_kind && !old.privacy.is_empty()) {
                (Some(k), _) => seal(Which::Privacy, k)?,
                (None, true) => reseal(Which::Privacy, &old.privacy)?,
                (None, false) => Vec::new(),
            };
        }
    }
    Ok(out)
}

/// Whether the kept keys would stand for a command that gives none:
/// (authentication, privacy).
#[must_use]
pub fn standing(keys: &SealedKeys, key_type: KeyType, engine_id: &[u8]) -> (bool, bool) {
    let same = match key_type {
        KeyType::Localized => keys.engine_id == engine_id,
        KeyType::NonLocalized => keys.engine_id.is_empty(),
    };
    (
        same && !keys.auth.is_empty(),
        same && !keys.privacy.is_empty(),
    )
}

/// A user's keys as the agent takes them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentKeys {
    /// The authentication key localized to the engine; empty without.
    pub auth: Vec<u8>,
    /// The privacy key localized to the engine; empty without.
    pub privacy: Vec<u8>,
    /// The keys before localization (`Ku`), for a peer's engine (an
    /// inform's receiver, a trap's sender); empty for `*LOCALIZED` keys.
    pub master: (Vec<u8>, Vec<u8>),
}

/// The user's keys localized to `engine_id`, as the agent takes them;
/// `None` when they are localized to another engine ID.
///
/// # Errors
/// A sealed key does not open.
pub fn agent_keys(
    sealer: &dyn Sealer,
    user: &str,
    auth: AuthProtocol,
    keys: &SealedKeys,
    engine_id: &[u8],
) -> Result<Option<AgentKeys>, KeyError> {
    if !keys.engine_id.is_empty() && keys.engine_id != engine_id {
        return Ok(None);
    }
    let open = |which, s: &[u8]| -> Result<Vec<u8>, KeyError> {
        if s.is_empty() {
            return Ok(Vec::new());
        }
        sealer
            .unseal(&aad(user, which, &keys.engine_id), s)
            .map_err(|_| KeyError::Seal)
    };
    let a = open(Which::Auth, &keys.auth)?;
    let p = open(Which::Privacy, &keys.privacy)?;
    if !keys.engine_id.is_empty() {
        return Ok(Some(AgentKeys {
            auth: a,
            privacy: p,
            master: (Vec::new(), Vec::new()),
        }));
    }
    let local = |k: &[u8]| -> Result<Vec<u8>, KeyError> {
        if k.is_empty() {
            Ok(Vec::new())
        } else {
            localize(auth, k, engine_id).ok_or(KeyError::NoProtocol)
        }
    };
    Ok(Some(AgentKeys {
        auth: local(&a)?,
        privacy: local(&p)?,
        master: (a, p),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use certs::stash::KeySealer;

    fn given(s: &str) -> Secret {
        Secret::Given(s.into())
    }

    #[test]
    fn passwords_are_localized_when_asked() {
        let sl = KeySealer::for_tests();
        let k = make(
            &sl,
            "mon",
            AuthProtocol::HmacMd5,
            true,
            KeyType::NonLocalized,
            (&given("maplesyrup"), &given("password2")),
            b"ENGINE",
            &SealedKeys::default(),
        )
        .unwrap();
        assert!(k.engine_id.is_empty());
        assert!(!k.auth.windows(10).any(|w| w == b"maplesyrup"));
        // RFC 3414 A.3.1: "maplesyrup" with MD5, localized to
        // 000000000000000000000002.
        let engine = [0u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2];
        let got = agent_keys(&sl, "mon", AuthProtocol::HmacMd5, &k, &engine)
            .unwrap()
            .unwrap();
        assert_eq!(
            got.auth,
            [
                0x52, 0x6f, 0x5e, 0xed, 0x9f, 0xcc, 0xe2, 0x6f, 0x89, 0x64, 0xc2, 0x93, 0x07, 0x87,
                0xd8, 0x2b
            ]
        );
        assert_eq!(got.master.0.len(), 16);
        assert_eq!(got.privacy.len(), 16);
        // Another user's name does not open them.
        assert!(agent_keys(&sl, "other", AuthProtocol::HmacMd5, &k, &engine).is_err());
    }

    #[test]
    fn localized_keys_stand_for_their_engine_only() {
        let sl = KeySealer::for_tests();
        let k = make(
            &sl,
            "loc",
            AuthProtocol::HmacMd5,
            false,
            KeyType::Localized,
            (&given("00112233445566778899AABBCCDDEEFF"), &Secret::Absent),
            b"ENGINE",
            &SealedKeys::default(),
        )
        .unwrap();
        assert_eq!(standing(&k, KeyType::Localized, b"ENGINE"), (true, false));
        assert_eq!(standing(&k, KeyType::Localized, b"OTHER"), (false, false));
        let got = agent_keys(&sl, "loc", AuthProtocol::HmacMd5, &k, b"ENGINE")
            .unwrap()
            .unwrap();
        assert_eq!(got.auth.len(), 16);
        assert!(got.privacy.is_empty());
        assert!(got.master.0.is_empty());
        assert_eq!(
            agent_keys(&sl, "loc", AuthProtocol::HmacMd5, &k, b"OTHER").unwrap(),
            None
        );
        // A change that gives no key keeps the old one.
        let k2 = make(
            &sl,
            "loc",
            AuthProtocol::HmacMd5,
            false,
            KeyType::Localized,
            (&Secret::Absent, &Secret::Absent),
            b"ENGINE",
            &k,
        )
        .unwrap();
        assert!(!k2.auth.is_empty());
    }
}
