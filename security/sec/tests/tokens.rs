// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The sealed RFC 4777 tokens (payload version 3): an older payload's
//! forms 2 and 3 converted, in memory and in the store, substitutes at
//! every level after it, and the healing of tokens another system
//! sealed at the next sign-on with the password.

#![allow(clippy::too_many_lines, clippy::many_single_char_names)]

mod common;

use std::sync::Arc;

use common::{NOW, open_new};
use sec::password::nthash::{self, NtSealer, TestSealer};
use sec::password::tokens;
use sec::profile::payload::{PwdForm, UsrPrf};
use sec::profile::{objects, shipped};
use sec::signon::{Attempt, Substitute, Values, sign_on};
use store::obj::ObjectId;
use store::obj::space::Space;
use store::txn::Txn;

const SERVER: [u8; 8] = [7, 1, 2, 3, 4, 5, 6, 9];
const CLIENT: [u8; 8] = [9, 8, 7, 6, 5, 4, 3, 2];

/// The V1R2M0 fixture: `BOB`, password `Secret1` set at level 2 (forms
/// 0 to 3 and the NT hash, sealed with [`TestSealer`]), written by the
/// code of V1R2M0.
const V2: &[u8] = include_bytes!("fixtures/usrprf-v1r2m0.bin");

/// Another system's key: what it sealed does not open here.
struct OtherKey;

impl NtSealer for OtherKey {
    fn generation(&self) -> u32 {
        7
    }
    fn seal(&self, aad: &[u8], plain: &[u8]) -> Option<Vec<u8>> {
        TestSealer.seal(aad, plain)
    }
    fn unseal(&self, aad: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
        TestSealer.unseal(aad, sealed)
    }
}

fn sub(level: u8, password: &str) -> Substitute {
    let substitute = match level {
        0 | 1 => pwdsub::des_password("BOB", password, &SERVER, &CLIENT).to_vec(),
        2 | 3 => pwdsub::sha_password("BOB", password, &SERVER, &CLIENT).to_vec(),
        _ => {
            let t = pwdsub::sha512::token("BOB", password);
            pwdsub::sha512::substitute(&t, "BOB", &SERVER, &CLIENT, [0, 0, 0, 0, 0, 0, 0, 1])
                .to_vec()
        }
    };
    Substitute {
        server_seed: SERVER,
        client_seed: CLIENT,
        substitute,
    }
}

fn proves(p: &UsrPrf, level: u8, password: &str) -> bool {
    sec::password::verify_substitute_with(Some(&TestSealer), p, "BOB", &sub(level, password), level)
}

#[test]
fn version_2_payload_converts() {
    assert_eq!(&V2[8..10], &[2, 0], "the fixture is a version 2 payload");
    let mut p = UsrPrf::decode(V2).unwrap();
    assert!(p.hash(PwdForm::LegacyDes).is_some());
    assert!(p.hash(PwdForm::LegacySha).is_some());
    assert!(!proves(&p, 2, "Secret1"), "form 3 proves nothing now");
    assert!(tokens::convert(Some(&TestSealer), &mut p));
    assert!(p.hashes.iter().all(|h| !h.form.is_legacy()));
    for f in tokens::FORMS {
        assert!(p.hash(f).is_some(), "{f:?}");
    }
    // Every level signs on as before the upgrade.
    assert!(proves(&p, 0, "SECRET1"));
    assert!(proves(&p, 0, "secret1"));
    assert!(proves(&p, 2, "Secret1"));
    assert!(proves(&p, 3, "Secret1"));
    assert!(proves(&p, 4, "Secret1"));
    assert!(!proves(&p, 2, "Secret2"));
    // The NT hash still opens: its additional data did not move.
    assert_eq!(
        nthash::open_with(Some(&TestSealer), &p),
        vec![ntlm::nt_hash("Secret1")]
    );
    // The password hashes and the history are untouched.
    assert!(sec::password::matches(&p, "Secret1", 2));
    assert!(p.history.iter().all(|h| h.form.in_history()));
    // Written: version 3, no form 2 or 3, nothing that reads back.
    let b = p.encode();
    assert_eq!(&b[8..10], &[3, 0]);
    let back = UsrPrf::decode(&b).unwrap();
    assert_eq!(back, p);
    let text = String::from_utf8_lossy(&b).to_ascii_lowercase();
    for needle in [
        pwdsub::utf16_password("Secret1"),
        pwdsub::ebcdic_name("Secret1")[..7].to_vec(),
    ] {
        let hex: String = needle
            .iter()
            .fold(String::new(), |s, x| s + &format!("{x:02x}"));
        assert!(!text.contains(&hex));
        assert!(!b.windows(needle.len()).any(|w| w == needle.as_slice()));
    }
    // Once is enough.
    let mut again = back;
    assert!(!tokens::convert(Some(&TestSealer), &mut again));
}

#[test]
fn without_a_sealer_forms_2_and_3_go() {
    let mut p = UsrPrf::decode(V2).unwrap();
    assert!(tokens::convert(None, &mut p));
    assert!(
        p.hashes
            .iter()
            .all(|h| !h.form.is_legacy() && !h.form.is_token())
    );
    // The password still signs on in the clear.
    assert!(sec::password::matches(&p, "Secret1", 2));
    assert!(!proves(&p, 2, "Secret1"));
}

#[test]
fn version_1_payload_converts() {
    let b = include_bytes!("fixtures/usrprf-v1r1m0.bin");
    let mut p = UsrPrf::decode(b).unwrap();
    assert!(tokens::convert(Some(&TestSealer), &mut p));
    assert!(p.hash(PwdForm::ShaToken).is_some());
    assert!(p.hash(PwdForm::Sha512Token).is_some());
    assert!(p.hashes.iter().all(|h| !h.form.is_legacy()));
}

fn sysval(level: u8) -> impl Fn(&str) -> String {
    move |n: &str| match n {
        "QSECURITY" => "40".to_string(),
        "QPWDLVL" => level.to_string(),
        "QPWDEXPITV" | "QMAXSIGN" => "*NOMAX".into(),
        _ => String::new(),
    }
}

/// Replace a profile's stored payload with `bytes` as an older release
/// wrote them.
fn store_raw(t: &mut Txn<'_>, id: ObjectId, bytes: &[u8]) {
    let mut b = u32::try_from(bytes.len()).unwrap().to_le_bytes().to_vec();
    b.extend_from_slice(bytes);
    let space = Space::ensure(t, id, b.len() as u64, 0).unwrap();
    space.write(t, 0, &b).unwrap();
}

fn stored_version(t: &mut Txn<'_>, id: ObjectId) -> u8 {
    let (space, _) = Space::load(t, id).unwrap();
    space.read(t, 4 + 8, 1).unwrap()[0]
}

fn attempt(password: &str, proof: Option<Substitute>) -> Attempt {
    Attempt {
        user: "BOB".into(),
        password: password.into(),
        device: String::new(),
        console: false,
        sessions: 0,
        now: NOW,
        proof,
        ticket: false,
    }
}

#[test]
fn the_store_converts_once_and_heals() {
    nthash::install(Some(Arc::new(TestSealer)));
    let (mut store, qsys) = open_new();
    let mut t = store.begin().unwrap();
    shipped::install(&mut t, qsys, 40, 2, NOW).unwrap();
    let mut bob = UsrPrf::new("BOB", 40);
    bob.pwd_none = false;
    let id = objects::create(
        &mut t,
        qsys,
        &bob,
        "QSECOFR",
        store::obj::Authority::EXCLUDE,
        NOW,
    )
    .unwrap();
    store_raw(&mut t, id, V2);
    assert_eq!(stored_version(&mut t, id), 2);
    // The first IPL's pass: BOB only, then nothing.
    assert_eq!(objects::convert_all(&mut t, qsys).unwrap(), 1);
    assert_eq!(objects::convert_all(&mut t, qsys).unwrap(), 0);
    assert_eq!(stored_version(&mut t, id), 3);
    // Substitutes sign on at every level.
    for level in [0u8, 2, 3, 4] {
        let pw = if level <= 1 { "secret1" } else { "Secret1" };
        let v = Values::from_sysvals(&sysval(level));
        let r = sign_on(
            &mut t,
            qsys,
            &attempt("", Some(sub(level, pw))),
            &v,
            &|_, _| None,
        )
        .unwrap();
        assert!(r.is_ok(), "level {level}: {r:?}");
    }
    // A restore of another system's profile: its tokens do not open
    // here, so substitutes are refused...
    let mut other = UsrPrf::decode(V2).unwrap();
    tokens::convert(Some(&OtherKey), &mut other);
    other.hashes.retain(|h| h.form != PwdForm::NtHash);
    other
        .hashes
        .extend(nthash::hashes_with(Some(&OtherKey), "BOB", "Secret1", 2));
    objects::write(&mut t, id, &other).unwrap();
    let v = Values::from_sysvals(&sysval(2));
    let r = sign_on(
        &mut t,
        qsys,
        &attempt("", Some(sub(2, "Secret1"))),
        &v,
        &|_, _| None,
    )
    .unwrap();
    assert_eq!(r.unwrap_err().msgid, "CPF1107");
    assert!(
        nthash::open_with(Some(&TestSealer), &objects::read_id(&mut t, id).unwrap()).is_empty()
    );
    // ...until the password signs on in the clear, which seals again.
    let r = sign_on(&mut t, qsys, &attempt("Secret1", None), &v, &|_, _| None).unwrap();
    assert!(r.is_ok());
    let r = sign_on(
        &mut t,
        qsys,
        &attempt("", Some(sub(2, "Secret1"))),
        &v,
        &|_, _| None,
    )
    .unwrap();
    assert!(r.is_ok(), "healed: {r:?}");
    let p = objects::read_id(&mut t, id).unwrap();
    assert_eq!(
        nthash::open_with(Some(&TestSealer), &p),
        vec![ntlm::nt_hash("Secret1")]
    );
    assert!(proves(&p, 4, "Secret1"));
    // A healthy profile is left as it is.
    let mut q = p.clone();
    assert!(!sec::password::heal(&mut q, "Secret1", 2));
    assert_eq!(q, p);
}
