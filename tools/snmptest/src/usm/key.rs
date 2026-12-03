// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Keys from passwords (RFC 3414 A.2), localized to an engine, and the
//! key extension of draft-blumenthal-aes-usm-04 (Net-SNMP's for AES-192 and
//! AES-256 when the hash is shorter than the cipher's key).

use super::AuthProto;

/// How much of the repeated password is hashed.
const EXPAND: usize = 1_048_576;

/// The user's key `Ku` from a password.
pub fn password_to_key(p: AuthProto, password: &[u8]) -> Vec<u8> {
    p.hash_repeated(password, EXPAND)
}

/// `Kul`: `Ku` localized to an engine, `H(Ku || engineID || Ku)`.
pub fn localize(p: AuthProto, ku: &[u8], engine_id: &[u8]) -> Vec<u8> {
    p.hash(&[ku, engine_id, ku])
}

/// A password's key localized to an engine.
pub fn localized(p: AuthProto, password: &[u8], engine_id: &[u8]) -> Vec<u8> {
    localize(p, &password_to_key(p, password), engine_id)
}

/// Extends `kul` to `need` bytes by appending the hash of everything so far,
/// as often as needed (draft-blumenthal-aes-usm-04 section 3.1.2.1); cut to
/// `need` when longer.
pub fn extend_blumenthal(p: AuthProto, kul: &[u8], need: usize) -> Vec<u8> {
    let mut k = kul.to_vec();
    while k.len() < need {
        let h = p.hash(&[&k]);
        k.extend_from_slice(&h);
    }
    k.truncate(need);
    k
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::target::hex;

    const ENGINE: [u8; 12] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2];

    #[test]
    fn rfc3414_a3_1_md5() {
        let ku = password_to_key(AuthProto::Md5, b"maplesyrup");
        assert_eq!(hex(&ku), "9faf3283884e92834ebc9847d8edd963");
        assert_eq!(
            hex(&localize(AuthProto::Md5, &ku, &ENGINE)),
            "526f5eed9fcce26f8964c2930787d82b"
        );
    }

    #[test]
    fn rfc3414_a3_2_sha() {
        let ku = password_to_key(AuthProto::Sha1, b"maplesyrup");
        assert_eq!(hex(&ku), "9fb5cc0381497b3793528939ff788d5d79145211");
        assert_eq!(
            hex(&localize(AuthProto::Sha1, &ku, &ENGINE)),
            "6695febc9288e36282235fc7151f128497b38f3f"
        );
    }

    #[test]
    fn extension_appends_hashes() {
        let kul = localized(AuthProto::Md5, b"maplesyrup", &ENGINE);
        let k = extend_blumenthal(AuthProto::Md5, &kul, 32);
        assert_eq!(k.len(), 32);
        assert_eq!(&k[..16], &kul[..]);
        assert_eq!(&k[16..], &AuthProto::Md5.hash(&[&kul])[..]);
        // Long enough already: cut only.
        let s = localized(AuthProto::Sha256, b"maplesyrup", &ENGINE);
        assert_eq!(extend_blumenthal(AuthProto::Sha256, &s, 24), s[..24]);
    }
}
