// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Random bytes from the kernel (`getrandom(2)`), with no fallback: a
//! salt, seed, handle or ticket is never made from the clock.

/// The system has no random source; the operation that needed one fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the system's random source is not available")]
pub struct NoRandom;

/// Fill `buf` from the kernel.
pub fn fill(buf: &mut [u8]) -> Result<(), NoRandom> {
    getrandom::fill(buf).map_err(|_| NoRandom)
}

/// `N` random bytes.
pub fn bytes<const N: usize>() -> Result<[u8; N], NoRandom> {
    let mut b = [0u8; N];
    fill(&mut b)?;
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_draws_differ() {
        assert_ne!(bytes::<16>().unwrap(), bytes::<16>().unwrap());
    }
}
