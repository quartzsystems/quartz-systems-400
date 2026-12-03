// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! VACM rules (`ADDVACSNMP`, `CHGVACSNMP`, `RMVVACSNMP`, V7R5M0): which
//! subtrees which users may read, write or be notified of.

use std::fmt::Write as _;

use super::Refusal;
use super::attrs::quote;
use super::check::{self, reason};
use crate::oid::Oid;

/// The most object identifiers a rule names.
pub const MAX_OBJECTS: usize = 10;
/// The most users a rule names.
pub const MAX_USERS: usize = 32;

/// `ACCTYPE`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RuleAccess {
    /// `*INCLUDE`: the subtrees are in the views.
    #[default]
    Include,
    /// `*EXCLUDE`: they are left out of them.
    Exclude,
}

impl RuleAccess {
    /// From the command's value.
    #[must_use]
    pub fn parse(v: &str) -> Option<Self> {
        match v.trim().to_ascii_uppercase().as_str() {
            "*INCLUDE" => Some(Self::Include),
            "*EXCLUDE" => Some(Self::Exclude),
            _ => None,
        }
    }

    /// The command's value.
    #[must_use]
    pub fn keyword(self) -> &'static str {
        match self {
            Self::Include => "*INCLUDE",
            Self::Exclude => "*EXCLUDE",
        }
    }
}

/// `VIEWTYPE`: which views the rule is part of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(clippy::struct_excessive_bools)] // three independent views
pub struct Views {
    /// The read view.
    pub read: bool,
    /// The write view.
    pub write: bool,
    /// The notify view.
    pub notify: bool,
}

impl Default for Views {
    /// `*ALL`.
    fn default() -> Self {
        Self::ALL
    }
}

impl Views {
    /// `*ALL`.
    pub const ALL: Self = Self {
        read: true,
        write: true,
        notify: true,
    };

    /// From the command's values (`*ALL`, or up to two of `*READ`,
    /// `*WRITE`, `*NOTIFY`).
    #[must_use]
    pub fn parse(values: &[&str]) -> Option<Self> {
        let mut v = Self {
            read: false,
            write: false,
            notify: false,
        };
        for x in values {
            match x.trim().to_ascii_uppercase().as_str() {
                "*ALL" => return Some(Self::ALL),
                "*READ" => v.read = true,
                "*WRITE" => v.write = true,
                "*NOTIFY" => v.notify = true,
                _ => return None,
            }
        }
        (v.read || v.write || v.notify).then_some(v)
    }

    /// The command's values.
    #[must_use]
    pub fn keyword(self) -> String {
        if self == Self::ALL {
            return "*ALL".into();
        }
        let mut v = Vec::new();
        if self.read {
            v.push("*READ");
        }
        if self.write {
            v.push("*WRITE");
        }
        if self.notify {
            v.push("*NOTIFY");
        }
        v.join(" ")
    }
}

/// The special values of `OBJID` and the subtrees they stand for.
pub const SPECIAL_OBJECTS: &[(&str, &[&[u32]])] = &[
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

/// `OBJID(*ALL)`: the whole tree under `internet`.
pub const ALL_OBJECTS: &[u32] = &[1, 3, 6, 1];

/// One `OBJID` value.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Object {
    /// A special value, uppercase (`*TCP`).
    Special(String),
    /// A dotted object identifier.
    Id(Oid),
}

impl Object {
    /// From the command's value.
    ///
    /// # Errors
    /// `TCP402D` reason 5.
    pub fn parse(v: &str) -> Result<Self, Refusal> {
        let t = v.trim();
        let up = t.to_ascii_uppercase();
        if SPECIAL_OBJECTS.iter().any(|(s, _)| *s == up) {
            return Ok(Self::Special(up));
        }
        check::object_id(t).map(Self::Id)
    }

    /// The command's value.
    #[must_use]
    pub fn keyword(&self) -> String {
        match self {
            Self::Special(s) => s.clone(),
            Self::Id(o) => o.to_string(),
        }
    }

    /// The subtrees it stands for.
    #[must_use]
    pub fn subtrees(&self) -> Vec<Oid> {
        match self {
            Self::Id(o) => vec![o.clone()],
            Self::Special(s) => SPECIAL_OBJECTS
                .iter()
                .find(|(n, _)| n == s)
                .map(|(_, v)| v.iter().map(|a| Oid::from_slice(a)).collect())
                .unwrap_or_default(),
        }
    }
}

/// A rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    /// `RULNAME`, uppercase.
    pub name: String,
    /// `ACCTYPE`.
    pub access: RuleAccess,
    /// `VIEWTYPE`.
    pub views: Views,
    /// `OBJID`; empty for `*ALL`.
    pub objects: Vec<Object>,
    /// `USRNAME`; empty for `*ALL`.
    pub users: Vec<String>,
}

impl Rule {
    /// `ADDVACSNMP`'s defaults for `name`.
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_ascii_uppercase(),
            access: RuleAccess::Include,
            views: Views::ALL,
            objects: Vec::new(),
            users: Vec::new(),
        }
    }

    /// The subtrees the rule names.
    #[must_use]
    pub fn subtrees(&self) -> Vec<Oid> {
        if self.objects.is_empty() {
            return vec![Oid::from_slice(ALL_OBJECTS)];
        }
        self.objects.iter().flat_map(Object::subtrees).collect()
    }

    /// Whether the rule applies to user `name`.
    #[must_use]
    pub fn names(&self, user: &str) -> bool {
        self.users.is_empty() || self.users.iter().any(|u| u == user)
    }

    /// The checks `ADDVACSNMP` and `CHGVACSNMP` make; `users` are the
    /// SNMP v3 users defined (a rule may name one not defined yet, as
    /// IBM's does: only the names' form is checked).
    ///
    /// # Errors
    /// The first refusal.
    pub fn validate(&self) -> Result<(), Refusal> {
        if self.objects.len() > MAX_OBJECTS || self.users.len() > MAX_USERS {
            return Err(Refusal::parm("OBJID", reason::TWICE));
        }
        for (i, o) in self.objects.iter().enumerate() {
            if self.objects[..i].contains(o) {
                return Err(Refusal::parm("OBJID", reason::TWICE));
            }
        }
        for (i, u) in self.users.iter().enumerate() {
            check::user_name("USRNAME", u)?;
            if self.users[..i].contains(u) {
                return Err(Refusal::parm("USRNAME", reason::TWICE));
            }
        }
        Ok(())
    }

    /// The values in keyword form, as `CHGVACSNMP`'s prompt override
    /// gives them.
    #[must_use]
    pub fn keyword_form(&self) -> String {
        let mut s = String::new();
        let objs = if self.objects.is_empty() {
            "*ALL".to_string()
        } else {
            self.objects
                .iter()
                .map(|o| quote(&o.keyword()))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let users = if self.users.is_empty() {
            "*ALL".to_string()
        } else {
            self.users
                .iter()
                .map(|u| quote(u))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let _ = write!(
            s,
            "RULNAME({}) ACCTYPE({}) VIEWTYPE({}) OBJID({objs}) USRNAME({users})",
            self.name,
            self.access.keyword(),
            self.views.keyword()
        );
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn objects_and_views() {
        assert_eq!(
            Object::parse("*tcp").unwrap().subtrees(),
            vec![Oid::from_slice(&[1, 3, 6, 1, 2, 1, 6])]
        );
        assert_eq!(Object::parse("*HOSTSFW").unwrap().subtrees().len(), 3);
        assert!(Object::parse("1.3.6.1.4.1.2").is_ok());
        assert!(Object::parse("*NOPE").is_err());
        assert_eq!(
            Views::parse(&["*READ", "*NOTIFY"]).unwrap().keyword(),
            "*READ *NOTIFY"
        );
        assert_eq!(
            Rule::new("r1").subtrees(),
            vec![Oid::from_slice(ALL_OBJECTS)]
        );
        let mut r = Rule::new("r1");
        r.users = vec!["a".into(), "a".into()];
        assert!(r.validate().is_err());
        r.users.pop();
        assert!(r.names("a") && !r.names("b"));
        assert_eq!(
            r.keyword_form(),
            "RULNAME(R1) ACCTYPE(*INCLUDE) VIEWTYPE(*ALL) OBJID(*ALL) USRNAME('a')"
        );
    }
}
