// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Privacy protocols: DES-CBC (RFC 3414 8.1) and AES-CFB-128 (RFC 3826), with
//! AES-192 and AES-256 keyed as Net-SNMP keys them. CBC and CFB are written
//! here over the block ciphers.

use aes::cipher::{Array, BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use aes::{Aes128, Aes192, Aes256};
use des::Des;

use crate::Error;

/// A privacy protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrivProto {
    /// `usmNoPrivProtocol`.
    None,
    /// `usmDESPrivProtocol`.
    Des,
    /// `usmAesCfb128Protocol`.
    Aes128,
    /// AES-192 in CFB (draft-blumenthal-aes-usm-04).
    Aes192,
    /// AES-256 in CFB (draft-blumenthal-aes-usm-04).
    Aes256,
}

impl PrivProto {
    /// Every protocol that encrypts.
    pub const ALL: [PrivProto; 4] = [
        PrivProto::Des,
        PrivProto::Aes128,
        PrivProto::Aes192,
        PrivProto::Aes256,
    ];

    /// Its name on the command line (Net-SNMP's, lower case).
    pub fn name(self) -> &'static str {
        match self {
            PrivProto::None => "none",
            PrivProto::Des => "des",
            PrivProto::Aes128 => "aes",
            PrivProto::Aes192 => "aes192",
            PrivProto::Aes256 => "aes256",
        }
    }

    /// Parses a name (any case; `aes128` too).
    pub fn parse(s: &str) -> Result<PrivProto, Error> {
        let l = s.to_ascii_lowercase();
        if l == "aes128" {
            return Ok(PrivProto::Aes128);
        }
        [PrivProto::None]
            .into_iter()
            .chain(PrivProto::ALL)
            .find(|p| p.name() == l)
            .ok_or_else(|| Error::Usage(format!("no privacy protocol {s}")))
    }

    /// The `ADDUSRSNMP PVYPCL` value.
    pub fn cl_value(self) -> &'static str {
        match self {
            PrivProto::None => "*NONE",
            PrivProto::Des => "*CBCDES",
            PrivProto::Aes128 => "*CFBAES",
            PrivProto::Aes192 => "*CFBAES192",
            PrivProto::Aes256 => "*CFBAES256",
        }
    }

    /// How many bytes of the localized privacy key it takes.
    pub fn key_len(self) -> usize {
        match self {
            PrivProto::None => 0,
            PrivProto::Des | PrivProto::Aes128 => 16,
            PrivProto::Aes192 => 24,
            PrivProto::Aes256 => 32,
        }
    }

    /// Encrypts a scoped PDU: the ciphertext. `salt` is the 8 bytes sent as
    /// `msgPrivacyParameters`; `boots` and `time` the authoritative engine's.
    pub fn encrypt(
        self,
        key: &[u8],
        boots: u32,
        time: u32,
        salt: &[u8; 8],
        data: &[u8],
    ) -> Vec<u8> {
        match self {
            PrivProto::None => data.to_vec(),
            PrivProto::Des => des_cbc(key, *salt, data, true).unwrap_or_default(),
            _ => aes_cfb(self, key, &aes_iv(boots, time, *salt), data, true),
        }
    }

    /// Decrypts an encrypted scoped PDU.
    pub fn decrypt(
        self,
        key: &[u8],
        boots: u32,
        time: u32,
        salt: &[u8],
        data: &[u8],
    ) -> Result<Vec<u8>, Error> {
        let salt: &[u8; 8] = salt
            .try_into()
            .map_err(|_| Error::Crypto(format!("privacy parameters of {} bytes", salt.len())))?;
        match self {
            PrivProto::None => Ok(data.to_vec()),
            PrivProto::Des => des_cbc(key, *salt, data, false),
            _ => Ok(aes_cfb(self, key, &aes_iv(boots, time, *salt), data, false)),
        }
    }
}

/// RFC 3826 3.1.2.1: boots, time and the salt.
fn aes_iv(boots: u32, time: u32, salt: [u8; 8]) -> [u8; 16] {
    let mut iv = [0u8; 16];
    iv[..4].copy_from_slice(&boots.to_be_bytes());
    iv[4..8].copy_from_slice(&time.to_be_bytes());
    iv[8..].copy_from_slice(&salt);
    iv
}

/// DES-CBC with the key's first 8 bytes and the IV from its last 8 XOR the
/// salt (RFC 3414 8.1.1.1). Encryption pads with zeros to 8 bytes.
fn des_cbc(key: &[u8], salt: [u8; 8], data: &[u8], encrypt: bool) -> Result<Vec<u8>, Error> {
    if key.len() < 16 {
        return Err(Error::Crypto("DES key shorter than 16 bytes".into()));
    }
    if !encrypt && !data.len().is_multiple_of(8) {
        return Err(Error::Crypto(format!(
            "DES ciphertext of {} bytes, not a multiple of 8",
            data.len()
        )));
    }
    let c = Des::new_from_slice(&key[..8]).map_err(|e| Error::Crypto(e.to_string()))?;
    let mut prev = [0u8; 8];
    for (i, p) in prev.iter_mut().enumerate() {
        *p = key[8 + i] ^ salt[i];
    }
    let mut buf = data.to_vec();
    while !buf.len().is_multiple_of(8) {
        buf.push(0);
    }
    for block in buf.chunks_mut(8) {
        if encrypt {
            for (b, p) in block.iter_mut().zip(prev) {
                *b ^= p;
            }
            let mut a = Array::try_from(&*block).expect("8 bytes");
            c.encrypt_block(&mut a);
            block.copy_from_slice(&a);
            prev.copy_from_slice(block);
        } else {
            let saved: [u8; 8] = (&*block).try_into().expect("8 bytes");
            let mut a = Array::try_from(&*block).expect("8 bytes");
            c.decrypt_block(&mut a);
            for ((b, x), p) in block.iter_mut().zip(a.iter()).zip(prev) {
                *b = x ^ p;
            }
            prev = saved;
        }
    }
    Ok(buf)
}

/// AES in CFB-128 with no padding.
fn aes_cfb(p: PrivProto, key: &[u8], iv: &[u8; 16], data: &[u8], encrypt: bool) -> Vec<u8> {
    let n = p.key_len().min(key.len());
    let enc: Box<dyn Fn(&mut [u8; 16])> = match p {
        PrivProto::Aes192 => {
            let c = Aes192::new_from_slice(&key[..n]).expect("24-byte key");
            Box::new(move |b| block(&c, b))
        }
        PrivProto::Aes256 => {
            let c = Aes256::new_from_slice(&key[..n]).expect("32-byte key");
            Box::new(move |b| block(&c, b))
        }
        _ => {
            let c = Aes128::new_from_slice(&key[..n]).expect("16-byte key");
            Box::new(move |b| block(&c, b))
        }
    };
    let mut reg = *iv;
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks(16) {
        let mut ks = reg;
        enc(&mut ks);
        let mut next = [0u8; 16];
        for (i, x) in chunk.iter().enumerate() {
            let y = x ^ ks[i];
            out.push(y);
            next[i] = if encrypt { y } else { *x };
        }
        reg = next;
    }
    out
}

fn block<C: BlockCipherEncrypt<BlockSize = aes::cipher::consts::U16>>(c: &C, b: &mut [u8; 16]) {
    let mut a = Array::from(*b);
    c.encrypt_block(&mut a);
    b.copy_from_slice(&a);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn aes_cfb128_sp800_38a_f3_13() {
        let key = unhex("2b7e151628aed2a6abf7158809cf4f3c");
        let iv: [u8; 16] = unhex("000102030405060708090a0b0c0d0e0f")
            .try_into()
            .unwrap();
        let pt = unhex("6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51");
        let ct = aes_cfb(PrivProto::Aes128, &key, &iv, &pt, true);
        assert_eq!(
            ct,
            unhex("3b3fd92eb72dad20333449f8e83cfb4ac8a64537a0b3a93fcde3cdad9f1ce58b")
        );
        assert_eq!(aes_cfb(PrivProto::Aes128, &key, &iv, &ct, false), pt);
    }

    #[test]
    fn aes256_cfb128_sp800_38a_f3_17() {
        let key = unhex("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4");
        let iv: [u8; 16] = unhex("000102030405060708090a0b0c0d0e0f")
            .try_into()
            .unwrap();
        let pt = unhex("6bc1bee22e409f96e93d7e117393172a");
        let ct = aes_cfb(PrivProto::Aes256, &key, &iv, &pt, true);
        assert_eq!(ct, unhex("dc7e84bfda79164b7ecd8486985d3860"));
    }

    #[test]
    fn des_cbc_round_trip_and_known_block() {
        // FIPS 81 B.1's CBC example: key 0123456789abcdef, IV 1234567890abcdef.
        let mut key = unhex("0123456789abcdef");
        key.extend(unhex("1234567890abcdef"));
        let salt = [0u8; 8];
        let pt = b"Now is the time for all ";
        let ct = des_cbc(&key, salt, pt, true).unwrap();
        assert_eq!(
            ct,
            unhex("e5c7cdde872bf27c43e934008c389c0f683788499a7c05f6")
        );
        assert_eq!(des_cbc(&key, salt, &ct, false).unwrap(), pt);
        // Salt changes the IV; odd lengths are padded; bad lengths refused.
        let s = [9u8; 8];
        let ct2 = PrivProto::Des.encrypt(&key, 1, 2, &s, b"abc");
        assert_eq!(ct2.len(), 8);
        assert_eq!(
            &PrivProto::Des.decrypt(&key, 1, 2, &s, &ct2).unwrap()[..3],
            b"abc"
        );
        assert!(PrivProto::Des.decrypt(&key, 1, 2, &s, &ct2[..7]).is_err());
        assert!(PrivProto::Des.decrypt(&key, 1, 2, &s[..7], &ct2).is_err());
    }

    #[test]
    fn aes_iv_layout() {
        let iv = aes_iv(0x0102_0304, 0x0506_0708, [9, 10, 11, 12, 13, 14, 15, 16]);
        assert_eq!(iv, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]);
        let key = [7u8; 32];
        for p in PrivProto::ALL {
            let ct = p.encrypt(&key, 3, 4, &[1; 8], b"scoped pdu bytes!");
            assert_eq!(
                &p.decrypt(&key, 3, 4, &[1; 8], &ct).unwrap()[..17],
                b"scoped pdu bytes!"
            );
        }
    }
}
