// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Object identifiers: arcs, order, dotted text, and the arcs QS/400
//! names (docs/SNMP.md §9).

use std::fmt;
use std::str::FromStr;

/// An object identifier. Ordered lexicographically by arc, as a
/// `GetNext` walks the tree.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Oid(Vec<u32>);

/// The most arcs an OID may have (RFC 2578 §3.5).
pub const MAX_ARCS: usize = 128;

/// Quartz Systems' Private Enterprise Number. 32473 is the number RFC
/// 5612 reserves for documentation, a placeholder until IANA assigns
/// Quartz's (`NEEDS-CODY` 3 in docs/SNMP.md).
pub const QUARTZ_PEN: u32 = 32473;

/// Why text is not an OID.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OidError {
    /// An arc is empty or not a decimal number below 2^32.
    #[error("arc {0} of the object identifier is not valid")]
    Arc(usize),
    /// More than [`MAX_ARCS`] arcs, or fewer than two.
    #[error("the object identifier has {0} arcs")]
    Length(usize),
    /// The first arc is above 2, or the second above 39 under 0 or 1.
    #[error("the object identifier does not start with a valid arc")]
    Root,
}

impl Oid {
    /// An OID from its arcs, checked as [`FromStr`] checks text.
    ///
    /// # Errors
    /// [`OidError`] when the arcs break RFC 2578's rules.
    pub fn new(arcs: Vec<u32>) -> Result<Self, OidError> {
        if arcs.len() < 2 || arcs.len() > MAX_ARCS {
            return Err(OidError::Length(arcs.len()));
        }
        if arcs[0] > 2 || (arcs[0] < 2 && arcs[1] > 39) {
            return Err(OidError::Root);
        }
        Ok(Self(arcs))
    }

    /// An OID from arcs known to be valid (constants and tables).
    #[must_use]
    pub fn from_slice(arcs: &[u32]) -> Self {
        Self(arcs.to_vec())
    }

    /// The arcs.
    #[must_use]
    pub fn arcs(&self) -> &[u32] {
        &self.0
    }

    /// Whether `self` is `prefix` or below it.
    #[must_use]
    pub fn starts_with(&self, prefix: &Oid) -> bool {
        self.0.starts_with(&prefix.0)
    }

    /// This OID with `arcs` appended (an instance below an object).
    #[must_use]
    pub fn child(&self, arcs: &[u32]) -> Self {
        let mut v = self.0.clone();
        v.extend_from_slice(arcs);
        Self(v)
    }

    /// The arcs after `prefix`, when `self` is below it.
    #[must_use]
    pub fn suffix(&self, prefix: &Oid) -> Option<&[u32]> {
        self.starts_with(prefix).then(|| &self.0[prefix.0.len()..])
    }

    /// The number of arcs.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are no arcs (only [`Oid::default`]).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Display for Oid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, a) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(".")?;
            }
            write!(f, "{a}")?;
        }
        Ok(())
    }
}

impl FromStr for Oid {
    type Err = OidError;

    /// Dotted decimal, with or without a leading dot.
    fn from_str(s: &str) -> Result<Self, OidError> {
        let s = s.strip_prefix('.').unwrap_or(s);
        let arcs = s
            .split('.')
            .enumerate()
            .map(|(i, a)| {
                if a.is_empty() || !a.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(OidError::Arc(i + 1));
                }
                a.parse::<u32>().map_err(|_| OidError::Arc(i + 1))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Self::new(arcs)
    }
}

/// Arcs QS/400 names.
pub mod arcs {
    /// `iso.org.dod.internet.mgmt.mib-2`.
    pub const MIB2: &[u32] = &[1, 3, 6, 1, 2, 1];
    /// `iso.org.dod.internet.snmpV2.snmpModules`.
    pub const SNMP_MODULES: &[u32] = &[1, 3, 6, 1, 6, 3];
    /// `iso.org.dod.internet.private.enterprises`.
    pub const ENTERPRISES: &[u32] = &[1, 3, 6, 1, 4, 1];
    /// IBM's products arc, `enterprises.2.6`.
    pub const IBM_PROD: &[u32] = &[1, 3, 6, 1, 4, 1, 2, 6];
    /// QS/400's arc under Quartz's PEN: `enterprises.<pen>.400`.
    pub const QS400: &[u32] = &[1, 3, 6, 1, 4, 1, super::QUARTZ_PEN, 400];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_round_trips_and_orders() {
        let a: Oid = "1.3.6.1.2.1.1.1.0".parse().unwrap();
        let b: Oid = ".1.3.6.1.2.1.1.2.0".parse().unwrap();
        assert_eq!(a.to_string(), "1.3.6.1.2.1.1.1.0");
        assert!(a < b);
        assert!(Oid::from_slice(&[1, 3, 6]) < a);
        assert_eq!(a.suffix(&Oid::from_slice(arcs::MIB2)), Some(&[1, 1, 0][..]));
    }

    #[test]
    fn bad_text_is_refused() {
        assert_eq!("1..3".parse::<Oid>(), Err(OidError::Arc(2)));
        assert_eq!("1".parse::<Oid>(), Err(OidError::Length(1)));
        assert_eq!("3.1".parse::<Oid>(), Err(OidError::Root));
        assert_eq!("1.40".parse::<Oid>(), Err(OidError::Root));
        assert_eq!("1.3.4294967296".parse::<Oid>(), Err(OidError::Arc(3)));
    }
}
