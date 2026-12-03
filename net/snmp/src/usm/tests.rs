// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! USM's known answers and processing.
//!
//! RFC 3414 §A.3.1 and §A.3.2 give the MD5 and SHA-1 keys of
//! "maplesyrup" and the engine `00..02`. The SHA-2 keys, the HMACs, the
//! extended keys and the AES and DES ciphertexts were computed with
//! Python 3.13's `hashlib` and `hmac` and pyca/cryptography 46 (AES in
//! CFB mode, DES as single-key TripleDES in CBC mode) following the same
//! RFC steps, independently of this crate. The block ciphers' modes are
//! also checked against NIST SP 800-38A §F.3 (CFB128) and FIPS 81
//! appendix C (DES-CBC).

use super::key::{localize, mac, password_to_key, privacy_key};
use super::privacy::{aes_cfb, decrypt, encrypt};
use super::*;
use crate::msg::{ScopedPdu, V3Message};
use crate::pdu::{Pdu, PduType};
use crate::value::{Value, VarBind};

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

const ENGINE: &str = "000000000000000000000002";

/// (protocol, Ku, Kul, HMAC of "QS/400 USM" under Kul).
const KEYS: [(AuthProtocol, &str, &str, &str); 6] = [
    (
        AuthProtocol::Md5,
        "9faf3283884e92834ebc9847d8edd963",
        "526f5eed9fcce26f8964c2930787d82b",
        "3f0b88d571bd7cc43b95fdaa",
    ),
    (
        AuthProtocol::Sha1,
        "9fb5cc0381497b3793528939ff788d5d79145211",
        "6695febc9288e36282235fc7151f128497b38f3f",
        "9f1d1f451f7b86bf088e0066",
    ),
    (
        AuthProtocol::Sha224,
        "282a5867ee9aac639ad59df9572c7d3ac0fbc13a905b6df07dbbf00b",
        "0bd8827c6e29f8065e08e09237f177e410f69b90e1782be682075674",
        "fb36edc2b7c7ff75c0c64240c7554a4d",
    ),
    (
        AuthProtocol::Sha256,
        "ab51014d1e077f6017df2b12bee5f5aa72993177e9bb569c4dff5a4ca0b4afac",
        "8982e0e549e866db361a6b625d84cccc11162d453ee8ce3a6445c2d6776f0f8b",
        "b4594635bde7da1e994858be513d2429649407387c1ade26",
    ),
    (
        AuthProtocol::Sha384,
        "e06eccdf2c68a06ed034723c9c26e0db3b669e1e2efed49150b55377a2e98f383c86fb836857444654b287c93f51ff64",
        "3b298f16164a11184279d5432bf169e2d2a48307de02b3d3f7e2b4f36eb6f0455a53689a3937eea07319a633d2ccba78",
        "3bd038e30a62907241d459dc1360b8e945e8b1b55f4bf2e88e7356f37ae5074e",
    ),
    (
        AuthProtocol::Sha512,
        "7e4396de5aadc77be853819b98c9406265b3a9c37cc3176569847a4e4f6fba63dd3a73d04924d31a63f95a601f9385af6be4ed1b37f87d040f7c6ed6f8d38a91",
        "22a5a36cedfcc085807a128d7bc6c2382167ad6c0dbc5fdff856740f3d84c099ad1ea87a8db096714d9788bd544047c9021e4229ce27e4c0a69250adfcffbb0b",
        "b604502de064363dbcb79ed5e4bcf3e43c6a60702a598799c41f84a90486a33f66a637fe7d2a21c81c3e33132cd61f57",
    ),
];

#[test]
fn password_to_key_and_localization() {
    for (p, ku, kul, m) in KEYS {
        let k = password_to_key(p, b"maplesyrup").unwrap();
        assert_eq!(k, hex(ku), "{p:?}");
        let l = localize(p, &k, &hex(ENGINE));
        assert_eq!(l, hex(kul), "{p:?}");
        assert_eq!(mac(p, &l, b"QS/400 USM"), hex(m), "{p:?}");
        assert_eq!(p.key_len(), l.len());
        assert_eq!(AuthProtocol::from_oid(&p.oid()), Some(p));
    }
    assert!(password_to_key(AuthProtocol::Md5, b"").is_err());
}

#[test]
fn privacy_keys_extend_as_blumenthal_says() {
    let md5 = hex(KEYS[0].2);
    let sha1 = hex(KEYS[1].2);
    let sha256 = hex(KEYS[3].2);
    assert_eq!(
        privacy_key(AuthProtocol::Sha1, PrivProtocol::Aes256, &sha1),
        hex("6695febc9288e36282235fc7151f128497b38f3f505e07eb9af25568fa1f5dbe")
    );
    assert_eq!(
        privacy_key(AuthProtocol::Md5, PrivProtocol::Aes192, &md5),
        hex("526f5eed9fcce26f8964c2930787d82bfa24a92467426c2f")
    );
    assert_eq!(
        privacy_key(AuthProtocol::Sha1, PrivProtocol::Aes192, &sha1),
        hex("6695febc9288e36282235fc7151f128497b38f3f505e07eb")
    );
    assert_eq!(
        privacy_key(AuthProtocol::Sha256, PrivProtocol::Aes256, &sha256),
        sha256
    );
    assert_eq!(
        privacy_key(AuthProtocol::Sha1, PrivProtocol::Des, &sha1),
        sha1[..16]
    );
}

#[test]
fn cipher_modes_match_nist_and_fips() {
    // SP 800-38A F.3.13, CFB128-AES128.Encrypt, the first two blocks.
    let mut d = hex("6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51");
    let iv: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f").try_into().unwrap();
    aes_cfb(&hex("2b7e151628aed2a6abf7158809cf4f3c"), iv, &mut d, true);
    assert_eq!(
        d,
        hex("3b3fd92eb72dad20333449f8e83cfb4ac8a64537a0b3a93fcde3cdad9f1ce58b")
    );
    // FIPS 81 C: DES-CBC of "Now is the time for all ". The key's second
    // half is the pre-IV, and a zero salt leaves it the IV.
    let key = hex("0123456789abcdef1234567890abcdef");
    let c = encrypt(
        PrivProtocol::Des,
        &key,
        0,
        0,
        [0; 8],
        b"Now is the time for all ",
    );
    assert_eq!(c, hex("e5c7cdde872bf27c43e934008c389c0f683788499a7c05f6"));
}

#[test]
fn usm_privacy_known_answers() {
    let plain: Vec<u8> = (0..37).collect();
    let sha1 = hex(KEYS[1].2);
    let salt = hex("0102030405060708");
    for (p, want) in [
        (
            PrivProtocol::Aes128,
            "975caae903580371d59b5ba20182f92b45426ffb57419eae5887b89b417be9f741870f2b6d",
        ),
        (
            PrivProtocol::Aes192,
            "94b8778b494b3ee4bbbf64af2732a6a16aa40bb67ff439bf600a1f56f370a8e9701633b224",
        ),
        (
            PrivProtocol::Aes256,
            "665dff44d3a09a02ecda50d073fad377a80d165ca959ee5dcd75b395316d2628aabc22b02e",
        ),
    ] {
        let k = privacy_key(AuthProtocol::Sha1, p, &sha1);
        let c = encrypt(p, &k, 7, 1234, salt.clone().try_into().unwrap(), &plain);
        assert_eq!(c, hex(want), "{p:?}");
        assert_eq!(decrypt(p, &k, 7, 1234, &salt, &c).unwrap(), plain);
    }
    // DES: the salt is boots 7, then the counter 0x01020304.
    let md5 = hex(KEYS[0].2);
    let mut s = Salt::starting(7, 0x0102_0303 << 32);
    let salt = s.next(PrivProtocol::Des);
    assert_eq!(salt, [0, 0, 0, 7, 1, 2, 3, 4]);
    let c = encrypt(PrivProtocol::Des, &md5, 0, 0, salt, &plain);
    assert_eq!(
        c,
        hex("5ac51075497db5810934478048a0d3cbc6210f33650bf74153ac2d802f1fde1a7132fdae54adaf6d")
    );
    let back = decrypt(PrivProtocol::Des, &md5, 0, 0, &salt, &c).unwrap();
    assert_eq!(&back[..37], &plain[..]);
    assert!(decrypt(PrivProtocol::Des, &md5, 0, 0, &salt, &c[..39]).is_err());
    assert!(decrypt(PrivProtocol::Des, &md5, 0, 0, &salt[..7], &c).is_err());
}

fn agent() -> EngineState {
    EngineState {
        id: hex("80007ed90451533430302d54455354"),
        boots: 3,
        time: 5000,
    }
}

fn users_for(engine: Vec<u8>) -> impl Fn(&[u8], &[u8]) -> Option<UsmUser> {
    move |e: &[u8], n: &[u8]| {
        if e != engine.as_slice() {
            return None;
        }
        match n {
            b"none" => Some(UsmUser::no_auth(n)),
            b"md5des" => UsmUser::from_passwords(
                n,
                Some((AuthProtocol::Md5, b"authpass1")),
                Some((PrivProtocol::Des, b"privpass1")),
                e,
            )
            .ok(),
            b"auth" => {
                UsmUser::from_passwords(n, Some((AuthProtocol::Sha256, b"authpass1")), None, e).ok()
            }
            _ => None,
        }
    }
}

fn get(id: i32) -> ScopedPdu {
    ScopedPdu {
        context_engine_id: agent().id,
        context_name: b"ctx".to_vec(),
        pdu: Pdu::new(
            PduType::Get,
            id,
            vec![VarBind::null("1.3.6.1.2.1.1.5.0".parse().unwrap())],
        ),
    }
}

fn send(user: &UsmUser, level: SecurityLevel, engine: &EngineState) -> Vec<u8> {
    secure(
        &Outgoing {
            msg_id: 77,
            max_size: 1500,
            level,
            user,
            engine,
            scoped: &get(5),
        },
        &mut Salt::starting(1, 42),
    )
    .unwrap()
}

fn usm_err(r: Result<Incoming, InError>) -> Box<UsmFailure> {
    match r {
        Err(InError::Usm(f)) => f,
        other => panic!("{other:?}"),
    }
}

#[test]
fn every_protocol_pair_round_trips() {
    let a = agent();
    for ap in proto::AUTH_PROTOCOLS {
        for pp in proto::PRIV_PROTOCOLS {
            let u = UsmUser::from_passwords(
                b"u",
                Some((ap, b"authpassword")),
                Some((pp, b"privpassword")),
                &a.id,
            )
            .unwrap();
            let u2 = u.clone();
            let lookup = move |_: &[u8], _: &[u8]| Some(u2.clone());
            for level in [
                SecurityLevel::NoAuthNoPriv,
                SecurityLevel::AuthNoPriv,
                SecurityLevel::AuthPriv,
            ] {
                let raw = send(&u, level, &a);
                let inc = process_incoming(&raw, &a, &lookup, Role::Authoritative).unwrap();
                assert_eq!(inc.level, level);
                assert_eq!(inc.scoped, get(5), "{ap:?} {pp:?} {level:?}");
                // The response goes back at the same level and decodes
                // at the manager.
                let resp = inc
                    .respond(
                        Pdu::response(5, crate::pdu::ErrorStatus::NoError, 0, vec![]),
                        &a,
                        65_507,
                        &mut Salt::starting(3, 9),
                    )
                    .unwrap();
                let mut cache = TimeCache::new();
                let back = process_incoming(
                    &resp,
                    &EngineState::default(),
                    &lookup,
                    Role::NonAuthoritative(&mut cache),
                )
                .unwrap();
                assert_eq!(back.scoped.pdu.kind, PduType::Response);
                assert_eq!(back.header.msg_id, 77);
                assert!(!back.header.flags.reportable);
            }
        }
    }
}

#[test]
fn tampering_is_a_wrong_digest() {
    let a = agent();
    let users = users_for(a.id.clone());
    let u = users(&a.id, b"md5des").unwrap();
    let mut raw = send(&u, SecurityLevel::AuthPriv, &a);
    let n = raw.len();
    raw[n - 1] ^= 1;
    let f = usm_err(process_incoming(&raw, &a, &users, Role::Authoritative));
    assert_eq!(f.error, UsmError::WrongDigest);
    // A digest of the wrong length.
    let (mut m, _) =
        V3Message::decode_with_offset(&send(&u, SecurityLevel::AuthNoPriv, &a)).unwrap();
    let (mut p, _) = UsmParams::decode(&m.security_parameters, 0).unwrap();
    p.auth.pop();
    m.security_parameters = p.encode();
    let f = usm_err(process_incoming(
        &m.encode(),
        &a,
        &users,
        Role::Authoritative,
    ));
    assert_eq!(f.error, UsmError::WrongDigest);
}

#[test]
fn time_window_and_its_report() {
    let a = agent();
    let users = users_for(a.id.clone());
    let u = users(&a.id, b"auth").unwrap();
    let stale = EngineState {
        time: a.time - 151,
        ..a.clone()
    };
    let raw = send(&u, SecurityLevel::AuthNoPriv, &stale);
    let f = usm_err(process_incoming(&raw, &a, &users, Role::Authoritative));
    assert_eq!(f.error, UsmError::NotInTimeWindow);
    let report = f.report(1, &a, 65_507, &mut Salt::starting(3, 1)).unwrap();
    // The manager takes the authenticated Report and its clock.
    let mut cache = TimeCache::new();
    let inc = process_incoming(
        &report,
        &EngineState::default(),
        &users,
        Role::NonAuthoritative(&mut cache),
    )
    .unwrap();
    assert_eq!(inc.level, SecurityLevel::AuthNoPriv);
    assert_eq!(inc.scoped.pdu.kind, PduType::Report);
    assert_eq!(inc.scoped.pdu.request_id, 5);
    assert_eq!(
        UsmError::from_stats_oid(&inc.scoped.pdu.varbinds[0].oid),
        Some(UsmError::NotInTimeWindow)
    );
    assert_eq!(inc.scoped.pdu.varbinds[0].value, Value::Counter32(1));
    assert_eq!(cache.get(&a.id).map(|(b, _)| b), Some(3));
    // Boots that differ are out of the window too.
    let other = EngineState {
        boots: 2,
        ..a.clone()
    };
    let f = usm_err(process_incoming(
        &send(&u, SecurityLevel::AuthNoPriv, &other),
        &a,
        &users,
        Role::Authoritative,
    ));
    assert_eq!(f.error, UsmError::NotInTimeWindow);
}

#[test]
fn discovery_gets_the_engine_id() {
    let a = agent();
    let users = users_for(a.id.clone());
    let nobody = UsmUser::no_auth(b"");
    let raw = send(
        &nobody,
        SecurityLevel::NoAuthNoPriv,
        &EngineState::default(),
    );
    let f = usm_err(process_incoming(&raw, &a, &users, Role::Authoritative));
    assert_eq!(f.error, UsmError::UnknownEngineId);
    assert_eq!(f.error.stats_oid().to_string(), "1.3.6.1.6.3.15.1.1.4.0");
    let report = f.report(9, &a, 65_507, &mut Salt::starting(3, 1)).unwrap();
    let any = |_: &[u8], n: &[u8]| Some(UsmUser::no_auth(n));
    let mut cache = TimeCache::new();
    let inc = process_incoming(
        &report,
        &EngineState::default(),
        &any,
        Role::NonAuthoritative(&mut cache),
    )
    .unwrap();
    assert_eq!(inc.params.engine_id, a.id);
    assert_eq!((inc.params.boots, inc.params.time), (3, 5000));
    assert_eq!(inc.scoped.context_engine_id, a.id);
    // Not reportable: no Report.
    let mut m = V3Message::decode(&raw).unwrap();
    m.header.flags.reportable = false;
    let f = usm_err(process_incoming(
        &m.encode(),
        &a,
        &users,
        Role::Authoritative,
    ));
    assert!(
        f.report(10, &a, 65_507, &mut Salt::starting(3, 1))
            .is_none()
    );
}

#[test]
fn users_and_levels() {
    let a = agent();
    let users = users_for(a.id.clone());
    let ghost = UsmUser::from_passwords(
        b"ghost",
        Some((AuthProtocol::Md5, b"whatever1")),
        None,
        &a.id,
    )
    .unwrap();
    let f = usm_err(process_incoming(
        &send(&ghost, SecurityLevel::AuthNoPriv, &a),
        &a,
        &users,
        Role::Authoritative,
    ));
    assert_eq!(f.error, UsmError::UnknownUserName);
    // "none" has no keys; a message claiming authentication.
    let fake = UsmUser {
        name: b"none".to_vec(),
        ..ghost
    };
    let f = usm_err(process_incoming(
        &send(&fake, SecurityLevel::AuthNoPriv, &a),
        &a,
        &users,
        Role::Authoritative,
    ));
    assert_eq!(f.error, UsmError::UnsupportedSecLevel);
    // Sending above the user's level is refused.
    assert_eq!(
        secure(
            &Outgoing {
                msg_id: 1,
                max_size: 484,
                level: SecurityLevel::AuthPriv,
                user: &users(&a.id, b"auth").unwrap(),
                engine: &a,
                scoped: &get(1),
            },
            &mut Salt::starting(0, 0)
        ),
        Err(UsmError::UnsupportedSecLevel)
    );
    assert_eq!(
        UsmUser::from_passwords(b"x", None, Some((PrivProtocol::Des, b"privpass1")), &a.id),
        Err(KeyError::PrivacyWithoutAuth)
    );
    assert_eq!(
        UsmUser::from_localized(&[b'x'; 33], None, None),
        Err(KeyError::NameLength)
    );
}

#[test]
fn bad_ciphertext_is_a_decryption_error() {
    let a = agent();
    let users = users_for(a.id.clone());
    let u = users(&a.id, b"md5des").unwrap();
    let raw = send(&u, SecurityLevel::AuthPriv, &a);
    let (mut m, _) = V3Message::decode_with_offset(&raw).unwrap();
    if let crate::msg::ScopedPduData::Encrypted(e) = &mut m.data {
        e.pop();
    }
    // Re-sign the changed message so only the decryption fails.
    let (mut p, _) = UsmParams::decode(&m.security_parameters, 0).unwrap();
    let k = u.auth.as_ref().unwrap();
    p.auth = vec![0; 12];
    m.security_parameters = p.encode();
    let mut raw = m.encode();
    let (_, sp) = V3Message::decode_with_offset(&raw).unwrap();
    let (_, off) = UsmParams::decode(&p.encode(), sp).unwrap();
    let d = mac(k.protocol, &k.key, &raw);
    raw[off..off + 12].copy_from_slice(&d);
    let f = usm_err(process_incoming(&raw, &a, &users, Role::Authoritative));
    assert_eq!(f.error, UsmError::DecryptionError);
}
