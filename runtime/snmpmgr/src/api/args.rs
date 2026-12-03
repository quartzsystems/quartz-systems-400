// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The arguments every function checks: the host (an IPv4 or IPv6
//! address or a host name, at port 161; QS/400 also takes `:port` after
//! an IPv4 address or a name and `[address]:port`), the time-out (1 to
//! 100 seconds) and the community (1 to 255 bytes, sent as given).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::time::Duration;

use mi::Job;
use snmp::client::Options;

use crate::consts::*;
use crate::mem::{self, Codec};

/// The agent's port.
pub const SNMP_PORT: u16 = 161;

/// The address of a host argument.
///
/// # Errors
/// `API_RC_INVALID_HOST_POINTER`, `API_RC_INVALID_IP_ADDRESS` or
/// `API_RC_UNKNOWN_HOST`.
pub fn host(j: &Job, codec: Codec, p: u128) -> Result<SocketAddr, i32> {
    if mem::is_null(p) {
        return Err(API_RC_INVALID_HOST_POINTER);
    }
    let text = codec.arg(j, p).ok_or(API_RC_INVALID_POINTER)?;
    resolve(text.trim())
}

/// A host's text as an address.
///
/// # Errors
/// `API_RC_INVALID_IP_ADDRESS` for an address that is not one,
/// `API_RC_UNKNOWN_HOST` for a name that does not resolve.
pub fn resolve(text: &str) -> Result<SocketAddr, i32> {
    if text.is_empty() || !text.chars().all(|c| c.is_ascii_graphic()) {
        return Err(API_RC_UNKNOWN_HOST);
    }
    let (name, port) = split_port(text)?;
    if name.contains(':') {
        let a: Ipv6Addr = name.parse().map_err(|_| API_RC_INVALID_IP_ADDRESS)?;
        if a.is_unspecified() || a.is_multicast() {
            return Err(API_RC_INVALID_IP_ADDRESS);
        }
        return Ok(SocketAddr::new(IpAddr::V6(a), port));
    }
    if name.chars().all(|c| c.is_ascii_digit() || c == '.') {
        let a: Ipv4Addr = name.parse().map_err(|_| API_RC_INVALID_IP_ADDRESS)?;
        // An address whose network or host part is all zeros or ones.
        if a.is_unspecified() || a.is_broadcast() || a.octets()[0] == 0 || a.is_multicast() {
            return Err(API_RC_INVALID_IP_ADDRESS);
        }
        return Ok(SocketAddr::new(IpAddr::V4(a), port));
    }
    (name, port)
        .to_socket_addrs()
        .ok()
        .and_then(|mut it| it.next())
        .ok_or(API_RC_UNKNOWN_HOST)
}

/// The host and the port QS/400 lets follow it.
fn split_port(text: &str) -> Result<(&str, u16), i32> {
    let port = |p: &str| {
        p.parse::<u16>()
            .ok()
            .filter(|n| *n != 0)
            .ok_or(API_RC_INVALID_IP_ADDRESS)
    };
    if let Some(rest) = text.strip_prefix('[') {
        let (a, after) = rest.split_once(']').ok_or(API_RC_INVALID_IP_ADDRESS)?;
        return match after {
            "" => Ok((a, SNMP_PORT)),
            _ => Ok((
                a,
                port(after.strip_prefix(':').ok_or(API_RC_INVALID_IP_ADDRESS)?)?,
            )),
        };
    }
    match text.matches(':').count() {
        1 => {
            let (a, p) = text.split_once(':').unwrap_or((text, ""));
            Ok((a, port(p)?))
        }
        _ => Ok((text, SNMP_PORT)),
    }
}

/// The client's waits for a time-out in seconds: up to three attempts
/// sharing it.
///
/// # Errors
/// `API_RC_INVALID_TIMEOUT_PARM` outside 1 to 100.
pub fn timeout(v: i64) -> Result<Options, i32> {
    let secs = mem_u32(v);
    if !(1..=100).contains(&secs) {
        return Err(API_RC_INVALID_TIMEOUT_PARM);
    }
    let attempts = secs.min(3);
    Ok(Options {
        timeout: Duration::from_millis(u64::from(secs) * 1000 / u64::from(attempts)),
        retries: attempts - 1,
        ..Options::default()
    })
}

/// The low 32 bits of an `unsigned long` argument.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn mem_u32(v: i64) -> u32 {
    v as u32
}

/// A community argument's bytes, as given.
///
/// # Errors
/// `API_RC_INVALID_COMMUNITY_POINTER`, or
/// `API_RC_INVALID_COMMUNITY_NAME_LENGTH` outside 1 to 255.
pub fn community(j: &Job, p: u128, len: i64) -> Result<Vec<u8>, i32> {
    if mem::is_null(p) {
        return Err(API_RC_INVALID_COMMUNITY_POINTER);
    }
    let n = mem_u32(len);
    if !(1..=255).contains(&n) {
        return Err(API_RC_INVALID_COMMUNITY_NAME_LENGTH);
    }
    mem::bytes(j, p, n as usize)
        .map(|b| b.to_vec())
        .ok_or(API_RC_INVALID_POINTER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        assert_eq!(
            resolve("127.0.0.1"),
            Ok(SocketAddr::from(([127, 0, 0, 1], 161)))
        );
        assert_eq!(
            resolve("127.0.0.1:1161"),
            Ok(SocketAddr::from(([127, 0, 0, 1], 1161)))
        );
        assert_eq!(resolve("::1").unwrap().port(), 161);
        assert_eq!(resolve("[::1]:16100").unwrap().port(), 16100);
        assert_eq!(resolve("999.1.1.1"), Err(API_RC_INVALID_IP_ADDRESS));
        assert_eq!(resolve("1.2.3"), Err(API_RC_INVALID_IP_ADDRESS));
        assert_eq!(resolve("0.0.0.0"), Err(API_RC_INVALID_IP_ADDRESS));
        assert_eq!(resolve("255.255.255.255"), Err(API_RC_INVALID_IP_ADDRESS));
        assert_eq!(resolve("1:2:3:zz::1"), Err(API_RC_INVALID_IP_ADDRESS));
        assert_eq!(resolve("1.2.3.4:0"), Err(API_RC_INVALID_IP_ADDRESS));
        assert_eq!(resolve("no-such-host.invalid"), Err(API_RC_UNKNOWN_HOST));
        assert_eq!(resolve(""), Err(API_RC_UNKNOWN_HOST));
    }

    #[test]
    fn timeouts() {
        assert_eq!(timeout(0).err(), Some(API_RC_INVALID_TIMEOUT_PARM));
        assert_eq!(timeout(101).err(), Some(API_RC_INVALID_TIMEOUT_PARM));
        let o = timeout(1).unwrap();
        assert_eq!((o.timeout, o.retries), (Duration::from_secs(1), 0));
        let o = timeout(30).unwrap();
        assert_eq!((o.timeout, o.retries), (Duration::from_secs(10), 2));
    }
}
