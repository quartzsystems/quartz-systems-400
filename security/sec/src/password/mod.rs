// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Passwords: the forms `QPWDLVL` accepts, Argon2id hashes of them with a
//! salt per hash, and checking one at sign-on. Beside the hashes a
//! profile keeps the RFC 4777 tokens of its password (DES of the short
//! form, SHA-1 and SHA-512 of the long form), sealed ([`tokens`]), so a
//! client can sign on with a substitute; never the password itself.
//! `docs/SECURITY.md` says what is stored.

pub mod nthash;
pub mod policy;
pub mod rules;
pub mod tokens;

pub use nthash::NtSealer as Sealer;

use argon2::Argon2;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};

use crate::profile::payload::{PwdForm, PwdHash, UsrPrf};
use crate::random::NoRandom;

/// Longest short-form password (`QPWDLVL` 0 and 1).
pub const SHORT_MAX: usize = 10;
/// Longest long-form password (`QPWDLVL` 2 and 3).
pub const LONG_MAX: usize = 128;

/// The form a password level signs on with.
#[must_use]
pub fn form_for(pwdlvl: u8) -> PwdForm {
    if pwdlvl <= 1 {
        PwdForm::Short
    } else {
        PwdForm::Long
    }
}

/// Whether `p` can be a short-form password: one to ten characters of
/// `A-Z 0-9 $ @ # _`, not starting with a digit, after folding to upper case.
#[must_use]
pub fn short_ok(p: &str) -> bool {
    let u = p.to_ascii_uppercase();
    !u.is_empty()
        && u.chars().count() <= SHORT_MAX
        && !u.starts_with(|c: char| c.is_ascii_digit())
        && u.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || "$@#_".contains(c))
}

/// The password as the form stores it: short folds to upper case.
#[must_use]
pub fn canonical(p: &str, form: PwdForm) -> String {
    match form {
        PwdForm::Short | PwdForm::LegacyDes => p.to_ascii_uppercase(),
        _ => p.to_string(),
    }
}

fn hex(b: &[u8]) -> String {
    use std::fmt::Write as _;
    b.iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .filter_map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok())
        .collect()
}

/// The sealed RFC 4777 tokens of a new password of `user`, with the
/// installed sealer ([`tokens::sealed`]); none without one.
#[must_use]
pub fn tokens_for(user: &str, p: &str, pwdlvl: u8) -> Vec<PwdHash> {
    tokens::sealed(nthash::sealer().as_deref(), user, p, pwdlvl)
}

/// Whether an RFC 4777 substitute proves the profile's password: the
/// sixty-four-byte SHA-512 form at level 4, the twenty-byte SHA-1 form
/// at levels 2 and 3, the eight-byte DES form at 0 and 1. The token is
/// unsealed with the installed sealer; one that does not open proves
/// nothing.
#[must_use]
pub fn verify_substitute(
    prf: &UsrPrf,
    user: &str,
    s: &crate::signon::Substitute,
    pwdlvl: u8,
) -> bool {
    verify_substitute_with(nthash::sealer().as_deref(), prf, user, s, pwdlvl)
}

/// [`verify_substitute`] with `sealer`.
#[must_use]
pub fn verify_substitute_with(
    sealer: Option<&dyn nthash::NtSealer>,
    prf: &UsrPrf,
    user: &str,
    s: &crate::signon::Substitute,
    pwdlvl: u8,
) -> bool {
    use subtle::ConstantTimeEq;
    if prf.pwd_none {
        return false;
    }
    let token = |form| tokens::open_form(sealer, prf, form);
    let got = &s.substitute[..];
    match got.len() {
        20 if pwdlvl >= 2 => {
            let Some(t) = token(PwdForm::ShaToken).and_then(|t| <[u8; 20]>::try_from(t).ok())
            else {
                return false;
            };
            let u = pwdsub::utf16_name(user);
            let want = pwdsub::sha_substitute(&t, &u, &s.server_seed, &s.client_seed);
            want[..].ct_eq(got).into()
        }
        64 if pwdlvl >= 4 => {
            let Some(t) = token(PwdForm::Sha512Token).and_then(|t| <[u8; 64]>::try_from(t).ok())
            else {
                return false;
            };
            let want = pwdsub::sha512::substitute(
                &t,
                user,
                &s.server_seed,
                &s.client_seed,
                [0, 0, 0, 0, 0, 0, 0, 1],
            );
            want[..].ct_eq(got).into()
        }
        8 if pwdlvl <= 1 => {
            let Some(t) = token(PwdForm::DesToken).and_then(|t| <[u8; 8]>::try_from(t).ok()) else {
                return false;
            };
            let u = pwdsub::ebcdic_name(user);
            let want = pwdsub::des_substitute(&t, &u, &s.server_seed, &s.client_seed);
            want[..].ct_eq(got).into()
        }
        _ => false,
    }
}

/// After `p` proved the profile's password (a sign-on, `QSYGETPH`):
/// the tokens and NT hashes that are missing or do not open here sealed
/// again with the installed sealer ([`tokens::heal`]). Whether the
/// profile changed and wants writing.
pub fn heal(prf: &mut UsrPrf, p: &str, pwdlvl: u8) -> bool {
    tokens::heal(nthash::sealer().as_deref(), prf, p, pwdlvl)
}

/// Forms 2 and 3 of an older profile replaced with the sealed tokens
/// they give, with the installed sealer ([`tokens::convert`]). Whether
/// any was there.
pub fn convert_legacy(prf: &mut UsrPrf) -> bool {
    tokens::convert(nthash::sealer().as_deref(), prf)
}

/// Sixteen salt bytes from the kernel; no fallback.
pub fn fresh_salt() -> Result<[u8; 16], NoRandom> {
    crate::random::bytes()
}

/// The Argon2id PHC string of `p` in `form`.
#[must_use]
pub fn hash(p: &str, form: PwdForm, salt: [u8; 16]) -> PwdHash {
    let salt = SaltString::encode_b64(&salt).expect("16 bytes fit");
    let phc = Argon2::default()
        .hash_password(canonical(p, form).as_bytes(), &salt)
        .expect("argon2 with default parameters")
        .to_string();
    PwdHash { form, phc }
}

/// Whether `p` matches a stored hash.
#[must_use]
pub fn verify(h: &PwdHash, p: &str) -> bool {
    PasswordHash::new(&h.phc).is_ok_and(|parsed| {
        Argon2::default()
            .verify_password(canonical(p, h.form).as_bytes(), &parsed)
            .is_ok()
    })
}

/// The hashes to keep for a new password at `pwdlvl`: level 0 and 1
/// keep both forms (the long one of the folded password, so a move to
/// level 2 keeps working); level 2 keeps the long form and the short one
/// when the password fits it; level 3 keeps only the long form. Then the sealed tokens of `user`
/// ([`tokens_for`]).
pub fn hashes_for(user: &str, p: &str, pwdlvl: u8) -> Result<Vec<PwdHash>, NoRandom> {
    let mut v = hashes_only(p, pwdlvl)?;
    v.extend(tokens_for(user, p, pwdlvl));
    Ok(v)
}

fn hashes_only(p: &str, pwdlvl: u8) -> Result<Vec<PwdHash>, NoRandom> {
    Ok(match pwdlvl {
        0 | 1 => vec![
            hash(p, PwdForm::Short, fresh_salt()?),
            hash(&p.to_ascii_uppercase(), PwdForm::Long, fresh_salt()?),
        ],
        2 => {
            let mut v = vec![hash(p, PwdForm::Long, fresh_salt()?)];
            if short_ok(p) {
                v.push(hash(p, PwdForm::Short, fresh_salt()?));
            }
            v
        }
        _ => vec![hash(p, PwdForm::Long, fresh_salt()?)],
    })
}

/// Give `prf` the new password `p`'s hashes at `pwdlvl`: [`hashes_for`]
/// and the sealed NT hashes (`nthash`, with the installed sealer). With
/// no random source the profile is left as it was.
pub fn set_hashes(prf: &mut UsrPrf, p: &str, pwdlvl: u8) -> Result<(), NoRandom> {
    prf.hashes = hashes_for(&prf.name, p, pwdlvl)?;
    prf.hashes.extend(nthash::hashes(&prf.name, p, pwdlvl));
    Ok(())
}

/// Whether `p` is the profile's current password at `pwdlvl`.
#[must_use]
pub fn matches(prf: &UsrPrf, p: &str, pwdlvl: u8) -> bool {
    !prf.pwd_none && prf.hash(form_for(pwdlvl)).is_some_and(|h| verify(h, p))
}

#[cfg(test)]
mod tests {
    use super::nthash::TestSealer;
    use super::*;

    /// The hashes and the tokens sealed with the test sealer.
    fn hashes_for(p: &str, pwdlvl: u8) -> Result<Vec<PwdHash>, NoRandom> {
        let mut v = hashes_only(p, pwdlvl)?;
        v.extend(tokens::sealed(Some(&TestSealer), "BOB", p, pwdlvl));
        Ok(v)
    }

    fn verify_substitute(
        prf: &UsrPrf,
        user: &str,
        s: &crate::signon::Substitute,
        pwdlvl: u8,
    ) -> bool {
        verify_substitute_with(Some(&TestSealer), prf, user, s, pwdlvl)
    }

    #[test]
    fn forms_and_levels() {
        assert!(short_ok("qsecofr"));
        assert!(!short_ok("1abc"));
        assert!(!short_ok("ELEVENCHARS"));
        assert!(!short_ok("a-b"));
        let mut p = UsrPrf::new("BOB", 40);
        p.pwd_none = false;
        p.hashes = hashes_for("Secret1", 0).unwrap();
        assert!(matches(&p, "SECRET1", 0));
        assert!(matches(&p, "secret1", 1));
        assert!(matches(&p, "SECRET1", 2));
        assert!(!matches(&p, "Secret1", 2));
        p.hashes = hashes_for("Secret1", 2).unwrap();
        assert!(matches(&p, "Secret1", 2));
        assert!(!matches(&p, "SECRET1", 3));
        assert!(matches(&p, "secret1", 0));
        p.hashes = hashes_for("Long pass phrase!", 3).unwrap();
        assert_eq!(p.hashes.iter().filter(|h| !h.form.is_token()).count(), 1);
        assert!(p.hash(PwdForm::ShaToken).is_some());
        assert!(p.hash(PwdForm::DesToken).is_none());
        assert!(!matches(&p, "x", 0));
        p.pwd_none = true;
        assert!(!matches(&p, "Long pass phrase!", 3));
    }

    #[test]
    fn substitutes_prove_the_password() {
        let (server, client) = ([1u8; 8], [2u8; 8]);
        let mut p = UsrPrf::new("BOB", 40);
        p.pwd_none = false;
        p.hashes = hashes_for("Secret1", 2).unwrap();
        let sha = crate::signon::Substitute {
            server_seed: server,
            client_seed: client,
            substitute: pwdsub::sha_password("bob", "Secret1", &server, &client).to_vec(),
        };
        assert!(verify_substitute(&p, "BOB", &sha, 2));
        assert!(
            !verify_substitute(&p, "BOB", &sha, 0),
            "SHA-1 is not for level 0"
        );
        let wrong = crate::signon::Substitute {
            substitute: pwdsub::sha_password("bob", "Secret2", &server, &client).to_vec(),
            ..sha.clone()
        };
        assert!(!verify_substitute(&p, "BOB", &wrong, 2));
        p.hashes = hashes_for("Secret1", 0).unwrap();
        let des = crate::signon::Substitute {
            server_seed: server,
            client_seed: client,
            substitute: pwdsub::des_password("bob", "secret1", &server, &client).to_vec(),
        };
        assert!(verify_substitute(&p, "BOB", &des, 0));
        assert!(
            !verify_substitute(&p, "BOB", &des, 2),
            "DES is not for level 2"
        );
        let other_user = pwdsub::des_password("ALICE", "secret1", &server, &client).to_vec();
        assert!(!verify_substitute(
            &p,
            "BOB",
            &crate::signon::Substitute {
                substitute: other_user,
                ..des
            },
            0
        ));
    }

    fn bytes(h: &str) -> Vec<u8> {
        unhex(h)
    }

    /// RFC 4777's examples (sections 5.1 and 5.2) against tokens kept
    /// sealed: the substitute the RFC gives proves the profile.
    #[test]
    fn rfc_4777_examples() {
        let mut p = UsrPrf::new("USER123", 40);
        p.pwd_none = false;
        p.hashes = tokens::sealed(Some(&TestSealer), "USER123", "ABCDEFG", 0);
        let des = crate::signon::Substitute {
            server_seed: bytes("7D4C2319F28004B2").try_into().unwrap(),
            client_seed: bytes("08BEF662D851F4B1").try_into().unwrap(),
            substitute: bytes("5A58BD50E4DD9B5F"),
        };
        assert!(verify_substitute(&p, "USER123", &des, 0));
        p.hashes = tokens::sealed(Some(&TestSealer), "USER123", "AbCdEfGh123?+", 2);
        let sha = crate::signon::Substitute {
            server_seed: bytes("3E3A71C78795E5F5").try_into().unwrap(),
            client_seed: bytes("B1C806D5D377D994").try_into().unwrap(),
            substitute: bytes("E7FAB5F034BEDA42E91F439DD07532A24140E3DD"),
        };
        assert!(verify_substitute(&p, "USER123", &sha, 2));
        // Without the sealer nothing opens: refused as a wrong password.
        assert!(!verify_substitute_with(None, &p, "USER123", &sha, 2));
        // Sealed for another profile, the token proves nothing.
        let mut q = p.clone();
        q.name = "USER124".into();
        assert!(!verify_substitute(&q, "USER123", &sha, 2));
    }

    /// No serialized profile holds the password, in EBCDIC or UTF-16,
    /// raw or as hex, whatever the level it was set at.
    #[test]
    fn no_password_in_the_payload() {
        let pw = "Secret1";
        let ebcdic = pwdsub::ebcdic_name(pw);
        let ebcdic = &ebcdic[..pw.len()];
        let utf16 = pwdsub::utf16_password(pw);
        let upper16 = pwdsub::utf16_password(&pw.to_ascii_uppercase());
        for lvl in 0..=4 {
            let mut p = UsrPrf::new("BOB", 40);
            p.pwd_none = false;
            p.hashes = hashes_for(pw, lvl).unwrap();
            p.hashes
                .extend(nthash::hashes_with(Some(&TestSealer), "BOB", pw, lvl));
            assert!(p.hashes.iter().any(|h| h.form.is_token()));
            let b = p.encode();
            for needle in [ebcdic, &utf16[..], &upper16[..], pw.as_bytes()] {
                let text = hex(needle);
                assert!(!b.windows(needle.len()).any(|w| w == needle));
                let lower = String::from_utf8_lossy(&b).to_ascii_lowercase();
                assert!(!lower.contains(&text), "hex at level {lvl}");
            }
        }
    }

    #[test]
    fn level_four_substitutes() {
        let (server, client) = ([3u8; 8], [4u8; 8]);
        let mut p = UsrPrf::new("BOB", 40);
        p.pwd_none = false;
        p.hashes = hashes_for("Long Secret 4", 4).unwrap();
        let token = pwdsub::sha512::token("BOB", "Long Secret 4");
        let seq = [0, 0, 0, 0, 0, 0, 0, 1];
        let sub = crate::signon::Substitute {
            server_seed: server,
            client_seed: client,
            substitute: pwdsub::sha512::substitute(&token, "BOB", &server, &client, seq).to_vec(),
        };
        assert!(verify_substitute(&p, "BOB", &sub, 4));
        assert!(
            !verify_substitute(&p, "BOB", &sub, 3),
            "SHA-512 is level 4's"
        );
        let bad = pwdsub::sha512::token("BOB", "Long Secret 5");
        let wrong = crate::signon::Substitute {
            substitute: pwdsub::sha512::substitute(&bad, "BOB", &server, &client, seq).to_vec(),
            ..sub
        };
        assert!(!verify_substitute(&p, "BOB", &wrong, 4));
    }
}
