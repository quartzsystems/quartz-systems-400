// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! VACM from IBM's model (docs/SNMP.md §2, "VACM from the
//! configuration"): communities with `OBJACC`, v3 users, and 7.5's
//! `ADDVACSNMP` rules. The configuration fills [`IbmModel`] with plain
//! data; [`IbmModel::build`] makes the tables.
//!
//! - A community is a security name under v1 and v2c (RFC 3584): `*READ`
//!   reads and notifies the whole tree, `*WRITE` writes it as well,
//!   `*NONE` is in no group, so every request is refused.
//! - A v3 user reads and notifies the whole tree and writes nothing,
//!   until rules name it. For each view type, a user named by an
//!   `*INCLUDE` rule sees only what the include rules give it; with
//!   `*EXCLUDE` rules alone it keeps its default and loses what they
//!   name. Where an include and an exclude overlap, the longer subtree
//!   decides (the RFC's rule).
//! - Every principal's access entry serves every security level; USM
//!   has already refused a level the user's keys do not allow.

use std::str::FromStr;

use super::{AccessEntry, ContextMatch, SecurityModel, Vacm, ViewEntry};
use crate::oid::{Oid, OidError};
use crate::usm::SecurityLevel;

/// `OBJACC`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObjAccess {
    /// `*READ`.
    Read,
    /// `*WRITE` (read and write).
    Write,
    /// `*NONE`.
    None,
}

/// A community and its access (`*SNMPATR` already resolved).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Community {
    /// The name as the agent compares it (after `ASCIICOM`).
    pub name: Vec<u8>,
    /// `OBJACC`.
    pub access: ObjAccess,
}

/// `ADDVACSNMP OBJID`'s values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjectSel {
    /// `*ALL`: the whole tree.
    All,
    /// A special value: `*SYSTEM`, `*IFCTBL`, `*IP`, `*ICMP`, `*TCP`,
    /// `*UDP`, `*HOSTSYS`, `*HOSTRSC`, `*HOSTHDW`, `*HOSTSFW`.
    Special(&'static str),
    /// A dotted OID.
    Oid(Oid),
}

/// The special values and the subtrees they name.
const SPECIAL: [(&str, &[&[u32]]); 10] = [
    ("*SYSTEM", &[&[1, 3, 6, 1, 2, 1, 1]]),
    ("*IFCTBL", &[&[1, 3, 6, 1, 2, 1, 2]]),
    ("*IP", &[&[1, 3, 6, 1, 2, 1, 4]]),
    ("*ICMP", &[&[1, 3, 6, 1, 2, 1, 5]]),
    ("*TCP", &[&[1, 3, 6, 1, 2, 1, 6]]),
    ("*UDP", &[&[1, 3, 6, 1, 2, 1, 7]]),
    ("*HOSTSYS", &[&[1, 3, 6, 1, 2, 1, 25, 1]]),
    ("*HOSTRSC", &[&[1, 3, 6, 1, 2, 1, 25, 2]]),
    ("*HOSTHDW", &[&[1, 3, 6, 1, 2, 1, 25, 3]]),
    (
        "*HOSTSFW",
        &[
            &[1, 3, 6, 1, 2, 1, 25, 4],
            &[1, 3, 6, 1, 2, 1, 25, 5],
            &[1, 3, 6, 1, 2, 1, 25, 6],
        ],
    ),
];

/// The root of every view: `iso.org`.
const ALL: &[u32] = &[1, 3];

impl ObjectSel {
    /// The subtrees it names.
    #[must_use]
    pub fn subtrees(&self) -> Vec<Oid> {
        match self {
            Self::All => vec![Oid::from_slice(ALL)],
            Self::Special(s) => SPECIAL
                .iter()
                .find(|(n, _)| n == s)
                .map(|(_, t)| t.iter().map(|a| Oid::from_slice(a)).collect())
                .unwrap_or_default(),
            Self::Oid(o) => vec![o.clone()],
        }
    }
}

impl FromStr for ObjectSel {
    type Err = OidError;

    /// `*ALL`, a special value (any case), or dotted decimal.
    fn from_str(s: &str) -> Result<Self, OidError> {
        let t = s.trim();
        if t.eq_ignore_ascii_case("*ALL") {
            return Ok(Self::All);
        }
        if let Some((n, _)) = SPECIAL.iter().find(|(n, _)| n.eq_ignore_ascii_case(t)) {
            return Ok(Self::Special(n));
        }
        t.parse().map(Self::Oid)
    }
}

/// `VIEWTYPE`: `*ALL` is all three.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ViewTypes {
    /// `*READ`.
    pub read: bool,
    /// `*WRITE`.
    pub write: bool,
    /// `*NOTIFY`.
    pub notify: bool,
}

impl ViewTypes {
    /// `*ALL`.
    pub const ALL: Self = Self {
        read: true,
        write: true,
        notify: true,
    };
}

/// One `ADDVACSNMP` rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VacmRule {
    /// `RULNAME`.
    pub name: String,
    /// `ACCTYPE`: `*INCLUDE` (true) or `*EXCLUDE`.
    pub include: bool,
    /// `VIEWTYPE`.
    pub view_types: ViewTypes,
    /// `OBJID` (up to 10).
    pub objects: Vec<ObjectSel>,
    /// `USRNAME` (up to 32); `None` is `*ALL`.
    pub users: Option<Vec<Vec<u8>>>,
}

/// What [`IbmModel::build`] reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IbmModel {
    /// The communities.
    pub communities: Vec<Community>,
    /// The v3 users' names.
    pub users: Vec<Vec<u8>>,
    /// The VACM rules.
    pub rules: Vec<VacmRule>,
}

const READ_ALL: &[u8] = b"all";

fn group_name(prefix: &[u8], name: &[u8]) -> Vec<u8> {
    let mut g = prefix.to_vec();
    g.extend_from_slice(name);
    g
}

impl IbmModel {
    /// The VACM tables of this configuration.
    #[must_use]
    pub fn build(&self) -> Vacm {
        let mut v = Vacm::new();
        v.views
            .push(ViewEntry::new(READ_ALL, Oid::from_slice(ALL), true));
        for c in &self.communities {
            if c.access == ObjAccess::None {
                continue;
            }
            let g = group_name(b"com:", &c.name);
            for m in [SecurityModel::V1, SecurityModel::V2c] {
                v.groups.insert((m, c.name.clone()), g.clone());
            }
            v.access.push(AccessEntry {
                group: g,
                context_prefix: Vec::new(),
                model: SecurityModel::Any,
                level: SecurityLevel::NoAuthNoPriv,
                context_match: ContextMatch::Exact,
                read_view: READ_ALL.to_vec(),
                write_view: if c.access == ObjAccess::Write {
                    READ_ALL.to_vec()
                } else {
                    Vec::new()
                },
                notify_view: READ_ALL.to_vec(),
            });
        }
        for u in &self.users {
            let g = group_name(b"usr:", u);
            v.groups.insert((SecurityModel::Usm, u.clone()), g.clone());
            let mut views = [Vec::new(), Vec::new(), Vec::new()];
            for (i, view) in views.iter_mut().enumerate() {
                let rules: Vec<&VacmRule> = self
                    .rules
                    .iter()
                    .filter(|r| {
                        let t = r.view_types;
                        [t.read, t.write, t.notify][i]
                            && r.users
                                .as_ref()
                                .is_none_or(|names| names.iter().any(|n| n == u))
                    })
                    .collect();
                let has_include = rules.iter().any(|r| r.include);
                // Write has no default; read and notify see everything.
                if !has_include && i == 1 {
                    continue;
                }
                let name = [b"usr:" as &[u8], u, b":", &[b"rwn"[i]]].concat();
                if !has_include {
                    v.views
                        .push(ViewEntry::new(&name, Oid::from_slice(ALL), true));
                }
                for r in rules {
                    for o in &r.objects {
                        for s in o.subtrees() {
                            v.views.push(ViewEntry::new(&name, s, r.include));
                        }
                    }
                }
                // A view whose rules named nothing still exists, empty.
                if !v.views.iter().any(|e| e.name == name) {
                    v.views
                        .push(ViewEntry::new(&name, Oid::from_slice(ALL), false));
                }
                *view = name;
            }
            let [read_view, write_view, notify_view] = views;
            v.access.push(AccessEntry {
                group: g,
                context_prefix: Vec::new(),
                model: SecurityModel::Usm,
                level: SecurityLevel::NoAuthNoPriv,
                context_match: ContextMatch::Exact,
                read_view,
                write_view,
                notify_view,
            });
        }
        v
    }
}
