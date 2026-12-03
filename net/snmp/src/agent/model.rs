// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The configuration as the service keeps it (`crate::config`,
//! `QATOSCFG`'s records) made into what the agent runs with: the
//! communities' bytes on the wire, `*SNMPATR` resolved, the v3 users
//! with the keys the service localized, the trap managers and the VACM
//! rules (docs/SNMP.md §3.5).

use std::net::{IpAddr, SocketAddr};

use super::config::{
    AddressRule, AgentConfig, Attributes, CommunityCfg, MasterKeys, TrapSecurity, TrapTarget,
    V3User,
};
use crate::config::attrs::{Contact, Description, TrapKind, V3Mode};
use crate::config::rule::{Object, RuleAccess};
use crate::config::{self, Access, Config, check};
use crate::msg::{MAX_MESSAGE, Version};
use crate::usm::UsmUser;
use crate::vacm::ibm::{ObjAccess, ObjectSel, VacmRule, ViewTypes};

/// The port trap managers listen on.
pub const TRAP_PORT: u16 = 162;

/// One user's keys as the service gives them: localized to the agent's
/// engine, and before localization when made from passwords.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct UserKeys {
    /// The user's name.
    pub user: String,
    /// The authentication key, localized; empty without.
    pub auth: Vec<u8>,
    /// The privacy key, localized; empty without.
    pub privacy: Vec<u8>,
    /// `Ku` of the authentication key; empty for localized keys.
    pub master_auth: Vec<u8>,
    /// `Ku` of the privacy key; empty for localized keys.
    pub master_privacy: Vec<u8>,
}

impl std::fmt::Debug for UserKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserKeys")
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

/// What the system supplies for the special values: `SYSD(*SYSGEN)`'s
/// text and `*CNTINF`'s contact.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemText {
    /// The system's model, release and serial number.
    pub sysgen: String,
    /// The contact information (`CHGCNTINF`).
    pub contact: String,
}

fn access(a: Access) -> ObjAccess {
    match a {
        Access::Read => ObjAccess::Read,
        Access::Write => ObjAccess::Write,
        Access::None => ObjAccess::None,
    }
}

/// A community's or trap community's bytes: ASCII, or CCSID 37 under
/// `ASCIICOM(*NO)`.
fn wire(name: &str, ascii: bool) -> Vec<u8> {
    if ascii {
        name.as_bytes().to_vec()
    } else {
        ccsid::to_ebcdic(name).unwrap_or_else(|_| name.as_bytes().to_vec())
    }
}

fn text_of(c: &Contact, sys: &SystemText) -> String {
    match c {
        Contact::None => String::new(),
        Contact::CntInf => sys.contact.clone(),
        Contact::Text(t) => t.clone(),
    }
}

/// The USM user `u` is, from `keys`; `None` when its keys are not there
/// (localized to another engine) or do not fit its protocols.
fn usm_user(u: &config::User, keys: &[UserKeys]) -> Option<(UsmUser, Option<MasterKeys>)> {
    let name = u.name.as_bytes();
    let Some(auth) = u.auth.usm() else {
        return Some((UsmUser::no_auth(name), None));
    };
    let k = keys.iter().find(|k| k.user == u.name)?;
    let privacy = u.privacy.usm().filter(|_| !k.privacy.is_empty());
    let user = UsmUser::from_localized(
        name,
        Some((auth, k.auth.clone())),
        privacy.map(|p| (p, k.privacy.clone())),
    )
    .map_err(|e| tracing::warn!(user = %u.name, "SNMP user left out: {e}"))
    .ok()?;
    let master = (!k.master_auth.is_empty()).then(|| MasterKeys {
        name: name.to_vec(),
        auth: Some((auth, k.master_auth.clone())),
        privacy: privacy
            .filter(|_| !k.master_privacy.is_empty())
            .map(|p| (p, k.master_privacy.clone())),
    });
    Some((user, master))
}

fn rule(r: &config::Rule) -> VacmRule {
    VacmRule {
        name: r.name.clone(),
        include: r.access == RuleAccess::Include,
        view_types: ViewTypes {
            read: r.views.read,
            write: r.views.write,
            notify: r.views.notify,
        },
        objects: if r.objects.is_empty() {
            vec![ObjectSel::All]
        } else {
            r.objects
                .iter()
                .map(|o| match o {
                    Object::Id(oid) => ObjectSel::Oid(oid.clone()),
                    Object::Special(s) => s.parse().unwrap_or(ObjectSel::All),
                })
                .collect()
        },
        users: (!r.users.is_empty())
            .then(|| r.users.iter().map(|u| u.as_bytes().to_vec()).collect()),
    }
}

/// A trap manager entry as a target; `None` when its address is not one
/// or its user has no keys here.
fn target(t: &config::attrs::TrapManager, cfg: &Config, keys: &[UserKeys]) -> Option<TrapTarget> {
    let ip: IpAddr = check::address(&t.address).ok()?;
    let addr = SocketAddr::new(ip, TRAP_PORT);
    let (security, inform) = match t.kind {
        TrapKind::TrapV1 => (
            TrapSecurity::Community {
                version: Version::V1,
                community: wire(&t.name, t.ascii),
            },
            false,
        ),
        TrapKind::TrapV3 | TrapKind::InformV3 => {
            let u = cfg.user(&t.name)?;
            let (user, master) = usm_user(u, keys)?;
            let level = user.max_level();
            (
                TrapSecurity::Usm {
                    user,
                    level,
                    master,
                },
                t.kind == TrapKind::InformV3,
            )
        }
    };
    Some(TrapTarget {
        addr,
        security,
        inform,
    })
}

/// What the agent runs with, from the configuration `cfg` and the keys
/// the service localized to the agent's engine.
#[must_use]
pub fn agent_config(cfg: &Config, keys: &[UserKeys], sys: &SystemText) -> AgentConfig {
    let a = &cfg.attrs;
    let attrs = Attributes {
        descr: match &a.sysd {
            Description::None => None,
            Description::SysGen => Some(sys.sysgen.clone()),
            Description::Text(t) => Some(t.clone()),
        },
        contact: text_of(&a.contact, sys),
        location: text_of(&a.location, sys),
        auth_traps: a.auth_traps,
        log_set: a.log_set,
        log_get: a.log_get,
        log_traps: a.log_trap,
        allow_v3: a.v3.v3(),
        allow_v1: a.v3.v1_v2c(),
        default_timeout: u32::from(a.default_timeout),
        max_timeout: u32::from(a.max_timeout),
        max_message: MAX_MESSAGE,
        trap_managers: a
            .trap_managers
            .iter()
            .filter_map(|t| target(t, cfg, keys))
            .collect(),
    };
    let communities = if a.v3 == V3Mode::V3Only || a.v3 == V3Mode::V3Agent {
        Vec::new()
    } else {
        cfg.communities
            .iter()
            .map(|c| CommunityCfg {
                name: wire(&c.name, c.ascii),
                managers: (!c.managers.is_empty()).then(|| {
                    c.managers
                        .iter()
                        .filter_map(|m| {
                            let addr = check::address(&m.address).ok()?;
                            let mask = if m.mask.trim().is_empty() {
                                None
                            } else {
                                Some(check::mask(addr, &m.mask).ok()?)
                            };
                            Some(AddressRule { addr, mask })
                        })
                        .collect()
                }),
                access: access(c.access.resolve(a.access)),
                log_set: c.log_set.resolve(a.log_set),
                log_get: c.log_get.resolve(a.log_get),
            })
            .collect()
    };
    let users = cfg
        .users
        .iter()
        .filter_map(|u| {
            let (user, _) = usm_user(u, keys)?;
            Some(V3User {
                user,
                log_set: u.log_set.resolve(a.log_set),
                log_get: u.log_get.resolve(a.log_get),
            })
        })
        .collect();
    AgentConfig {
        attrs,
        communities,
        users,
        rules: cfg.rules.iter().map(rule).collect(),
    }
}

/// The local trap manager's v3 user (`LCLTRPMGR`'s), with its keys
/// before localization: traps come from other engines.
#[must_use]
pub fn trap_manager_user(cfg: &Config, keys: &[UserKeys]) -> Option<(UsmUser, Option<MasterKeys>)> {
    let name = cfg.attrs.local_trap_manager.user.as_deref()?;
    usm_user(cfg.user(name)?, keys)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::attrs::TrapManager;
    use crate::config::community::{ComAccess, Manager};
    use crate::config::user::{AuthProtocol, PrivProtocol};
    use crate::usm::SecurityLevel;

    fn keys_for(name: &str) -> UserKeys {
        UserKeys {
            user: name.into(),
            auth: vec![1; 20],
            privacy: vec![2; 20],
            master_auth: vec![3; 20],
            master_privacy: vec![4; 20],
        }
    }

    #[test]
    fn communities_users_and_traps() {
        let mut cfg = Config::default();
        let mut w = config::Community::new("rw", false);
        w.access = ComAccess::Own(Access::Write);
        w.managers = vec![Manager {
            address: "192.0.2.0".into(),
            mask: "255.255.255.0".into(),
        }];
        cfg.communities.push(w);
        cfg.attrs.v3 = V3Mode::Yes;
        cfg.attrs.log_get = true;
        let mut u = config::User::new("mon");
        u.auth = AuthProtocol::HmacSha;
        u.privacy = PrivProtocol::CfbAes;
        cfg.users.push(u);
        cfg.users.push(config::User::new("nokeys"));
        cfg.attrs.trap_managers = vec![
            TrapManager {
                address: "192.0.2.9".into(),
                mask: "255.255.255.255".into(),
                name: "public".into(),
                ascii: true,
                kind: TrapKind::TrapV1,
            },
            TrapManager {
                address: "2001:db8::9".into(),
                mask: "128".into(),
                name: "mon".into(),
                ascii: true,
                kind: TrapKind::InformV3,
            },
        ];
        let sys = SystemText::default();
        let a = agent_config(&cfg, &[keys_for("mon")], &sys);
        assert!(a.attrs.allow_v3 && a.attrs.allow_v1);
        assert_eq!(a.communities.len(), 2);
        let rw = &a.communities[1];
        assert_eq!(rw.name, ccsid::to_ebcdic("rw").unwrap());
        assert_eq!(rw.access, ObjAccess::Write);
        assert!(rw.log_get);
        assert!(rw.admits("192.0.2.200".parse().unwrap()));
        assert!(!rw.admits("192.0.3.1".parse().unwrap()));
        assert_eq!(a.users.len(), 1, "a user without keys is left out");
        assert_eq!(a.users[0].user.max_level(), SecurityLevel::AuthPriv);
        assert_eq!(a.attrs.trap_managers.len(), 2);
        let inf = &a.attrs.trap_managers[1];
        assert!(inf.inform);
        assert_eq!(inf.addr.port(), TRAP_PORT);
        match &inf.security {
            TrapSecurity::Usm { master, level, .. } => {
                assert!(master.is_some());
                assert_eq!(*level, SecurityLevel::AuthPriv);
            }
            TrapSecurity::Community { .. } => panic!("a v3 target"),
        }
        cfg.attrs.v3 = V3Mode::V3Only;
        let a = agent_config(&cfg, &[keys_for("mon")], &sys);
        assert!(a.communities.is_empty() && !a.attrs.allow_v1);
    }
}
