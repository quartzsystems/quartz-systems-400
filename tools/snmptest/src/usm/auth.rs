// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Authentication protocols: HMAC-MD5-96 and HMAC-SHA-96 (RFC 3414) and the
//! HMAC-SHA-2 protocols of RFC 7860.

use hmac::{Hmac, KeyInit, Mac};
use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha224, Sha256, Sha384, Sha512};

use crate::Error;

/// An authentication protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AuthProto {
    /// `usmNoAuthProtocol`.
    None,
    /// `usmHMACMD5AuthProtocol`.
    Md5,
    /// `usmHMACSHAAuthProtocol`.
    Sha1,
    /// `usmHMAC128SHA224AuthProtocol`.
    Sha224,
    /// `usmHMAC192SHA256AuthProtocol`.
    Sha256,
    /// `usmHMAC256SHA384AuthProtocol`.
    Sha384,
    /// `usmHMAC384SHA512AuthProtocol`.
    Sha512,
}

impl AuthProto {
    /// Every protocol that authenticates.
    pub const ALL: [AuthProto; 6] = [
        AuthProto::Md5,
        AuthProto::Sha1,
        AuthProto::Sha224,
        AuthProto::Sha256,
        AuthProto::Sha384,
        AuthProto::Sha512,
    ];

    /// Its name on the command line (Net-SNMP's, lower case).
    pub fn name(self) -> &'static str {
        match self {
            AuthProto::None => "none",
            AuthProto::Md5 => "md5",
            AuthProto::Sha1 => "sha",
            AuthProto::Sha224 => "sha224",
            AuthProto::Sha256 => "sha256",
            AuthProto::Sha384 => "sha384",
            AuthProto::Sha512 => "sha512",
        }
    }

    /// Parses a name (any case; `sha1` too).
    pub fn parse(s: &str) -> Result<AuthProto, Error> {
        let l = s.to_ascii_lowercase();
        if l == "sha1" {
            return Ok(AuthProto::Sha1);
        }
        [AuthProto::None]
            .into_iter()
            .chain(AuthProto::ALL)
            .find(|p| p.name() == l)
            .ok_or_else(|| Error::Usage(format!("no authentication protocol {s}")))
    }

    /// The `ADDUSRSNMP AUTPCL` value.
    pub fn cl_value(self) -> &'static str {
        match self {
            AuthProto::None => "*NONE",
            AuthProto::Md5 => "*HMACMD5",
            AuthProto::Sha1 => "*HMACSHA",
            AuthProto::Sha224 => "*HMACSHA224",
            AuthProto::Sha256 => "*HMACSHA256",
            AuthProto::Sha384 => "*HMACSHA384",
            AuthProto::Sha512 => "*HMACSHA512",
        }
    }

    /// The length of the message digest carried in `msgAuthenticationParameters`.
    pub fn mac_len(self) -> usize {
        match self {
            AuthProto::None => 0,
            AuthProto::Md5 | AuthProto::Sha1 => 12,
            AuthProto::Sha224 => 16,
            AuthProto::Sha256 => 24,
            AuthProto::Sha384 => 32,
            AuthProto::Sha512 => 48,
        }
    }

    /// The hash of the parts, one after the other.
    pub fn hash(self, parts: &[&[u8]]) -> Vec<u8> {
        fn run<D: Digest>(parts: &[&[u8]]) -> Vec<u8> {
            let mut d = D::new();
            for p in parts {
                d.update(p);
            }
            d.finalize().to_vec()
        }
        match self {
            AuthProto::None => Vec::new(),
            AuthProto::Md5 => run::<Md5>(parts),
            AuthProto::Sha1 => run::<Sha1>(parts),
            AuthProto::Sha224 => run::<Sha224>(parts),
            AuthProto::Sha256 => run::<Sha256>(parts),
            AuthProto::Sha384 => run::<Sha384>(parts),
            AuthProto::Sha512 => run::<Sha512>(parts),
        }
    }

    /// The hash over `n` bytes of `data` repeated (RFC 3414 A.2's first step).
    pub fn hash_repeated(self, data: &[u8], n: usize) -> Vec<u8> {
        fn run<D: Digest>(data: &[u8], n: usize) -> Vec<u8> {
            let mut d = D::new();
            let mut chunk = [0u8; 64];
            let mut at = 0usize;
            let mut done = 0usize;
            while done < n {
                for b in &mut chunk {
                    *b = data[at % data.len()];
                    at += 1;
                }
                let take = (n - done).min(64);
                d.update(&chunk[..take]);
                done += take;
            }
            d.finalize().to_vec()
        }
        if data.is_empty() {
            return self.hash(&[]);
        }
        match self {
            AuthProto::None => Vec::new(),
            AuthProto::Md5 => run::<Md5>(data, n),
            AuthProto::Sha1 => run::<Sha1>(data, n),
            AuthProto::Sha224 => run::<Sha224>(data, n),
            AuthProto::Sha256 => run::<Sha256>(data, n),
            AuthProto::Sha384 => run::<Sha384>(data, n),
            AuthProto::Sha512 => run::<Sha512>(data, n),
        }
    }

    /// The HMAC of `msg` under `key`, cut to [`AuthProto::mac_len`].
    pub fn mac(self, key: &[u8], msg: &[u8]) -> Vec<u8> {
        fn run<M: Mac + KeyInit>(key: &[u8], msg: &[u8]) -> Vec<u8> {
            let mut m = <M as KeyInit>::new_from_slice(key).expect("HMAC takes any key length");
            m.update(msg);
            m.finalize().into_bytes().to_vec()
        }
        let mut full = match self {
            AuthProto::None => return Vec::new(),
            AuthProto::Md5 => run::<Hmac<Md5>>(key, msg),
            AuthProto::Sha1 => run::<Hmac<Sha1>>(key, msg),
            AuthProto::Sha224 => run::<Hmac<Sha224>>(key, msg),
            AuthProto::Sha256 => run::<Hmac<Sha256>>(key, msg),
            AuthProto::Sha384 => run::<Hmac<Sha384>>(key, msg),
            AuthProto::Sha512 => run::<Hmac<Sha512>>(key, msg),
        };
        full.truncate(self.mac_len());
        full
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::target::hex;

    #[test]
    fn hmac_rfc2202_and_4231() {
        // RFC 2202 test case 2 (MD5 and SHA-1), RFC 4231 test case 2 (SHA-2).
        let (k, m) = (
            b"Jefe".as_slice(),
            b"what do ya want for nothing?".as_slice(),
        );
        assert_eq!(hex(&AuthProto::Md5.mac(k, m)), "750c783e6ab0b503eaa86e31");
        assert_eq!(hex(&AuthProto::Sha1.mac(k, m)), "effcdf6ae5eb2fa2d27416d5");
        assert_eq!(
            hex(&AuthProto::Sha256.mac(k, m)),
            "5bdcc146bf60754e6a042426089575c75a003f089d273983"
        );
        assert_eq!(
            hex(&AuthProto::Sha224.mac(k, m)),
            "a30e01098bc6dbbf45690f3a7e9e6d0f"
        );
    }

    #[test]
    fn names_round_trip() {
        for p in AuthProto::ALL {
            assert_eq!(AuthProto::parse(p.name()).unwrap(), p);
        }
        assert_eq!(AuthProto::parse("SHA1").unwrap(), AuthProto::Sha1);
        assert!(AuthProto::parse("sha3").is_err());
    }
}
