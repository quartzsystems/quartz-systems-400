// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The SNMP configuration (docs/SNMP.md section 3): what `CHGSNMPA` and
//! the community, user and VACM rule commands keep, the checks those
//! commands share, and `QATOSCFG`'s records. No store, no job: the
//! service reads and writes the records, the agent takes the model.
//!
//! - [`attrs`]: `CHGSNMPA`'s attributes.
//! - [`community`]: communities and their manager addresses.
//! - [`user`]: SNMP v3 users and their keys (sealed by the caller).
//! - [`rule`]: VACM rules.
//! - [`check`]: the values the commands share: addresses, masks, names,
//!   engine IDs.
//! - [`record`]: the `QATOSCFG` record codec (`snmpcfg` version 1).
//! - [`plain`]: the model as the plain input of the VACM tables.

pub mod attrs;
pub mod check;
pub mod community;
pub mod plain;
pub mod record;
pub mod rule;
pub mod user;

pub use attrs::Attributes;
pub use community::Community;
pub use rule::Rule;
pub use user::User;

/// Why a value was refused: IBM's message ID and its substitution
/// values, so a command sends the message as IBM does.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{id} {data:?}")]
pub struct Refusal {
    /// The `QTCPMSG` message ID.
    pub id: &'static str,
    /// The values, in the message's order.
    pub data: Vec<String>,
}

impl Refusal {
    /// `id` with `data`.
    #[must_use]
    pub fn new(id: &'static str, data: &[&str]) -> Self {
        Self {
            id,
            data: data.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    /// `TCP402D`: parameter `kwd`'s value is not valid, reason `reason`.
    #[must_use]
    pub fn parm(kwd: &str, reason: u16) -> Self {
        Self::new(check::PARM_NOT_VALID, &[kwd, &format!("{reason:04}")])
    }
}

/// A yes, no or "as the attributes say" setting (`*SNMPATR`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Inherit {
    /// `*SNMPATR`: as `CHGSNMPA` says.
    #[default]
    SnmpAttr,
    /// `*YES`.
    Yes,
    /// `*NO`.
    No,
}

impl Inherit {
    /// From a command's value.
    #[must_use]
    pub fn parse(v: &str) -> Option<Self> {
        match v.trim().to_ascii_uppercase().as_str() {
            "*SNMPATR" => Some(Self::SnmpAttr),
            "*YES" => Some(Self::Yes),
            "*NO" => Some(Self::No),
            _ => None,
        }
    }

    /// The command's value.
    #[must_use]
    pub fn keyword(self) -> &'static str {
        match self {
            Self::SnmpAttr => "*SNMPATR",
            Self::Yes => "*YES",
            Self::No => "*NO",
        }
    }

    /// The setting in effect, `attr` being the attributes'.
    #[must_use]
    pub fn resolve(self, attr: bool) -> bool {
        match self {
            Self::SnmpAttr => attr,
            Self::Yes => true,
            Self::No => false,
        }
    }
}

/// What a community or the attributes let a manager do (`OBJACC`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Access {
    /// `*READ`: get requests.
    #[default]
    Read,
    /// `*WRITE`: get and set requests.
    Write,
    /// `*NONE`: nothing.
    None,
}

impl Access {
    /// From a command's value.
    #[must_use]
    pub fn parse(v: &str) -> Option<Self> {
        match v.trim().to_ascii_uppercase().as_str() {
            "*READ" => Some(Self::Read),
            "*WRITE" => Some(Self::Write),
            "*NONE" => Some(Self::None),
            _ => None,
        }
    }

    /// The command's value.
    #[must_use]
    pub fn keyword(self) -> &'static str {
        match self {
            Self::Read => "*READ",
            Self::Write => "*WRITE",
            Self::None => "*NONE",
        }
    }
}

/// The whole configuration: what `QATOSCFG` holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// `CHGSNMPA`'s attributes.
    pub attrs: Attributes,
    /// The communities, in the order they were added.
    pub communities: Vec<Community>,
    /// The SNMP v3 users.
    pub users: Vec<User>,
    /// The VACM rules.
    pub rules: Vec<Rule>,
}

impl Default for Config {
    /// The shipped configuration: IBM's attributes and the community
    /// `public` from any address with `*READ`.
    fn default() -> Self {
        Self {
            attrs: Attributes::default(),
            communities: vec![Community::public()],
            users: Vec::new(),
            rules: Vec::new(),
        }
    }
}

impl Config {
    /// The community `name` with translation `ascii`.
    #[must_use]
    pub fn community(&self, name: &str, ascii: bool) -> Option<&Community> {
        self.communities
            .iter()
            .find(|c| c.name == name && c.ascii == ascii)
    }

    /// The user `name` (case matters: SNMP user names are octets).
    #[must_use]
    pub fn user(&self, name: &str) -> Option<&User> {
        self.users.iter().find(|u| u.name == name)
    }

    /// The rule `name` (a name: uppercase).
    #[must_use]
    pub fn rule(&self, name: &str) -> Option<&Rule> {
        self.rules
            .iter()
            .find(|r| r.name.eq_ignore_ascii_case(name))
    }
}
