// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Transaction signatures (RFC 8945): HMAC keys, signing a message
//! before it is sent and checking the answer's signature, and the key
//! forms the tools take (`key "name" { algorithm ...; secret "..."; };`
//! files, `K*.private` files and `[alg:]name:secret`).

use hmac::{Hmac, KeyInit, Mac};
use thiserror::Error;

use super::name::Name;
use super::text::unbase64;
use super::types::{class, rcode, rtype};
use super::wire::{Message, Rdata, Record, Tsig, WireError, read_name};

/// A key or signature problem.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum TsigError {
    /// The key's text is not one of the forms.
    #[error("the key is not valid: {0}")]
    BadKey(String),
    /// An algorithm the tools do not have.
    #[error("the algorithm {0} is not supported")]
    Algorithm(String),
    /// The answer has no signature though the question had one.
    #[error("the answer is not signed")]
    Unsigned,
    /// The answer's signature does not match.
    #[error("the answer's signature is not valid")]
    BadSig,
    /// The server refused the signature (`BADKEY`, `BADSIG`, `BADTIME`).
    #[error("the server refused the signature: {0}")]
    Refused(String),
    /// The message could not be read or written.
    #[error(transparent)]
    Wire(#[from] WireError),
}

/// The HMAC algorithms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Algorithm {
    /// `hmac-md5.sig-alg.reg.int`.
    HmacMd5,
    /// `hmac-sha1`.
    HmacSha1,
    /// `hmac-sha224`.
    HmacSha224,
    /// `hmac-sha256`.
    HmacSha256,
    /// `hmac-sha384`.
    HmacSha384,
    /// `hmac-sha512`.
    HmacSha512,
}

impl Algorithm {
    /// Every algorithm with its name on the wire and its short names.
    const ALL: &[(Algorithm, &str, &[&str])] = &[
        (
            Algorithm::HmacMd5,
            "hmac-md5.sig-alg.reg.int",
            &["hmac-md5", "157"],
        ),
        (Algorithm::HmacSha1, "hmac-sha1", &["161"]),
        (Algorithm::HmacSha224, "hmac-sha224", &["162"]),
        (Algorithm::HmacSha256, "hmac-sha256", &["163"]),
        (Algorithm::HmacSha384, "hmac-sha384", &["164"]),
        (Algorithm::HmacSha512, "hmac-sha512", &["165"]),
    ];

    /// The algorithm of a name (the wire name, a short name or the
    /// `dnssec-keygen` number), in any case.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().trim_end_matches('.').to_ascii_lowercase();
        Self::ALL
            .iter()
            .find(|(_, w, alts)| *w == s || alts.contains(&s.as_str()))
            .map(|(a, _, _)| *a)
    }

    /// The name on the wire.
    #[must_use]
    pub fn wire_name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(a, _, _)| *a == self)
            .map_or("hmac-md5.sig-alg.reg.int", |(_, w, _)| w)
    }

    /// The HMAC of `data` under `key`.
    #[must_use]
    pub fn mac(self, key: &[u8], data: &[u8]) -> Vec<u8> {
        fn m<M: Mac + KeyInit>(key: &[u8], data: &[u8]) -> Vec<u8> {
            match <M as KeyInit>::new_from_slice(key) {
                Ok(mut h) => {
                    h.update(data);
                    h.finalize().into_bytes().to_vec()
                }
                Err(_) => Vec::new(),
            }
        }
        match self {
            Algorithm::HmacMd5 => m::<Hmac<md5::Md5>>(key, data),
            Algorithm::HmacSha1 => m::<Hmac<sha1::Sha1>>(key, data),
            Algorithm::HmacSha224 => m::<Hmac<sha2::Sha224>>(key, data),
            Algorithm::HmacSha256 => m::<Hmac<sha2::Sha256>>(key, data),
            Algorithm::HmacSha384 => m::<Hmac<sha2::Sha384>>(key, data),
            Algorithm::HmacSha512 => m::<Hmac<sha2::Sha512>>(key, data),
        }
    }
}

/// A shared key.
#[derive(Clone, PartialEq, Eq)]
pub struct Key {
    /// The key's name.
    pub name: Name,
    /// The algorithm.
    pub algorithm: Algorithm,
    /// The secret.
    pub secret: Vec<u8>,
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Key")
            .field("name", &self.name)
            .field("algorithm", &self.algorithm)
            .finish_non_exhaustive()
    }
}

impl Key {
    /// `[alg:]name:secret`, `nsupdate -y`'s and `dig -y`'s form (the
    /// algorithm is `hmac-md5` when not given).
    pub fn from_spec(spec: &str) -> Result<Self, TsigError> {
        let parts: Vec<&str> = spec.trim().splitn(3, ':').collect();
        let (alg, name, secret) = match parts.as_slice() {
            [n, s] => (Algorithm::HmacMd5, *n, *s),
            [a, n, s] => (
                Algorithm::parse(a).ok_or_else(|| TsigError::Algorithm((*a).to_string()))?,
                *n,
                *s,
            ),
            _ => return Err(TsigError::BadKey(spec.trim().to_string())),
        };
        Self::new(name, alg, secret)
    }

    fn new(name: &str, algorithm: Algorithm, secret: &str) -> Result<Self, TsigError> {
        let name = Name::parse(name.trim()).map_err(|_| TsigError::BadKey(name.to_string()))?;
        let secret =
            unbase64(secret).ok_or_else(|| TsigError::BadKey("the secret is not base64".into()))?;
        if secret.is_empty() || name.is_root() {
            return Err(TsigError::BadKey(name.to_string()));
        }
        Ok(Self {
            name,
            algorithm,
            secret,
        })
    }

    /// A key file: BIND's `key "name" { algorithm a; secret "s"; };`
    /// or a `K<name>+<alg>+<id>.private` file (`file_name` gives its
    /// name there).
    pub fn from_file(text: &str, file_name: &str) -> Result<Self, TsigError> {
        if let Some(k) = Self::from_private(text, file_name) {
            return k;
        }
        let toks = tokens(text);
        let mut i = 0;
        while i < toks.len() {
            if toks[i].eq_ignore_ascii_case("key") && i + 1 < toks.len() {
                let name = toks[i + 1].clone();
                let mut alg = None;
                let mut secret = None;
                let mut j = i + 2;
                while j < toks.len() && toks[j] != "}" {
                    if toks[j].eq_ignore_ascii_case("algorithm") && j + 1 < toks.len() {
                        alg = Some(toks[j + 1].clone());
                        j += 1;
                    } else if toks[j].eq_ignore_ascii_case("secret") && j + 1 < toks.len() {
                        secret = Some(toks[j + 1].clone());
                        j += 1;
                    }
                    j += 1;
                }
                let alg = alg.ok_or_else(|| TsigError::BadKey("no algorithm".into()))?;
                let algorithm = Algorithm::parse(&alg).ok_or(TsigError::Algorithm(alg))?;
                let secret = secret.ok_or_else(|| TsigError::BadKey("no secret".into()))?;
                return Self::new(&name, algorithm, &secret);
            }
            i += 1;
        }
        Err(TsigError::BadKey("no key statement".into()))
    }

    fn from_private(text: &str, file_name: &str) -> Option<Result<Self, TsigError>> {
        if !text.contains("Private-key-format") {
            return None;
        }
        let field = |k: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(k).map(|v| v.trim().to_string()))
        };
        let alg = field("Algorithm:")?;
        let num = alg.split_whitespace().next().unwrap_or("");
        let Some(algorithm) = Algorithm::parse(num) else {
            return Some(Err(TsigError::Algorithm(alg)));
        };
        let secret = field("Key:")?;
        let base = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
        let name = base
            .strip_prefix('K')
            .and_then(|r| r.split('+').next())
            .unwrap_or("");
        Some(Self::new(name, algorithm, &secret))
    }

    /// `msg` signed: its wire form with a `TSIG` record at the end. The
    /// MAC is returned to check the answer with.
    pub fn sign(
        &self,
        msg: &Message,
        now: u64,
        fudge: u16,
    ) -> Result<(Vec<u8>, Vec<u8>), TsigError> {
        let body = msg.encode()?;
        let mac = self.mac_of(&body, None, now, fudge, 0, &[]);
        let rec = self.record(msg.header.id, now, fudge, mac.clone(), 0);
        Ok((append(&body, &rec)?, mac))
    }

    fn record(&self, id: u16, now: u64, fudge: u16, mac: Vec<u8>, error: u16) -> Record {
        Record {
            name: self.name.clone(),
            rtype: rtype::TSIG,
            class: class::ANY,
            ttl: 0,
            data: Rdata::Tsig(Tsig {
                algorithm: Name::parse(self.algorithm.wire_name()).unwrap_or_default(),
                time: now,
                fudge,
                mac,
                original_id: id,
                error,
                other: Vec::new(),
            }),
        }
    }

    /// The MAC over a message's bytes (without its `TSIG`) and the
    /// variables; `request` is the question's MAC when this is an
    /// answer.
    fn mac_of(
        &self,
        body: &[u8],
        request: Option<&[u8]>,
        time: u64,
        fudge: u16,
        error: u16,
        other: &[u8],
    ) -> Vec<u8> {
        let mut d = Vec::with_capacity(body.len() + 128);
        if let Some(r) = request {
            d.extend_from_slice(&u16::try_from(r.len()).unwrap_or(0).to_be_bytes());
            d.extend_from_slice(r);
        }
        d.extend_from_slice(body);
        self.name.put_canonical(&mut d);
        d.extend_from_slice(&class::ANY.to_be_bytes());
        d.extend_from_slice(&0u32.to_be_bytes());
        Name::parse(self.algorithm.wire_name())
            .unwrap_or_default()
            .put_canonical(&mut d);
        d.extend_from_slice(&time.to_be_bytes()[2..]);
        d.extend_from_slice(&fudge.to_be_bytes());
        d.extend_from_slice(&error.to_be_bytes());
        d.extend_from_slice(&u16::try_from(other.len()).unwrap_or(0).to_be_bytes());
        d.extend_from_slice(other);
        self.algorithm.mac(&self.secret, &d)
    }

    /// Check an answer's signature against the question's MAC.
    pub fn verify(&self, answer: &[u8], request_mac: &[u8]) -> Result<(), TsigError> {
        let (body, tsig) = split_tsig(answer)?.ok_or(TsigError::Unsigned)?;
        if tsig.error != rcode::NOERROR {
            return Err(TsigError::Refused(rcode::tsig_name(tsig.error)));
        }
        let want = self.mac_of(
            &body,
            Some(request_mac),
            tsig.time,
            tsig.fudge,
            tsig.error,
            &tsig.other,
        );
        if want.is_empty() || !bool::from(subtle_eq(&want, &tsig.mac)) {
            return Err(TsigError::BadSig);
        }
        Ok(())
    }

    /// A server's side: check a question's signature; the question's
    /// MAC when it is good.
    pub fn verify_request(&self, question: &[u8], now: u64) -> Result<Vec<u8>, TsigError> {
        let (body, tsig) = split_tsig(question)?.ok_or(TsigError::Unsigned)?;
        let want = self.mac_of(&body, None, tsig.time, tsig.fudge, tsig.error, &tsig.other);
        if want.is_empty() || !bool::from(subtle_eq(&want, &tsig.mac)) {
            return Err(TsigError::BadSig);
        }
        if now.abs_diff(tsig.time) > u64::from(tsig.fudge) {
            return Err(TsigError::Refused("BADTIME".into()));
        }
        Ok(tsig.mac)
    }

    /// A server's side: an answer signed after the question's MAC.
    pub fn sign_answer(
        &self,
        msg: &Message,
        request_mac: &[u8],
        now: u64,
        fudge: u16,
    ) -> Result<Vec<u8>, TsigError> {
        let body = msg.encode()?;
        let mac = self.mac_of(&body, Some(request_mac), now, fudge, 0, &[]);
        let rec = self.record(msg.header.id, now, fudge, mac, 0);
        append(&body, &rec)
    }
}

/// Equal in time that does not depend on where they differ.
fn subtle_eq(a: &[u8], b: &[u8]) -> subtle::Choice {
    use subtle::ConstantTimeEq;
    if a.len() != b.len() {
        return subtle::Choice::from(0);
    }
    a.ct_eq(b)
}

/// The bytes with one more additional record.
fn append(body: &[u8], rec: &Record) -> Result<Vec<u8>, TsigError> {
    let mut out = body.to_vec();
    if out.len() < 12 {
        return Err(WireError::Truncated.into());
    }
    let ar = u16::from_be_bytes([out[10], out[11]]).saturating_add(1);
    out[10..12].copy_from_slice(&ar.to_be_bytes());
    super::wire::put_record(&mut out, rec)?;
    Ok(out)
}

/// A message's bytes without its last record when that is a `TSIG`
/// (the additional count one less and the original identifier back),
/// and the `TSIG`'s data.
fn split_tsig(b: &[u8]) -> Result<Option<(Vec<u8>, Tsig)>, TsigError> {
    let m = Message::parse(b)?;
    let Some((_, t)) = m.tsig() else {
        return Ok(None);
    };
    let t = t.clone();
    let start = last_record_start(b)?;
    let mut body = b[..start].to_vec();
    let ar = u16::from_be_bytes([body[10], body[11]]).saturating_sub(1);
    body[10..12].copy_from_slice(&ar.to_be_bytes());
    body[0..2].copy_from_slice(&t.original_id.to_be_bytes());
    Ok(Some((body, t)))
}

/// Where the last record of a message starts.
fn last_record_start(b: &[u8]) -> Result<usize, WireError> {
    let count = |i: usize| -> Result<usize, WireError> {
        Ok(usize::from(u16::from_be_bytes([
            *b.get(i).ok_or(WireError::Truncated)?,
            *b.get(i + 1).ok_or(WireError::Truncated)?,
        ])))
    };
    let qd = count(4)?;
    let rr = count(6)? + count(8)? + count(10)?;
    let mut at = 12;
    for _ in 0..qd {
        at = read_name(b, at)?.1 + 4;
    }
    let mut last = at;
    for _ in 0..rr {
        last = at;
        let after = read_name(b, at)?.1;
        let len = count(after + 8)?;
        at = after + 10 + len;
    }
    Ok(last)
}

/// The words of a `named.conf`-style text: quoted strings, braces and
/// semicolons apart, comments dropped.
fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = text.chars().peekable();
    let flush = |cur: &mut String, out: &mut Vec<String>| {
        if !cur.is_empty() {
            out.push(std::mem::take(cur));
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                flush(&mut cur, &mut out);
                let mut s = String::new();
                for c in chars.by_ref() {
                    if c == '"' {
                        break;
                    }
                    s.push(c);
                }
                out.push(s);
            }
            '#' => {
                flush(&mut cur, &mut out);
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'/') => {
                flush(&mut cur, &mut out);
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '{' | '}' => {
                flush(&mut cur, &mut out);
                out.push(c.to_string());
            }
            ';' => flush(&mut cur, &mut out),
            c if c.is_whitespace() => flush(&mut cur, &mut out),
            c => cur.push(c),
        }
    }
    flush(&mut cur, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dns::types::rtype;

    fn key() -> Key {
        Key::from_spec("hmac-sha256:upd.example.com:c2VjcmV0c2VjcmV0").unwrap()
    }

    #[test]
    fn key_forms() {
        assert_eq!(key().algorithm, Algorithm::HmacSha256);
        assert_eq!(key().secret, b"secretsecret");
        let f = "key \"upd.example.com\" {\n\talgorithm hmac-sha256;\n\tsecret \"c2VjcmV0c2VjcmV0\";\n};\n";
        assert_eq!(Key::from_file(f, "x.key").unwrap(), key());
        let p = "Private-key-format: v1.3\nAlgorithm: 163 (HMAC_SHA256)\nKey: c2VjcmV0c2VjcmV0\nBits: AAA=\n";
        assert_eq!(
            Key::from_file(p, "/k/Kupd.example.com.+163+12345.private").unwrap(),
            key()
        );
        assert_eq!(
            Key::from_spec("n:c2VjcmV0").unwrap().algorithm,
            Algorithm::HmacMd5
        );
        assert!(Key::from_spec("bad").is_err());
        assert!(matches!(
            Key::from_spec("hmac-foo:n:c2VjcmV0"),
            Err(TsigError::Algorithm(_))
        ));
    }

    #[test]
    fn sign_and_verify_both_ways() {
        let k = key();
        let q = Message::query(7, Name::parse("example.com").unwrap(), rtype::SOA, 1, false);
        let (wire, mac) = k.sign(&q, 1_700_000_000, 300).unwrap();
        let parsed = Message::parse(&wire).unwrap();
        assert!(parsed.tsig().is_some());
        let req_mac = k.verify_request(&wire, 1_700_000_010).unwrap();
        assert_eq!(req_mac, mac);
        let mut ans = q.clone();
        ans.header.qr = true;
        let signed = k.sign_answer(&ans, &req_mac, 1_700_000_011, 300).unwrap();
        assert_eq!(k.verify(&signed, &mac), Ok(()));
        let mut tampered = signed.clone();
        tampered[3] ^= 0x01;
        assert_eq!(k.verify(&tampered, &mac), Err(TsigError::BadSig));
        assert_eq!(
            k.verify_request(&wire, 1_700_001_000),
            Err(TsigError::Refused("BADTIME".into()))
        );
        let other = Key::from_spec("hmac-sha256:upd.example.com:b3RoZXI=").unwrap();
        assert_eq!(other.verify(&signed, &mac), Err(TsigError::BadSig));
    }
}
