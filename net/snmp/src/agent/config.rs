// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! What the agent runs with: `CHGSNMPA`'s attributes, the communities,
//! the v3 users with keys localized to the agent's engine, and the VACM
//! rules (docs/SNMP.md §3). The configuration's reader (the service's
//! request 1580) fills it; the agent reads nothing else.

use std::net::{IpAddr, SocketAddr};

use subtle::ConstantTimeEq;

use crate::client::{KeySource, UsmCredentials};
use crate::msg::Version;
use crate::usm::{AuthProtocol, PrivProtocol, SecurityLevel, UsmUser};
use crate::vacm::Vacm;
use crate::vacm::ibm::{Community, IbmModel, ObjAccess, VacmRule};

/// `CHGSNMPA`'s attributes the agent uses.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)] // CHGSNMPA's *YES/*NO parameters
pub struct Attributes {
    /// `SYSD`; `None` is `*NONE` (the host's text is served).
    pub descr: Option<String>,
    /// `SYSCONTACT`; empty under `*NONE`.
    pub contact: String,
    /// `SYSLOC`; empty under `*NONE`.
    pub location: String,
    /// `SNDAUTTRP`.
    pub auth_traps: bool,
    /// `LOGSET` (`*SNMPATR` of the communities and users).
    pub log_set: bool,
    /// `LOGGET`.
    pub log_get: bool,
    /// `LOGTRP`.
    pub log_traps: bool,
    /// `ALWSNMPV3`: v3 messages are taken.
    pub allow_v3: bool,
    /// v1 and v2c messages are taken (not under `*V3ONLY`, `*V3AGENT`).
    pub allow_v1: bool,
    /// `DFTTIMEOUT`: a subagent's timeout when it asks none, seconds.
    pub default_timeout: u32,
    /// `MAXTIMEOUT`: the longest a subagent may ask, seconds.
    pub max_timeout: u32,
    /// The largest message the agent sends (at most 65507).
    pub max_message: usize,
    /// `TRPMGR`.
    pub trap_managers: Vec<TrapTarget>,
}

impl Default for Attributes {
    /// IBM's shipped values (the oracle README).
    fn default() -> Self {
        Self {
            descr: None,
            contact: String::new(),
            location: String::new(),
            auth_traps: true,
            log_set: false,
            log_get: false,
            log_traps: false,
            allow_v3: false,
            allow_v1: true,
            default_timeout: 5,
            max_timeout: 60,
            max_message: crate::msg::MAX_MESSAGE,
            trap_managers: Vec::new(),
        }
    }
}

/// One `INTNETADR` entry: an address and its mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddressRule {
    /// The manager's address.
    pub addr: IpAddr,
    /// The mask; `None` is the whole address.
    pub mask: Option<IpAddr>,
}

impl AddressRule {
    /// Whether `peer` is this manager.
    #[must_use]
    pub fn admits(&self, peer: IpAddr) -> bool {
        let peer = unmap(peer);
        match (unmap(self.addr), self.mask.map(unmap), peer) {
            (IpAddr::V4(a), m, IpAddr::V4(p)) => {
                let m = match m {
                    Some(IpAddr::V4(m)) => u32::from(m),
                    _ => u32::MAX,
                };
                u32::from(a) & m == u32::from(p) & m
            }
            (IpAddr::V6(a), m, IpAddr::V6(p)) => {
                let m = match m {
                    Some(IpAddr::V6(m)) => u128::from(m),
                    _ => u128::MAX,
                };
                u128::from(a) & m == u128::from(p) & m
            }
            _ => false,
        }
    }
}

/// An IPv4-mapped IPv6 address as IPv4.
fn unmap(a: IpAddr) -> IpAddr {
    match a {
        IpAddr::V6(v) => v.to_ipv4_mapped().map_or(a, IpAddr::V4),
        v4 @ IpAddr::V4(_) => v4,
    }
}

/// A community (`ADDCOMSNMP`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunityCfg {
    /// The bytes a message's community is compared with: `ASCIICOM(*YES)`
    /// the ASCII bytes of the name typed, `*NO` its CCSID 37 bytes (the
    /// reader converts).
    pub name: Vec<u8>,
    /// `INTNETADR`; `None` is `*ANY`.
    pub managers: Option<Vec<AddressRule>>,
    /// `OBJACC` (`*SNMPATR` resolved).
    pub access: ObjAccess,
    /// `LOGSET` (resolved).
    pub log_set: bool,
    /// `LOGGET` (resolved).
    pub log_get: bool,
}

impl CommunityCfg {
    /// Whether a request from `peer` may use it.
    #[must_use]
    pub fn admits(&self, peer: IpAddr) -> bool {
        self.managers
            .as_ref()
            .is_none_or(|l| l.iter().any(|r| r.admits(peer)))
    }
}

/// A v3 user (`ADDUSRSNMP`), its keys localized to the agent's engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V3User {
    /// The name and keys.
    pub user: UsmUser,
    /// `LOGSET` (resolved).
    pub log_set: bool,
    /// `LOGGET` (resolved).
    pub log_get: bool,
}

/// How a trap manager is spoken to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrapSecurity {
    /// v1 traps or v2c notifications with a community.
    Community {
        /// [`Version::V1`] or [`Version::V2c`].
        version: Version,
        /// The community.
        community: Vec<u8>,
    },
    /// v3 notifications as a user (keys localized to the agent's
    /// engine: a trap's sender is authoritative).
    Usm {
        /// The user.
        user: UsmUser,
        /// The level.
        level: SecurityLevel,
        /// The keys before localization, for an inform (its receiver is
        /// authoritative); `None` for keys given localized, which reach
        /// no other engine.
        master: Option<MasterKeys>,
    },
}

/// A user's keys before localization (`Ku`), with their protocols.
#[derive(Clone, PartialEq, Eq)]
pub struct MasterKeys {
    /// The user's name.
    pub name: Vec<u8>,
    /// Authentication.
    pub auth: Option<(AuthProtocol, Vec<u8>)>,
    /// Privacy.
    pub privacy: Option<(PrivProtocol, Vec<u8>)>,
}

impl std::fmt::Debug for MasterKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MasterKeys")
            .field("name", &String::from_utf8_lossy(&self.name))
            .finish_non_exhaustive()
    }
}

impl MasterKeys {
    /// The client's credentials (`Ku` keys).
    #[must_use]
    pub fn credentials(&self) -> UsmCredentials {
        UsmCredentials {
            name: self.name.clone(),
            auth: self
                .auth
                .as_ref()
                .map(|(p, k)| (*p, KeySource::Master(k.clone()))),
            privacy: self
                .privacy
                .as_ref()
                .map(|(p, k)| (*p, KeySource::Master(k.clone()))),
        }
    }
}

/// One `TRPMGR` entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrapTarget {
    /// The manager's address and port.
    pub addr: SocketAddr,
    /// How it is spoken to.
    pub security: TrapSecurity,
    /// `*INFORM` (7.5) rather than `*TRAP`.
    pub inform: bool,
}

/// Everything the agent runs with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentConfig {
    /// `CHGSNMPA`.
    pub attrs: Attributes,
    /// The communities.
    pub communities: Vec<CommunityCfg>,
    /// The v3 users.
    pub users: Vec<V3User>,
    /// The VACM rules.
    pub rules: Vec<VacmRule>,
}

impl AgentConfig {
    /// The shipped configuration: the community `public`, `*ANY`,
    /// `*READ`.
    #[must_use]
    pub fn shipped() -> Self {
        Self {
            communities: vec![CommunityCfg {
                name: b"public".to_vec(),
                managers: None,
                access: ObjAccess::Read,
                log_set: false,
                log_get: false,
            }],
            ..Self::default()
        }
    }

    /// The community a v1 or v2c message names, if `peer` may use it.
    /// A name the configuration has twice is taken from the first entry
    /// that admits `peer`.
    #[must_use]
    pub fn community(&self, name: &[u8], peer: IpAddr) -> Option<&CommunityCfg> {
        self.communities
            .iter()
            .find(|c| bool::from(c.name.as_slice().ct_eq(name)) && c.admits(peer))
    }

    /// A v3 user by name.
    #[must_use]
    pub fn user(&self, name: &[u8]) -> Option<&V3User> {
        self.users.iter().find(|u| u.user.name == name)
    }

    /// The VACM tables of this configuration.
    #[must_use]
    pub fn vacm(&self) -> Vacm {
        IbmModel {
            communities: self
                .communities
                .iter()
                .map(|c| Community {
                    name: c.name.clone(),
                    access: c.access,
                })
                .collect(),
            users: self.users.iter().map(|u| u.user.name.clone()).collect(),
            rules: self.rules.clone(),
        }
        .build()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_rules() {
        let r = AddressRule {
            addr: "192.0.2.0".parse().unwrap(),
            mask: Some("255.255.255.0".parse().unwrap()),
        };
        assert!(r.admits("192.0.2.77".parse().unwrap()));
        assert!(r.admits("::ffff:192.0.2.9".parse().unwrap()));
        assert!(!r.admits("192.0.3.1".parse().unwrap()));
        assert!(!r.admits("2001:db8::1".parse().unwrap()));
        let one = AddressRule {
            addr: "2001:db8::5".parse().unwrap(),
            mask: None,
        };
        assert!(one.admits("2001:db8::5".parse().unwrap()));
        assert!(!one.admits("2001:db8::6".parse().unwrap()));
    }

    #[test]
    fn community_lookup() {
        let mut c = AgentConfig::shipped();
        c.communities.push(CommunityCfg {
            name: b"private".to_vec(),
            managers: Some(vec![AddressRule {
                addr: "127.0.0.1".parse().unwrap(),
                mask: None,
            }]),
            access: ObjAccess::Write,
            log_set: false,
            log_get: false,
        });
        let local = "127.0.0.1".parse().unwrap();
        let other = "10.0.0.1".parse().unwrap();
        assert!(c.community(b"public", other).is_some());
        assert!(c.community(b"private", local).is_some());
        assert!(c.community(b"private", other).is_none());
        assert!(c.community(b"Public", local).is_none());
    }
}
