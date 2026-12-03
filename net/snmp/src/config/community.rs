// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Communities (`ADDCOMSNMP`, `CHGCOMSNMP`, `RMVCOMSNMP`): a name and
//! its translation are the key; the managers it answers, the access and
//! the logs are its values.

use std::fmt::Write as _;
use std::net::IpAddr;

use super::attrs::quote;
use super::check::{self, MAX_ADDRESSES};
use super::{Access, Inherit, Refusal};

/// A manager address and mask (`INTNETADR`), as typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manager {
    /// The address.
    pub address: String,
    /// The mask.
    pub mask: String,
}

/// A community's object access: its own or the attributes'.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ComAccess {
    /// `*SNMPATR`: `CHGSNMPA OBJACC`.
    #[default]
    SnmpAttr,
    /// Its own.
    Own(Access),
}

impl ComAccess {
    /// From the command's value.
    #[must_use]
    pub fn parse(v: &str) -> Option<Self> {
        if v.trim().eq_ignore_ascii_case("*SNMPATR") {
            return Some(Self::SnmpAttr);
        }
        Access::parse(v).map(Self::Own)
    }

    /// The command's value.
    #[must_use]
    pub fn keyword(self) -> &'static str {
        match self {
            Self::SnmpAttr => "*SNMPATR",
            Self::Own(a) => a.keyword(),
        }
    }

    /// The access in effect.
    #[must_use]
    pub fn resolve(self, attr: Access) -> Access {
        match self {
            Self::SnmpAttr => attr,
            Self::Own(a) => a,
        }
    }
}

/// A community.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Community {
    /// The name, as typed (case kept).
    pub name: String,
    /// `ASCIICOM`: compared as the ASCII bytes of the name; otherwise as
    /// its CCSID 37 bytes.
    pub ascii: bool,
    /// `INTNETADR`; empty for `*ANY`.
    pub managers: Vec<Manager>,
    /// `OBJACC`.
    pub access: ComAccess,
    /// `LOGSET`.
    pub log_set: Inherit,
    /// `LOGGET`.
    pub log_get: Inherit,
}

impl Community {
    /// The shipped community: `public`, `*ANY`, `*READ`.
    #[must_use]
    pub fn public() -> Self {
        Self {
            name: "public".into(),
            ascii: true,
            managers: Vec::new(),
            access: ComAccess::Own(Access::Read),
            log_set: Inherit::SnmpAttr,
            log_get: Inherit::SnmpAttr,
        }
    }

    /// A new community `name` with `ADDCOMSNMP`'s defaults.
    #[must_use]
    pub fn new(name: &str, ascii: bool) -> Self {
        Self {
            name: name.to_string(),
            ascii,
            managers: Vec::new(),
            access: ComAccess::SnmpAttr,
            log_set: Inherit::SnmpAttr,
            log_get: Inherit::SnmpAttr,
        }
    }

    /// The checks `ADDCOMSNMP` and `CHGCOMSNMP` make.
    ///
    /// # Errors
    /// The first refusal.
    pub fn validate(&self) -> Result<(), Refusal> {
        check::community(&self.name, self.ascii)?;
        if self.managers.len() > MAX_ADDRESSES {
            return Err(Refusal::parm("INTNETADR", check::reason::TWICE));
        }
        let mut seen: Vec<(IpAddr, IpAddr)> = Vec::new();
        for m in &self.managers {
            let a = check::address(&m.address)?;
            let k = check::mask(a, &m.mask)?;
            if seen.contains(&(a, k)) {
                return Err(Refusal::new(check::ADDR_TWICE, &["", "", &m.address]));
            }
            seen.push((a, k));
        }
        Ok(())
    }

    /// Whether a request from `peer` may use the community.
    #[must_use]
    pub fn admits(&self, peer: IpAddr) -> bool {
        self.managers.is_empty()
            || self.managers.iter().any(|m| {
                let Ok(a) = m.address.trim().parse::<IpAddr>() else {
                    return false;
                };
                check::mask(a, &m.mask).is_ok_and(|k| check::matches(a, k, peer))
            })
    }

    /// The community's bytes on the wire: ASCII, or CCSID 37 under
    /// `ASCIICOM(*NO)` (`ebcdic` gives a character's byte).
    #[must_use]
    pub fn wire_bytes(&self, ebcdic: impl Fn(char) -> Option<u8>) -> Vec<u8> {
        if self.ascii {
            self.name.as_bytes().to_vec()
        } else {
            self.name.chars().filter_map(ebcdic).collect()
        }
    }

    /// The values in keyword form, as `CHGCOMSNMP`'s prompt override
    /// (`QTOSCCMP`) gives them.
    #[must_use]
    pub fn keyword_form(&self) -> String {
        let mut s = format!(
            "COM({}) ASCIICOM({})",
            quote(&self.name),
            if self.ascii { "*YES" } else { "*NO" }
        );
        if self.managers.is_empty() {
            s.push_str(" INTNETADR(*ANY)");
        } else {
            s.push_str(" INTNETADR(");
            for (i, m) in self.managers.iter().enumerate() {
                if i > 0 {
                    s.push(' ');
                }
                let _ = write!(s, "({} {})", quote(&m.address), quote(&m.mask));
            }
            s.push(')');
        }
        let _ = write!(
            s,
            " OBJACC({}) LOGSET({}) LOGGET({})",
            self.access.keyword(),
            self.log_set.keyword(),
            self.log_get.keyword()
        );
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managers_are_checked_and_matched() {
        let mut c = Community::new("mon", true);
        c.managers = vec![
            Manager {
                address: "10.1.0.0".into(),
                mask: "255.255.0.0".into(),
            },
            Manager {
                address: "fd00::".into(),
                mask: "16".into(),
            },
        ];
        assert!(c.validate().is_ok());
        assert!(c.admits("10.1.2.3".parse().unwrap()));
        assert!(c.admits("fd00::7".parse().unwrap()));
        assert!(!c.admits("10.2.2.3".parse().unwrap()));
        assert!(Community::public().admits("192.0.2.1".parse().unwrap()));
        c.managers.push(c.managers[0].clone());
        assert_eq!(c.validate().unwrap_err().id, check::ADDR_TWICE);
    }

    #[test]
    fn keyword_form() {
        assert_eq!(
            Community::public().keyword_form(),
            "COM('public') ASCIICOM(*YES) INTNETADR(*ANY) OBJACC(*READ) LOGSET(*SNMPATR) \
             LOGGET(*SNMPATR)"
        );
    }
}
