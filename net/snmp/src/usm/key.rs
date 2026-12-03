// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Keys: from a password (RFC 3414 §A.2), localized to an engine
//! (§A.2.2), extended for AES-192/256, and the digests behind them.

use hmac::{Hmac, KeyInit, Mac};
use sha2::Digest;

use super::proto::{AuthProtocol, PrivProtocol};

/// The shortest password RFC 3414 §11.2 lets a key come from.
pub const MIN_PASSWORD: usize = 8;

/// The password is empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a key needs a password of at least one character")]
pub struct EmptyPassword;

/// The digest of the concatenated `parts`.
#[must_use]
pub fn digest(p: AuthProtocol, parts: &[&[u8]]) -> Vec<u8> {
    fn d<D: Digest>(parts: &[&[u8]]) -> Vec<u8> {
        let mut h = D::new();
        for x in parts {
            h.update(x);
        }
        h.finalize().to_vec()
    }
    match p {
        AuthProtocol::Md5 => d::<md5::Md5>(parts),
        AuthProtocol::Sha1 => d::<sha1::Sha1>(parts),
        AuthProtocol::Sha224 => d::<sha2::Sha224>(parts),
        AuthProtocol::Sha256 => d::<sha2::Sha256>(parts),
        AuthProtocol::Sha384 => d::<sha2::Sha384>(parts),
        AuthProtocol::Sha512 => d::<sha2::Sha512>(parts),
    }
}

/// The HMAC of `data` under `key`, truncated to the protocol's
/// [`AuthProtocol::mac_len`].
#[must_use]
pub fn mac(p: AuthProtocol, key: &[u8], data: &[u8]) -> Vec<u8> {
    fn m<M: Mac + KeyInit>(key: &[u8], data: &[u8]) -> Vec<u8> {
        // HMAC takes a key of any length.
        let mut h = <M as KeyInit>::new_from_slice(key).expect("HMAC takes any key");
        h.update(data);
        h.finalize().into_bytes().to_vec()
    }
    let mut out = match p {
        AuthProtocol::Md5 => m::<Hmac<md5::Md5>>(key, data),
        AuthProtocol::Sha1 => m::<Hmac<sha1::Sha1>>(key, data),
        AuthProtocol::Sha224 => m::<Hmac<sha2::Sha224>>(key, data),
        AuthProtocol::Sha256 => m::<Hmac<sha2::Sha256>>(key, data),
        AuthProtocol::Sha384 => m::<Hmac<sha2::Sha384>>(key, data),
        AuthProtocol::Sha512 => m::<Hmac<sha2::Sha512>>(key, data),
    };
    out.truncate(p.mac_len());
    out
}

/// `Ku`: the digest of 1 MiB of the password repeated (RFC 3414 §A.2.1,
/// for every hash as RFC 7860 §9.3 says).
///
/// # Errors
/// [`EmptyPassword`].
pub fn password_to_key(p: AuthProtocol, password: &[u8]) -> Result<Vec<u8>, EmptyPassword> {
    fn d<D: Digest>(pw: &[u8]) -> Vec<u8> {
        let mut h = D::new();
        let mut buf = [0u8; 64];
        let mut i = 0;
        for _ in 0..(1_048_576 / 64) {
            for b in &mut buf {
                *b = pw[i % pw.len()];
                i += 1;
            }
            h.update(buf);
        }
        h.finalize().to_vec()
    }
    if password.is_empty() {
        return Err(EmptyPassword);
    }
    Ok(match p {
        AuthProtocol::Md5 => d::<md5::Md5>(password),
        AuthProtocol::Sha1 => d::<sha1::Sha1>(password),
        AuthProtocol::Sha224 => d::<sha2::Sha224>(password),
        AuthProtocol::Sha256 => d::<sha2::Sha256>(password),
        AuthProtocol::Sha384 => d::<sha2::Sha384>(password),
        AuthProtocol::Sha512 => d::<sha2::Sha512>(password),
    })
}

/// `Kul`: `Ku` localized to an engine, `H(Ku | engineID | Ku)`.
#[must_use]
pub fn localize(p: AuthProtocol, ku: &[u8], engine_id: &[u8]) -> Vec<u8> {
    digest(p, &[ku, engine_id, ku])
}

/// A localized privacy key cut or extended to what `privacy` uses.
/// Shorter keys (AES-192/256 under a short hash) grow as
/// draft-blumenthal-aes-usm-04 §3.1.2.1 says: `K = K | H(K)` until long
/// enough, then cut.
#[must_use]
pub fn privacy_key(auth: AuthProtocol, privacy: PrivProtocol, kul: &[u8]) -> Vec<u8> {
    let need = privacy.key_len();
    let mut k = kul.to_vec();
    while k.len() < need {
        let h = digest(auth, &[&k]);
        k.extend_from_slice(&h);
    }
    k.truncate(need);
    k
}
