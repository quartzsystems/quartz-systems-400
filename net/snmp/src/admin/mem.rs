// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! [`SnmpAdmin`] over a configuration in memory, for tests and
//! Navigator's fixture: the checks are the model's (the same the
//! commands make), the messages the commands' IDs with short texts of
//! their own; keys are marks, not keys; a start or end moves the jobs in
//! the status.

use std::sync::Mutex;

use super::{
    AGENT_JOB, AdminError, Change, Done, Note, Result, SUBAGENT_JOB, Server, SnmpAdmin, SnmpJob,
    Status, TRAP_JOB, View,
};
use crate::config::check::{self, reason};
use crate::config::user::{PrivProtocol, SealedKeys, Secret, User, check_secrets};
use crate::config::{Config, Refusal};

/// Whether a profile has a special authority (`*IOSYSCFG`).
pub type HasSpecial = Box<dyn Fn(&str, &str) -> bool + Send + Sync>;

/// The administration over a configuration in memory.
pub struct MemAdmin {
    cfg: Mutex<Config>,
    status: Mutex<Status>,
    has: HasSpecial,
    now: u64,
}

/// The text of message `id` with values `v`, in this module's words.
fn text(id: &str, v: &[String]) -> String {
    let a = v.first().map_or("", String::as_str);
    match id {
        "CPF222E" => format!("Special authority {a} is needed for this."),
        "TCP4051" => format!("Community {a} added."),
        "TCP4052" => format!("Community {a} changed."),
        "TCP4053" => format!("Community {a} removed."),
        "TCP4008" => format!("Community {a} already exists."),
        "TCP4009" => format!("Community {a} does not exist."),
        "TCP4024" => format!("SNMPv3 user {a} added."),
        "TCP4025" => format!("SNMPv3 user {a} changed."),
        "TCP4026" => format!("SNMPv3 user {a} removed."),
        "TCP402C" => format!("SNMPv3 user {a} already exists."),
        "TCP4023" => format!("SNMPv3 user {a} does not exist."),
        "TCP401D" => format!("User {a} has the same authentication and privacy password."),
        "TCP401F" => "The SNMP configuration was changed.".into(),
        "TCP402D" => format!(
            "The value of {a} is not valid. Reason {}.",
            v.get(1).map_or("", String::as_str)
        ),
        "TCP400B" => "The SNMP agent is already active.".into(),
        "TCP400C" => "The SNMP agent is not active or is ending.".into(),
        "TCP1A07" => format!("{a} server starting."),
        "TCP1A08" => format!("{a} server already started."),
        "TCP1A09" => format!("{a} server not active."),
        "TCP1A0A" => format!("{a} server ending."),
        _ => format!("{id} {}", v.join(" ")),
    }
}

fn note(id: &str, v: &[&str]) -> Note {
    let v: Vec<String> = v.iter().map(|s| (*s).to_string()).collect();
    Note {
        msgid: id.into(),
        data: Vec::new(),
        text: text(id, &v),
    }
}

fn refused(r: &Refusal) -> AdminError {
    AdminError {
        kind: AdminError::kind_of(r.id),
        note: Note {
            msgid: r.id.into(),
            data: Vec::new(),
            text: text(r.id, &r.data),
        },
    }
}

impl AdminError {
    /// A refusal of the model's checks, worded as this module words it.
    #[must_use]
    pub fn of_refusal(r: &Refusal) -> Self {
        refused(r)
    }
}

fn fail(id: &str, v: &[&str]) -> AdminError {
    AdminError {
        kind: AdminError::kind_of(id),
        note: note(id, v),
    }
}

fn done(id: &str, v: &[&str]) -> Done {
    Done {
        notes: vec![note(id, v)],
    }
}

/// Keys as marks: a non-empty key for each secret given, the old ones
/// kept for those not given.
fn mark(u: &mut User, old: &SealedKeys, auth: &Secret, privacy: &Secret) {
    let k = |s: &Secret, was: &[u8]| match s {
        Secret::Given(_) => vec![1],
        Secret::Absent => was.to_vec(),
    };
    u.keys = SealedKeys {
        auth: k(auth, &old.auth),
        privacy: if u.privacy == PrivProtocol::None {
            Vec::new()
        } else {
            k(privacy, &old.privacy)
        },
        ..SealedKeys::default()
    };
}

impl MemAdmin {
    /// `cfg` with the agent's jobs `jobs` running; `has` answers whether
    /// a profile has a special authority; `now` is when a start starts.
    #[must_use]
    pub fn new(
        cfg: Config,
        engine_id: Vec<u8>,
        jobs: Vec<SnmpJob>,
        has: HasSpecial,
        now: u64,
    ) -> Self {
        Self {
            cfg: Mutex::new(cfg),
            status: Mutex::new(Status { jobs, engine_id }),
            has,
            now,
        }
    }

    fn need(&self, user: &str) -> Result<()> {
        if (self.has)(user, "*IOSYSCFG") {
            Ok(())
        } else {
            Err(fail("CPF222E", &["*IOSYSCFG"]))
        }
    }

    fn cfg(&self) -> std::sync::MutexGuard<'_, Config> {
        self.cfg
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn jobs(&self) -> std::sync::MutexGuard<'_, Status> {
        self.status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn apply(cfg: &mut Config, c: &Change) -> Result<Done> {
        match c {
            Change::Attributes(a) => {
                let users: Vec<&str> = cfg.users.iter().map(|u| u.name.as_str()).collect();
                a.validate(&users).map_err(|r| refused(&r))?;
                let (boots, change) = (cfg.attrs.engine_boots, cfg.attrs.change);
                let same = a.engine_id == cfg.attrs.engine_id;
                cfg.attrs = (**a).clone();
                cfg.attrs.engine_boots = if same { boots } else { 0 };
                cfg.attrs.change = change;
                Ok(done("TCP401F", &[]))
            }
            Change::AddCommunity(n) | Change::ChangeCommunity(n) => {
                let add = matches!(c, Change::AddCommunity(_));
                let at = cfg
                    .communities
                    .iter()
                    .position(|x| x.name == n.name && x.ascii == n.ascii);
                match (add, at) {
                    (true, Some(_)) => Err(fail("TCP4008", &[&n.name])),
                    (false, None) => Err(fail("TCP4009", &[&n.name])),
                    (_, at) => {
                        n.validate().map_err(|r| refused(&r))?;
                        match at {
                            Some(i) => cfg.communities[i] = n.clone(),
                            None => cfg.communities.push(n.clone()),
                        }
                        Ok(done(if add { "TCP4051" } else { "TCP4052" }, &[&n.name]))
                    }
                }
            }
            Change::RemoveCommunity { name, ascii } => {
                let at = cfg
                    .communities
                    .iter()
                    .position(|x| &x.name == name && x.ascii == *ascii)
                    .ok_or_else(|| fail("TCP4009", &[name]))?;
                cfg.communities.remove(at);
                Ok(done("TCP4053", &[name]))
            }
            Change::AddUser {
                user,
                auth,
                privacy,
            }
            | Change::ChangeUser {
                user,
                auth,
                privacy,
            } => {
                let add = matches!(c, Change::AddUser { .. });
                check::user_name("USRNAME", &user.name).map_err(|r| refused(&r))?;
                let at = cfg.users.iter().position(|x| x.name == user.name);
                let old = match (add, at) {
                    (true, Some(_)) => return Err(fail("TCP402C", &[&user.name])),
                    (false, None) => return Err(fail("TCP4023", &[&user.name])),
                    (_, Some(i)) => Some(cfg.users[i].clone()),
                    (_, None) => None,
                };
                let same = old.as_ref().filter(|o| o.auth == user.auth);
                let (has_a, has_p) = same.map_or((false, false), |o| {
                    (!o.keys.auth.is_empty(), !o.keys.privacy.is_empty())
                });
                let warn =
                    check_secrets(user, auth, privacy, has_a, has_p).map_err(|r| refused(&r))?;
                let mut u = user.clone();
                if let Some(o) = &old {
                    u.key_type = o.key_type;
                }
                mark(
                    &mut u,
                    &same.map(|o| o.keys.clone()).unwrap_or_default(),
                    auth,
                    privacy,
                );
                match at {
                    Some(i) => cfg.users[i] = u,
                    None => cfg.users.push(u),
                }
                let mut d = done(if add { "TCP4024" } else { "TCP4025" }, &[&user.name]);
                d.notes.extend(warn.iter().map(|w| refused(w).note));
                Ok(d)
            }
            Change::RemoveUser { name } => {
                let at = cfg
                    .users
                    .iter()
                    .position(|x| &x.name == name)
                    .ok_or_else(|| fail("TCP4023", &[name]))?;
                let a = &cfg.attrs;
                if a.trap_managers
                    .iter()
                    .any(|t| t.kind.v3() && &t.name == name)
                    || a.local_trap_manager.user.as_ref() == Some(name)
                {
                    return Err(refused(&Refusal::parm("USRNAME", reason::NO_SUCH_USER)));
                }
                cfg.users.remove(at);
                Ok(done("TCP4026", &[name]))
            }
            Change::AddRule(r) | Change::ChangeRule(r) => {
                let add = matches!(c, Change::AddRule(_));
                let at = cfg
                    .rules
                    .iter()
                    .position(|x| x.name.eq_ignore_ascii_case(&r.name));
                match (add, at) {
                    (true, Some(_)) => Err(refused(&Refusal::parm("RULNAME", reason::RULE_EXISTS))),
                    (false, None) => Err(refused(&Refusal::parm("RULNAME", reason::RULE_MISSING))),
                    (_, at) => {
                        r.validate().map_err(|e| refused(&e))?;
                        match at {
                            Some(i) => cfg.rules[i] = r.clone(),
                            None => cfg.rules.push(r.clone()),
                        }
                        Ok(done("TCP401F", &[]))
                    }
                }
            }
            Change::RemoveRule { name } => {
                let at = cfg
                    .rules
                    .iter()
                    .position(|x| x.name.eq_ignore_ascii_case(name))
                    .ok_or_else(|| refused(&Refusal::parm("RULNAME", reason::RULE_MISSING)))?;
                cfg.rules.remove(at);
                Ok(done("TCP401F", &[]))
            }
        }
    }

    fn job(&self, name: &str, number: u32) -> SnmpJob {
        SnmpJob {
            name: name.into(),
            job: format!("{number:06}/QTCP/{name}"),
            since: self.now,
            ending: false,
        }
    }
}

impl SnmpAdmin for MemAdmin {
    fn read(&self, user: &str) -> Result<View> {
        self.need(user)?;
        let mut config = self.cfg().clone();
        for u in &mut config.users {
            u.keys = SealedKeys::default();
        }
        Ok(View {
            config,
            status: self.jobs().clone(),
        })
    }

    fn change(&self, user: &str, change: &Change) -> Result<Done> {
        self.need(user)?;
        let mut cfg = self.cfg();
        let mut next = cfg.clone();
        let d = Self::apply(&mut next, change)?;
        next.attrs.change = next.attrs.change.wrapping_add(1);
        *cfg = next;
        Ok(d)
    }

    fn start(&self, user: &str, server: Server, _forward: bool) -> Result<Done> {
        self.need(user)?;
        let trap = self.cfg().attrs.local_trap_manager.start;
        let mut st = self.jobs();
        let base = 200_000 + u32::try_from(st.jobs.len()).unwrap_or(0) * 10;
        match server {
            Server::Agent => {
                if st.agent_active() {
                    return Err(fail("TCP400B", &[]));
                }
                st.jobs.push(self.job(AGENT_JOB, base + 1));
                st.jobs.push(self.job(SUBAGENT_JOB, base + 2));
                if trap && !st.trap_manager_active() {
                    st.jobs.push(self.job(TRAP_JOB, base + 3));
                }
                Ok(done("TCP1A07", &["*SNMP"]))
            }
            Server::TrapManager => {
                if st.trap_manager_active() {
                    return Err(fail("TCP1A08", &[TRAP_JOB]));
                }
                st.jobs.push(self.job(TRAP_JOB, base + 3));
                Ok(done("TCP1A07", &[TRAP_JOB]))
            }
        }
    }

    fn end(&self, user: &str, server: Server) -> Result<Done> {
        self.need(user)?;
        let mut st = self.jobs();
        match server {
            Server::Agent => {
                if !st.agent_active() {
                    return Err(fail("TCP400C", &[]));
                }
                st.jobs.clear();
                Ok(done("TCP1A0A", &["*SNMP"]))
            }
            Server::TrapManager => {
                if !st.trap_manager_active() {
                    return Err(fail("TCP1A09", &[TRAP_JOB]));
                }
                st.jobs.retain(|j| j.name != TRAP_JOB);
                Ok(done("TCP1A0A", &[TRAP_JOB]))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admin::ErrorKind;
    use crate::config::Community;
    use crate::config::community::ComAccess;

    fn admin() -> MemAdmin {
        MemAdmin::new(
            Config::default(),
            vec![0x80, 0, 0x7e, 0xd9, 4, b'Q', b'S'],
            Vec::new(),
            Box::new(|u, _| u == "QSECOFR"),
            100,
        )
    }

    #[test]
    fn changes_follow_the_commands_checks() {
        let a = admin();
        assert_eq!(a.read("WEBUSER").unwrap_err().note.msgid, "CPF222E");
        let e = a
            .change("QSECOFR", &Change::AddCommunity(Community::public()))
            .unwrap_err();
        assert_eq!(
            (e.kind, e.note.msgid.as_str()),
            (ErrorKind::Exists, "TCP4008")
        );
        let mut c = Community::new("ops", true);
        c.access = ComAccess::Own(crate::config::Access::Write);
        let d = a.change("QSECOFR", &Change::AddCommunity(c)).unwrap();
        assert_eq!(d.notes[0].text, "Community ops added.");
        let u = User::new("mon");
        let e = a
            .change(
                "QSECOFR",
                &Change::AddUser {
                    user: u.clone(),
                    auth: Secret::Absent,
                    privacy: Secret::Absent,
                },
            )
            .unwrap_err();
        assert_eq!(e.note.msgid, "TCP401A");
        let d = a
            .change(
                "QSECOFR",
                &Change::AddUser {
                    user: u.clone(),
                    auth: Secret::Given("authpass1".into()),
                    privacy: Secret::Given("authpass1".into()),
                },
            )
            .unwrap();
        assert_eq!(d.notes[1].msgid, "TCP401D");
        // The keys stand: a change without passwords keeps them.
        a.change(
            "QSECOFR",
            &Change::ChangeUser {
                user: u,
                auth: Secret::Absent,
                privacy: Secret::Absent,
            },
        )
        .unwrap();
        let v = a.read("QSECOFR").unwrap();
        assert!(v.config.users[0].keys.auth.is_empty(), "no key is read");
        assert_eq!(v.config.attrs.change, 3);
    }

    #[test]
    fn starts_and_ends() {
        let a = admin();
        a.start("QSECOFR", Server::Agent, false).unwrap();
        assert_eq!(
            a.start("QSECOFR", Server::Agent, false)
                .unwrap_err()
                .note
                .msgid,
            "TCP400B"
        );
        assert!(a.read("QSECOFR").unwrap().status.agent_active());
        a.end("QSECOFR", Server::Agent).unwrap();
        assert_eq!(
            a.end("QSECOFR", Server::TrapManager)
                .unwrap_err()
                .note
                .msgid,
            "TCP1A09"
        );
    }
}
