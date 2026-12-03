// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The configuration as the plain rows of RFC 3415's tables, which the
//! VACM builder (`crate::vacm`) takes: who is in which group, what each
//! group may reach at which security level, and the views.
//!
//! - A community is the security name of its own name under v1 and v2c
//!   (RFC 3584's mapping); the communities that read are in group
//!   `QSCOMREAD`, those that write in `QSCOMWRITE`, `OBJACC(*NONE)`
//!   ones in none. Both groups read the whole tree (`QSALL`); the
//!   write group writes it too (the MIB says what is writable).
//! - User number `n` (in the configuration's order) is in group
//!   `QSUSRn` under v3, at its own security level, with the views
//!   `QSUSRnR`, `QSUSRnW` and `QSUSRnN` made of the rules that name it
//!   in order (a later rule's entry for the same subtree replaces an
//!   earlier one, as the view table's index does). A user no rule names
//!   gets the attributes' `OBJACC` over the whole tree.

use super::rule::{ALL_OBJECTS, RuleAccess};
use super::{Access, Config};
use crate::oid::Oid;

/// The view of the whole tree.
pub const VIEW_ALL: &str = "QSALL";
/// The group of the communities that read.
pub const GROUP_READ: &str = "QSCOMREAD";
/// The group of the communities that write.
pub const GROUP_WRITE: &str = "QSCOMWRITE";

/// A security model (RFC 3411 `SnmpSecurityModel`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Model {
    /// SNMP v1 (1).
    V1,
    /// SNMP v2c (2).
    V2c,
    /// The USM (3).
    Usm,
}

impl Model {
    /// Its number.
    #[must_use]
    pub fn number(self) -> u8 {
        match self {
            Self::V1 => 1,
            Self::V2c => 2,
            Self::Usm => 3,
        }
    }
}

/// A `vacmSecurityToGroupTable` row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    /// The security model.
    pub model: Model,
    /// The security name: a community's name or a user's.
    pub name: String,
    /// The group.
    pub group: String,
}

/// A `vacmAccessTable` row (no context prefix: QS/400 has one context).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessRow {
    /// The group.
    pub group: String,
    /// The security model.
    pub model: Model,
    /// The lowest security level: 1 noAuthNoPriv, 2 authNoPriv, 3
    /// authPriv.
    pub level: u8,
    /// The read view; empty for none.
    pub read: String,
    /// The write view; empty for none.
    pub write: String,
    /// The notify view; empty for none.
    pub notify: String,
}

/// A `vacmViewTreeFamilyTable` row (no mask: the whole subtree).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewRow {
    /// The view.
    pub view: String,
    /// The subtree.
    pub subtree: Oid,
    /// Included, or excluded.
    pub included: bool,
}

/// The three tables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VacmInput {
    /// Who is in which group.
    pub members: Vec<Member>,
    /// What each group may reach.
    pub access: Vec<AccessRow>,
    /// The views.
    pub views: Vec<ViewRow>,
}

impl VacmInput {
    fn view(&mut self, view: &str, subtree: Oid, included: bool) {
        if let Some(v) = self
            .views
            .iter_mut()
            .find(|v| v.view == view && v.subtree == subtree)
        {
            v.included = included;
        } else {
            self.views.push(ViewRow {
                view: view.to_string(),
                subtree,
                included,
            });
        }
    }
}

/// The tables `cfg` makes, for the versions the attributes allow.
#[must_use]
pub fn vacm_input(cfg: &Config) -> VacmInput {
    let mut out = VacmInput::default();
    out.view(VIEW_ALL, Oid::from_slice(ALL_OBJECTS), true);
    let attr = cfg.attrs.access;
    if cfg.attrs.v3.v1_v2c() {
        for c in &cfg.communities {
            let group = match c.access.resolve(attr) {
                Access::Read => GROUP_READ,
                Access::Write => GROUP_WRITE,
                Access::None => continue,
            };
            for model in [Model::V1, Model::V2c] {
                out.members.push(Member {
                    model,
                    name: c.name.clone(),
                    group: group.to_string(),
                });
            }
        }
        for (group, write) in [(GROUP_READ, ""), (GROUP_WRITE, VIEW_ALL)] {
            for model in [Model::V1, Model::V2c] {
                out.access.push(AccessRow {
                    group: group.to_string(),
                    model,
                    level: 1,
                    read: VIEW_ALL.to_string(),
                    write: write.to_string(),
                    notify: VIEW_ALL.to_string(),
                });
            }
        }
    }
    if !cfg.attrs.v3.v3() {
        return out;
    }
    for (n, u) in cfg.users.iter().enumerate() {
        let group = format!("QSUSR{n}");
        let (r, w, nv) = (
            format!("{group}R"),
            format!("{group}W"),
            format!("{group}N"),
        );
        let rules: Vec<_> = cfg.rules.iter().filter(|x| x.names(&u.name)).collect();
        let (mut read, mut write, mut notify) = (false, false, false);
        if rules.is_empty() {
            let all = Oid::from_slice(ALL_OBJECTS);
            read = attr != Access::None;
            write = attr == Access::Write;
            notify = read;
            if read {
                out.view(&r, all.clone(), true);
                out.view(&nv, all.clone(), true);
            }
            if write {
                out.view(&w, all, true);
            }
        }
        for x in rules {
            let inc = x.access == RuleAccess::Include;
            for s in x.subtrees() {
                for (on, view, used) in [
                    (x.views.read, &r, &mut read),
                    (x.views.write, &w, &mut write),
                    (x.views.notify, &nv, &mut notify),
                ] {
                    if on {
                        out.view(view, s.clone(), inc);
                        *used = true;
                    }
                }
            }
        }
        out.members.push(Member {
            model: Model::Usm,
            name: u.name.clone(),
            group: group.clone(),
        });
        let pick = |on: bool, v: &str| if on { v.to_string() } else { String::new() };
        out.access.push(AccessRow {
            group,
            model: Model::Usm,
            level: u.level(),
            read: pick(read, &r),
            write: pick(write, &w),
            notify: pick(notify, &nv),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::attrs::V3Mode;
    use super::super::community::{ComAccess, Community};
    use super::super::rule::{Object, Rule, Views};
    use super::super::user::User;
    use super::*;

    #[test]
    fn communities_and_users() {
        let mut cfg = Config::default();
        let mut w = Community::new("rw", true);
        w.access = ComAccess::Own(Access::Write);
        cfg.communities.push(w);
        let mut n = Community::new("off", true);
        n.access = ComAccess::Own(Access::None);
        cfg.communities.push(n);
        let t = vacm_input(&cfg);
        assert!(
            t.members
                .iter()
                .any(|m| m.name == "public" && m.group == GROUP_READ)
        );
        assert!(
            t.members
                .iter()
                .any(|m| m.name == "rw" && m.group == GROUP_WRITE)
        );
        assert!(!t.members.iter().any(|m| m.name == "off"));
        assert!(!t.members.iter().any(|m| m.model == Model::Usm));

        cfg.attrs.v3 = V3Mode::V3Only;
        cfg.users = vec![User::new("a"), User::new("b")];
        let mut r = Rule::new("R1");
        r.access = RuleAccess::Exclude;
        r.views = Views::parse(&["*READ"]).unwrap();
        r.objects = vec![Object::parse("*TCP").unwrap()];
        r.users = vec!["a".into()];
        let mut all = Rule::new("R0");
        all.users = vec!["a".into()];
        cfg.rules = vec![all, r];
        let t = vacm_input(&cfg);
        assert!(!t.members.iter().any(|m| m.model != Model::Usm));
        let a = t.access.iter().find(|x| x.group == "QSUSR0").unwrap();
        assert_eq!((a.level, a.read.as_str()), (3, "QSUSR0R"));
        assert!(t.views.iter().any(|v| v.view == "QSUSR0R"
            && v.subtree == Oid::from_slice(&[1, 3, 6, 1, 2, 1, 6])
            && !v.included));
        let b = t.access.iter().find(|x| x.group == "QSUSR1").unwrap();
        assert_eq!((b.read.as_str(), b.write.as_str()), ("QSUSR1R", ""));
    }
}
