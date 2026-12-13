// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The RFC 4777 tokens a profile keeps for substitute sign-on (forms 5
//! to 7): DES of the short form, SHA-1 and SHA-512 of the long form.
//! Each is sealed with the credential sealer the NT hash uses
//! ([`NtSealer`], the LIC stash key) and stored as the NT hash is: the
//! key's generation, `$`, the sealed bytes in hex. The password itself
//! is never kept. The additional data names the form and the profile,
//! so a sealed value opens only as the form and for the profile it was
//! sealed for.

use super::nthash::NtSealer;
use super::{canonical, form_for, hex, short_ok, unhex};
use crate::profile::payload::{PwdForm, PwdHash, UsrPrf};

/// The token forms, in the order they are written.
pub const FORMS: [PwdForm; 3] = [PwdForm::DesToken, PwdForm::ShaToken, PwdForm::Sha512Token];

/// The additional data a sealed item is bound to. The NT hash keeps the
/// profile name alone, as V1R2M0 sealed it; a token puts its form
/// before the name (a name never holds `:`).
#[must_use]
pub fn aad(form: PwdForm, user: &str) -> Vec<u8> {
    let name = user.trim().to_ascii_uppercase();
    match form {
        PwdForm::NtHash => name.into_bytes(),
        f => format!("QSTOKEN{}:{name}", f.code()).into_bytes(),
    }
}

/// `plain` sealed as a `form` item of `user`.
#[must_use]
pub fn seal(s: &dyn NtSealer, form: PwdForm, user: &str, plain: &[u8]) -> Option<PwdHash> {
    let ct = s.seal(&aad(form, user), plain)?;
    Some(PwdHash {
        form,
        phc: format!("{}${}", s.generation(), hex(&ct)),
    })
}

/// A sealed item of `user` opened; `None` for another key's, another
/// form's or another profile's.
#[must_use]
pub fn open(s: &dyn NtSealer, user: &str, h: &PwdHash) -> Option<Vec<u8>> {
    let (generation, text) = h.phc.split_once('$')?;
    if generation.parse::<u32>().ok()? != s.generation() {
        return None;
    }
    s.unseal(&aad(h.form, user), &unhex(text))
}

/// The profile's token of `form`, unsealed.
#[must_use]
pub fn open_form(s: Option<&dyn NtSealer>, p: &UsrPrf, form: PwdForm) -> Option<Vec<u8>> {
    let s = s?;
    p.hashes
        .iter()
        .filter(|h| h.form == form)
        .find_map(|h| open(s, &p.name, h))
}

/// The tokens of password `p` of `user` at `pwdlvl`, unsealed: the DES
/// token when the password has a short form, the SHA-1 and SHA-512
/// tokens of the form the level signs on with. The inputs are what
/// clients compute: the short form upper case in EBCDIC, the long form
/// as typed (folded at levels 0 and 1) without trailing blanks.
#[must_use]
pub fn derive(user: &str, p: &str, pwdlvl: u8) -> Vec<(PwdForm, Vec<u8>)> {
    let mut v = Vec::new();
    if short_ok(p) {
        let t = pwdsub::des_token(&pwdsub::ebcdic_name(user), &pwdsub::ebcdic_name(p));
        v.push((PwdForm::DesToken, t.to_vec()));
    }
    let long = canonical(p, form_for(pwdlvl));
    let sha = pwdsub::sha_token(&pwdsub::utf16_name(user), &pwdsub::utf16_password(&long));
    v.push((PwdForm::ShaToken, sha.to_vec()));
    let sha512 = pwdsub::sha512::token(user, long.trim_end());
    v.push((PwdForm::Sha512Token, sha512.to_vec()));
    v
}

/// [`derive`] sealed; none without a sealer.
#[must_use]
pub fn sealed(s: Option<&dyn NtSealer>, user: &str, p: &str, pwdlvl: u8) -> Vec<PwdHash> {
    let Some(s) = s else {
        return Vec::new();
    };
    derive(user, p, pwdlvl)
        .into_iter()
        .filter_map(|(f, t)| seal(s, f, user, &t))
        .collect()
}

/// The tokens forms 2 and 3 give (they hold the password, so nothing is
/// lost), unsealed.
fn from_legacy(user: &str, h: &PwdHash) -> Vec<(PwdForm, Vec<u8>)> {
    let bytes = unhex(&h.phc);
    match h.form {
        PwdForm::LegacyDes => {
            let mut pw = [0x40u8; 10];
            let n = bytes.len().min(10);
            pw[..n].copy_from_slice(&bytes[..n]);
            let t = pwdsub::des_token(&pwdsub::ebcdic_name(user), &pw);
            vec![(PwdForm::DesToken, t.to_vec())]
        }
        PwdForm::LegacySha => {
            let sha = pwdsub::sha_token(&pwdsub::utf16_name(user), &bytes);
            let mut v = vec![(PwdForm::ShaToken, sha.to_vec())];
            let units: Vec<u16> = bytes
                .chunks(2)
                .map(|c| u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)]))
                .collect();
            if let Ok(pw) = String::from_utf16(&units) {
                let t = pwdsub::sha512::token(user, pw.trim_end());
                v.push((PwdForm::Sha512Token, t.to_vec()));
            }
            v
        }
        _ => Vec::new(),
    }
}

/// Replace forms 2 and 3 with the sealed tokens they give; whether any
/// was there. Without a sealer they are dropped all the same: the
/// tokens come back at the next sign-on with the password ([`heal`]).
pub fn convert(s: Option<&dyn NtSealer>, p: &mut UsrPrf) -> bool {
    if !p.hashes.iter().any(|h| h.form.is_legacy()) {
        return false;
    }
    let (legacy, mut kept): (Vec<PwdHash>, Vec<PwdHash>) =
        p.hashes.drain(..).partition(|h| h.form.is_legacy());
    if let Some(s) = s {
        for h in &legacy {
            for (f, t) in from_legacy(&p.name, h) {
                if kept.iter().any(|k| k.form == f) {
                    continue;
                }
                if let Some(item) = seal(s, f, &p.name, &t) {
                    kept.push(item);
                }
            }
        }
    }
    p.history.retain(|h| h.form.in_history());
    p.hashes = kept;
    true
}

/// After `p` proved the profile's password at `pwdlvl`: seal again each
/// token form and the NT hash that is missing or does not open here (a
/// profile restored from another system, or converted without a
/// sealer). Whether anything changed.
pub fn heal(s: Option<&dyn NtSealer>, prf: &mut UsrPrf, p: &str, pwdlvl: u8) -> bool {
    let Some(s) = s else {
        return false;
    };
    let name = prf.name.clone();
    let mut want: Vec<PwdHash> = derive(&name, p, pwdlvl)
        .into_iter()
        .filter_map(|(f, t)| seal(s, f, &name, &t))
        .collect();
    want.extend(super::nthash::hashes_with(Some(s), &name, p, pwdlvl));
    let mut changed = false;
    for f in FORMS.into_iter().chain([PwdForm::NtHash]) {
        let items: Vec<PwdHash> = want.iter().filter(|h| h.form == f).cloned().collect();
        if items.is_empty() {
            continue;
        }
        let opens = prf
            .hashes
            .iter()
            .any(|h| h.form == f && open(s, &name, h).is_some());
        if !opens {
            prf.hashes.retain(|h| h.form != f);
            prf.hashes.extend(items);
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::super::nthash::TestSealer;
    use super::*;

    #[test]
    fn bound_to_form_and_name() {
        let s = TestSealer;
        let mut p = UsrPrf::new("BOB", 40);
        p.hashes = sealed(Some(&s), "BOB", "Secret1", 2);
        assert_eq!(p.hashes.len(), 3);
        let sha = open_form(Some(&s), &p, PwdForm::ShaToken).unwrap();
        assert_eq!(
            sha,
            pwdsub::sha_token(
                &pwdsub::utf16_name("BOB"),
                &pwdsub::utf16_password("Secret1")
            )
        );
        // Another profile's copy does not open.
        let mut q = p.clone();
        q.name = "ALICE".into();
        assert!(open_form(Some(&s), &q, PwdForm::ShaToken).is_none());
        // Moved into another form, it does not open.
        let mut r = p.clone();
        for h in &mut r.hashes {
            if h.form == PwdForm::ShaToken {
                h.form = PwdForm::Sha512Token;
            } else if h.form == PwdForm::Sha512Token {
                h.form = PwdForm::NtHash;
            }
        }
        assert!(open_form(Some(&s), &r, PwdForm::Sha512Token).is_none());
        assert!(super::super::nthash::open_with(Some(&s), &r).is_empty());
        assert!(open_form(None, &p, PwdForm::ShaToken).is_none());
        assert!(sealed(None, "BOB", "Secret1", 2).is_empty());
    }

    #[test]
    fn tokens_are_rfc_4777s() {
        // The inputs of RFC 4777's DES example (section 5.1).
        let d = derive("USER123", "ABCDEFG", 0);
        assert_eq!(d[0].0, PwdForm::DesToken);
        assert_eq!(
            d[0].1,
            pwdsub::des_token(
                &pwdsub::ebcdic_name("USER123"),
                &pwdsub::ebcdic_name("ABCDEFG")
            )
        );
        // Level 0 folds the long form too.
        let d = derive("BOB", "secret1", 0);
        assert_eq!(
            d[1].1,
            pwdsub::sha_token(
                &pwdsub::utf16_name("BOB"),
                &pwdsub::utf16_password("SECRET1")
            )
        );
        assert_eq!(d[2].1, pwdsub::sha512::token("BOB", "SECRET1"));
        // No short form: no DES token.
        assert_eq!(derive("BOB", "long pass phrase", 3).len(), 2);
    }
}
