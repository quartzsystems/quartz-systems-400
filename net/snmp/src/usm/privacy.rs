// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Privacy: DES-CBC (RFC 3414 §8.1.1) and AES in CFB-128 (RFC 3826
//! §3.1, the same for 192 and 256-bit keys), and the salts they take.

use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};

use super::proto::PrivProtocol;

/// Where `msgPrivacyParameters` come from: a counter per protocol
/// family, started at a value no other run of the engine is likely to
/// have used.
#[derive(Debug, Clone)]
pub struct Salt {
    boots: u32,
    des: u32,
    aes: u64,
}

impl Salt {
    /// Counters started from the clock and the process's hash keys. `boots`
    /// is the sending engine's own `snmpEngineBoots`, the first half of a
    /// DES salt.
    #[must_use]
    pub fn new(boots: u32) -> Self {
        use std::hash::{BuildHasher, Hasher};
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        h.write_u128(now);
        h.write_u32(std::process::id());
        let r = h.finish();
        Self::starting(boots, r)
    }

    /// Counters from a known start (tests).
    #[must_use]
    pub fn starting(boots: u32, start: u64) -> Self {
        Self {
            boots,
            des: (start >> 32) as u32,
            aes: start,
        }
    }

    /// The next 8-byte salt for `p`.
    pub fn next(&mut self, p: PrivProtocol) -> [u8; 8] {
        let mut s = [0u8; 8];
        if p == PrivProtocol::Des {
            self.des = self.des.wrapping_add(1);
            s[..4].copy_from_slice(&self.boots.to_be_bytes());
            s[4..].copy_from_slice(&self.des.to_be_bytes());
        } else {
            self.aes = self.aes.wrapping_add(1);
            s.copy_from_slice(&self.aes.to_be_bytes());
        }
        s
    }
}

/// Decryption failed (`decryptionError`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the scoped PDU could not be decrypted")]
pub struct DecryptError;

/// Encrypts a scoped PDU's bytes. `key` is the localized privacy key at
/// [`PrivProtocol::key_len`]; `boots` and `time` are the authoritative
/// engine's, as the message carries them.
#[must_use]
pub fn encrypt(
    p: PrivProtocol,
    key: &[u8],
    boots: u32,
    time: u32,
    salt: [u8; 8],
    plain: &[u8],
) -> Vec<u8> {
    let mut data = plain.to_vec();
    if p == PrivProtocol::Des {
        let (c, mut prev) = des_setup(key, salt);
        data.resize(plain.len().div_ceil(8) * 8, 0);
        for chunk in data.as_chunks_mut::<8>().0 {
            let mut block = des::cipher::Block::<des::Des>::from(xor8(*chunk, prev));
            c.encrypt_block(&mut block);
            prev = block.into();
            *chunk = prev;
        }
    } else {
        aes_cfb(key, aes_iv(boots, time, salt), &mut data, true);
    }
    data
}

/// Decrypts what [`encrypt`] made. DES's padding stays on the end.
///
/// # Errors
/// [`DecryptError`] when the salt is not 8 bytes or DES's data is not
/// whole blocks.
pub fn decrypt(
    p: PrivProtocol,
    key: &[u8],
    boots: u32,
    time: u32,
    salt: &[u8],
    cipher: &[u8],
) -> Result<Vec<u8>, DecryptError> {
    let salt: [u8; 8] = salt.try_into().map_err(|_| DecryptError)?;
    if p != PrivProtocol::Des {
        let mut data = cipher.to_vec();
        aes_cfb(key, aes_iv(boots, time, salt), &mut data, false);
        return Ok(data);
    }
    let (blocks, rest) = cipher.as_chunks::<8>();
    if !rest.is_empty() {
        return Err(DecryptError);
    }
    let (c, mut prev) = des_setup(key, salt);
    let mut out = Vec::with_capacity(cipher.len());
    for chunk in blocks {
        let mut block = des::cipher::Block::<des::Des>::from(*chunk);
        c.decrypt_block(&mut block);
        out.extend_from_slice(&xor8(block.into(), prev));
        prev = *chunk;
    }
    Ok(out)
}

fn xor8(a: [u8; 8], b: [u8; 8]) -> [u8; 8] {
    std::array::from_fn(|i| a[i] ^ b[i])
}

/// DES's cipher (the key's first 8 bytes) and IV (the pre-IV, its last
/// 8, XOR the salt).
fn des_setup(key: &[u8], salt: [u8; 8]) -> (des::Des, [u8; 8]) {
    let c = des::Des::new_from_slice(&key[..8]).expect("an 8-byte DES key");
    let mut iv = [0u8; 8];
    for i in 0..8 {
        iv[i] = key[8 + i] ^ salt[i];
    }
    (c, iv)
}

/// RFC 3826 §3.1.2.1: boots, time, then the salt.
fn aes_iv(boots: u32, time: u32, salt: [u8; 8]) -> [u8; 16] {
    let mut iv = [0u8; 16];
    iv[..4].copy_from_slice(&boots.to_be_bytes());
    iv[4..8].copy_from_slice(&time.to_be_bytes());
    iv[8..].copy_from_slice(&salt);
    iv
}

/// CFB with 128-bit segments over any AES key length, in place.
pub(crate) fn aes_cfb(key: &[u8], iv: [u8; 16], data: &mut [u8], encrypt: bool) {
    match key.len() {
        16 => cfb(
            &aes::Aes128::new_from_slice(key).expect("key"),
            iv,
            data,
            encrypt,
        ),
        24 => cfb(
            &aes::Aes192::new_from_slice(key).expect("key"),
            iv,
            data,
            encrypt,
        ),
        _ => cfb(
            &aes::Aes256::new_from_slice(&key[..32]).expect("key"),
            iv,
            data,
            encrypt,
        ),
    }
}

fn cfb<C: BlockCipherEncrypt<BlockSize = aes::cipher::consts::U16>>(
    c: &C,
    iv: [u8; 16],
    data: &mut [u8],
    encrypt: bool,
) {
    let mut reg = aes::Block::from(iv);
    for chunk in data.chunks_mut(16) {
        c.encrypt_block(&mut reg);
        let mut next = [0u8; 16];
        for (i, b) in chunk.iter_mut().enumerate() {
            let x = *b ^ reg[i];
            next[i] = if encrypt { x } else { *b };
            *b = x;
        }
        reg = aes::Block::from(next);
    }
}
