// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The checks the SNMP commands share, each refusing with IBM's
//! message ID: internet addresses and masks, community and user names,
//! text the agent answers as a `DisplayString`, engine IDs, object
//! identifiers. Reason codes of `TCP402D` are in docs/SNMP.md §3.4.

use std::net::IpAddr;

use super::Refusal;
use crate::oid::Oid;

/// An internet address is not valid.
pub const ADDR_NOT_VALID: &str = "TCP4002";
/// A community name is required.
pub const COM_REQUIRED: &str = "TCP4003";
/// A community name is not valid.
pub const COM_NOT_VALID: &str = "TCP4004";
/// The system contact is not valid.
pub const CONTACT_NOT_VALID: &str = "TCP4005";
/// The system location is not valid.
pub const LOCATION_NOT_VALID: &str = "TCP4006";
/// An address mask is not valid.
pub const MASK_NOT_VALID: &str = "TCP4007";
/// An address is listed twice.
pub const ADDR_TWICE: &str = "TCP400E";
/// A trap manager is listed twice.
pub const TRPMGR_TWICE: &str = "TCP4022";
/// The default subagent timeout is above the maximum.
pub const TIMEOUT_NOT_VALID: &str = "TCP4019";
/// A user name is required.
pub const USER_REQUIRED: &str = "TCP4021";
/// A parameter's value is not valid (keyword, reason code).
pub const PARM_NOT_VALID: &str = "TCP402D";

/// `TCP402D` reasons.
pub mod reason {
    /// The engine ID is not 10 to 64 hexadecimal digits.
    pub const ENGINE_ID: u16 = 1;
    /// A user name is longer than 32 or holds a character that is not
    /// printable ASCII.
    pub const USER_NAME: u16 = 2;
    /// A key is not hexadecimal or not the length its protocol needs.
    pub const KEY: u16 = 3;
    /// A password is shorter than 8 characters (RFC 3414 §11.2).
    pub const PASSWORD_SHORT: u16 = 4;
    /// An object identifier is not valid.
    pub const OBJECT_ID: u16 = 5;
    /// The VACM rule exists already.
    pub const RULE_EXISTS: u16 = 6;
    /// The VACM rule does not exist.
    pub const RULE_MISSING: u16 = 7;
    /// A value is listed twice.
    pub const TWICE: u16 = 8;
    /// The local trap manager's user is not an SNMP v3 user.
    pub const NO_SUCH_USER: u16 = 9;
    /// A trap manager's message type needs a user, or a community.
    pub const TRAP_KIND: u16 = 10;
    /// The text holds a character that is not printable ASCII.
    pub const NOT_ASCII: u16 = 11;
    /// The user's keys are localized and cannot be changed to another
    /// type here: the passwords must be given again.
    pub const KEY_TYPE: u16 = 12;
}

/// The most manager addresses a community has, and the most trap
/// managers.
pub const MAX_ADDRESSES: usize = 300;
/// The longest community name the commands take.
pub const MAX_COMMUNITY: usize = 255;
/// The longest SNMP v3 user name (RFC 3414 `SnmpAdminString (1..32)`).
pub const MAX_USER: usize = 32;
/// The longest `SYSD`, `SYSCONTACT` and `SYSLOC`.
pub const MAX_TEXT: usize = 255;

/// Whether every character is printable ASCII (a `DisplayString`).
#[must_use]
pub fn printable(s: &str) -> bool {
    s.chars().all(|c| (' '..='~').contains(&c))
}

/// An internet address, IPv4 or IPv6, in the form a command takes.
///
/// # Errors
/// `TCP4002` with the address.
pub fn address(text: &str) -> Result<IpAddr, Refusal> {
    let t = text.trim();
    t.parse::<IpAddr>()
        .map_err(|_| Refusal::new(ADDR_NOT_VALID, &["", "", t]))
}

/// A mask for `addr`: an address of its family, or a prefix length (0
/// to 32 for IPv4, 0 to 128 for IPv6). The mask as an address.
///
/// # Errors
/// `TCP4007` with the mask.
pub fn mask(addr: IpAddr, text: &str) -> Result<IpAddr, Refusal> {
    let t = text.trim();
    let bad = || Refusal::new(MASK_NOT_VALID, &["", "", t]);
    if let Ok(bits) = t.parse::<u8>() {
        return match addr {
            IpAddr::V4(_) if bits <= 32 => {
                let m = u32::MAX.checked_shl(32 - u32::from(bits)).unwrap_or(0);
                Ok(IpAddr::V4(m.into()))
            }
            IpAddr::V6(_) if bits <= 128 => {
                let m = u128::MAX.checked_shl(128 - u32::from(bits)).unwrap_or(0);
                Ok(IpAddr::V6(m.into()))
            }
            _ => Err(bad()),
        };
    }
    match (addr, t.parse::<IpAddr>().map_err(|_| bad())?) {
        (IpAddr::V4(_), m @ IpAddr::V4(_)) | (IpAddr::V6(_), m @ IpAddr::V6(_)) => Ok(m),
        _ => Err(bad()),
    }
}

/// Whether `peer` falls within `addr` under `mask`.
#[must_use]
pub fn matches(addr: IpAddr, mask: IpAddr, peer: IpAddr) -> bool {
    let peer = match (addr, peer) {
        (IpAddr::V4(_), IpAddr::V6(p)) => p.to_ipv4_mapped().map_or(peer, IpAddr::V4),
        _ => peer,
    };
    match (addr, mask, peer) {
        (IpAddr::V4(a), IpAddr::V4(m), IpAddr::V4(p)) => {
            let m = u32::from(m);
            u32::from(a) & m == u32::from(p) & m
        }
        (IpAddr::V6(a), IpAddr::V6(m), IpAddr::V6(p)) => {
            let m = u128::from(m);
            u128::from(a) & m == u128::from(p) & m
        }
        _ => false,
    }
}

/// A community name: 1 to 255 characters; with translation to ASCII
/// (`ASCIICOM(*YES)`), printable ASCII only.
///
/// # Errors
/// `TCP4003` when empty, `TCP4004` when too long or not translatable.
pub fn community(name: &str, ascii: bool) -> Result<(), Refusal> {
    if name.is_empty() {
        return Err(Refusal::new(COM_REQUIRED, &[]));
    }
    if name.len() > MAX_COMMUNITY
        || (ascii && !printable(name))
        || !name.chars().all(ccsid::is_representable)
    {
        return Err(Refusal::new(
            COM_NOT_VALID,
            &[&name.len().to_string(), name],
        ));
    }
    Ok(())
}

/// A user name: 1 to 32 characters of printable ASCII, no blank.
///
/// # Errors
/// `TCP4021` when empty, `TCP402D` reason 2 otherwise.
pub fn user_name(kwd: &str, name: &str) -> Result<(), Refusal> {
    if name.is_empty() {
        return Err(Refusal::new(USER_REQUIRED, &[]));
    }
    if name.len() > MAX_USER || !printable(name) || name.contains(' ') {
        return Err(Refusal::parm(kwd, reason::USER_NAME));
    }
    Ok(())
}

/// `SYSD`, `SYSCONTACT` or `SYSLOC`'s text: printable ASCII, at most
/// 255 characters.
///
/// # Errors
/// `TCP4005` for the contact, `TCP4006` for the location, `TCP402D`
/// reason 11 for the description.
pub fn display_text(kwd: &str, text: &str) -> Result<(), Refusal> {
    if text.len() <= MAX_TEXT && printable(text) {
        return Ok(());
    }
    let len = text.len().to_string();
    Err(match kwd {
        "SYSCONTACT" => Refusal::new(CONTACT_NOT_VALID, &[&len, text]),
        "SYSLOC" => Refusal::new(LOCATION_NOT_VALID, &[&len, text]),
        _ => Refusal::parm(kwd, reason::NOT_ASCII),
    })
}

/// Hexadecimal text as bytes (an even number of digits, no `X'...'`).
#[must_use]
pub fn hex(text: &str) -> Option<Vec<u8>> {
    let t = text.trim();
    let t = t
        .strip_prefix("0x")
        .or_else(|| t.strip_prefix("0X"))
        .unwrap_or(t);
    if t.is_empty() || !t.len().is_multiple_of(2) {
        return None;
    }
    (0..t.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(t.get(i..i + 2)?, 16).ok())
        .collect()
}

/// Bytes as uppercase hexadecimal.
#[must_use]
pub fn to_hex(b: &[u8]) -> String {
    use std::fmt::Write as _;
    b.iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02X}");
        s
    })
}

/// An engine ID (`SNMPENGID`): 10 to 64 hexadecimal digits, 5 to 32
/// octets (RFC 3411 `SnmpEngineID`).
///
/// # Errors
/// `TCP402D` reason 1.
pub fn engine_id(text: &str) -> Result<Vec<u8>, Refusal> {
    hex(text)
        .filter(|b| (5..=32).contains(&b.len()))
        .ok_or_else(|| Refusal::parm("SNMPENGID", reason::ENGINE_ID))
}

/// An object identifier in dotted form (`OBJID`).
///
/// # Errors
/// `TCP402D` reason 5.
pub fn object_id(text: &str) -> Result<Oid, Refusal> {
    text.trim()
        .trim_start_matches('.')
        .parse::<Oid>()
        .map_err(|_| Refusal::parm("OBJID", reason::OBJECT_ID))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_and_masks() {
        let a = address("10.1.2.3").unwrap();
        assert_eq!(mask(a, "255.255.0.0").unwrap().to_string(), "255.255.0.0");
        assert_eq!(mask(a, "24").unwrap().to_string(), "255.255.255.0");
        assert_eq!(mask(a, "0").unwrap().to_string(), "0.0.0.0");
        assert_eq!(mask(a, "33").unwrap_err().id, MASK_NOT_VALID);
        assert_eq!(mask(a, "ffff::").unwrap_err().id, MASK_NOT_VALID);
        assert_eq!(address("10.1.2").unwrap_err().id, ADDR_NOT_VALID);
        let m = mask(a, "255.255.0.0").unwrap();
        assert!(matches(a, m, "10.1.99.1".parse().unwrap()));
        assert!(matches(a, m, "::ffff:10.1.99.1".parse().unwrap()));
        assert!(!matches(a, m, "10.2.0.1".parse().unwrap()));
        let v6 = address("fd00::1").unwrap();
        let m6 = mask(v6, "64").unwrap();
        assert!(matches(v6, m6, "fd00::99".parse().unwrap()));
        assert!(!matches(v6, m6, "fd01::1".parse().unwrap()));
    }

    #[test]
    fn names_and_text() {
        assert_eq!(community("", true).unwrap_err().id, COM_REQUIRED);
        assert!(community("public", true).is_ok());
        assert_eq!(community("caf\u{e9}", true).unwrap_err().id, COM_NOT_VALID);
        assert!(community("caf\u{e9}", false).is_ok());
        assert_eq!(
            community(&"x".repeat(256), false).unwrap_err().id,
            COM_NOT_VALID
        );
        assert_eq!(user_name("USRNAME", "").unwrap_err().id, USER_REQUIRED);
        assert_eq!(
            user_name("USRNAME", &"u".repeat(33)).unwrap_err(),
            Refusal::parm("USRNAME", reason::USER_NAME)
        );
        assert!(user_name("USRNAME", "monitor1").is_ok());
        assert_eq!(
            display_text("SYSCONTACT", "\u{e9}").unwrap_err().id,
            CONTACT_NOT_VALID
        );
        assert_eq!(
            display_text("SYSLOC", "\u{e9}").unwrap_err().id,
            LOCATION_NOT_VALID
        );
    }

    #[test]
    fn engine_ids_and_oids() {
        assert_eq!(
            engine_id("800079D904515334303000").unwrap(),
            hex("800079D904515334303000").unwrap()
        );
        assert!(engine_id("80007").is_err());
        assert!(engine_id("8000").is_err());
        assert!(engine_id(&"00".repeat(33)).is_err());
        assert_eq!(to_hex(&[0x80, 0x0a]), "800A");
        assert_eq!(
            object_id(".1.3.6.1.2.1").unwrap().arcs(),
            &[1, 3, 6, 1, 2, 1]
        );
        assert!(object_id("1.x").is_err());
    }
}
