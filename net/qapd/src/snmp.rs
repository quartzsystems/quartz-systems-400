// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The `Snmp` service (version 14, draft; docs/QAP.md "Service 15
//! `Snmp`") on a secondary thread: each request passes the exit point
//! `QS400_QAP_MGMT` (server `*QAPSNMP`), then runs as the signed-on
//! profile through the SNMP administration (`snmp::admin::SnmpAdmin`,
//! the storage service's `snmp_admin`): a change is the configuration
//! command itself, which checks the authority (`*IOSYSCFG`), validates
//! and words the refusal. The host gives the interface
//! ([`ThreadHost::snmp`]).

use qap_proto::ops::snmp::{
    Communities, Community, CommunityRef, Manager, NameRef, SetSnmpUser, SnmpAttributes, SnmpJob,
    SnmpServer, SnmpServerRef, SnmpStatus, SnmpUser, SnmpUsers, TrapManager, VacmRule, VacmRules,
};
use qap_proto::types::JobId;
use qap_proto::{Envelope, Op, ServerMessage, Status};
use snmp::admin::{self as a, AdminError, Change, Note, Server};
use snmp::config::attrs::{self as at, Attributes, Contact, Description, LocalTrapManager};
use snmp::config::community::{self as cm, ComAccess};
use snmp::config::rule::{Object, RuleAccess, Views};
use snmp::config::user::{AuthProtocol, PrivProtocol, Secret, StorageType};
use snmp::config::{Access, Inherit, Rule, User};

use crate::conn::Answer;
use crate::host::{Refusal, ThreadHost, no_database};
use crate::manage::{EXIT_FORMAT, EXIT_POINT, ExitRequest, NO_MANAGE};

/// The server field of this service's exit requests.
pub const SERVER: &str = "*QAPSNMP";

/// The status a refusal of the interface stands for.
#[must_use]
pub fn status_of(k: a::ErrorKind) -> Status {
    match k {
        a::ErrorKind::NotAuthorized => Status::NotAuthorized,
        a::ErrorKind::NotFound => Status::NotFound,
        a::ErrorKind::Exists => Status::Exists,
        a::ErrorKind::Invalid | a::ErrorKind::Unavailable | a::ErrorKind::Failed => Status::Error,
    }
}

/// A note as the job sends it: the host's message for its ID with the
/// note's data, the note's own text when it has one.
fn server_message(host: &mut dyn ThreadHost, n: &Note, severity: u8) -> ServerMessage {
    let mut m = host.message_data(&n.msgid, &n.data);
    if !n.text.is_empty() {
        m.text.clone_from(&n.text);
    }
    m.id.clone_from(&n.msgid);
    m.severity = severity;
    m
}

fn refusal(host: &mut dyn ThreadHost, e: &AdminError) -> Refusal {
    Refusal {
        status: status_of(e.kind),
        message: server_message(host, &e.note, 40),
    }
}

fn ms(secs: u64) -> i64 {
    i64::try_from(secs).unwrap_or(i64::MAX).saturating_mul(1000)
}

fn job_id(q: &str) -> JobId {
    let mut p = q.splitn(3, '/');
    let (number, user, name) = (
        p.next().unwrap_or_default(),
        p.next().unwrap_or_default(),
        p.next().unwrap_or_default(),
    );
    JobId {
        name: name.into(),
        user: user.into(),
        number: number.into(),
    }
}

/// The status as the protocol carries it.
#[must_use]
pub fn status_out(v: &a::View) -> SnmpStatus {
    SnmpStatus {
        jobs: v
            .status
            .jobs
            .iter()
            .map(|j| SnmpJob {
                job: job_id(&j.job),
                since: ms(j.since),
                ending: j.ending,
            })
            .collect(),
        engine_id: v.status.engine_id.clone(),
        engine_boots: v.config.attrs.engine_boots,
        agent_active: v.status.agent_active(),
        trap_manager_active: v.status.trap_manager_active(),
    }
}

/// The attributes as the protocol carries them.
#[must_use]
pub fn attributes_out(t: &Attributes) -> SnmpAttributes {
    let contact = |c: &Contact| match c {
        Contact::None => "*NONE".to_string(),
        Contact::CntInf => "*CNTINF".into(),
        Contact::Text(t) => t.clone(),
    };
    SnmpAttributes {
        description: match &t.sysd {
            Description::None => "*NONE".into(),
            Description::SysGen => "*SYSGEN".into(),
            Description::Text(s) => s.clone(),
        },
        contact: contact(&t.contact),
        location: contact(&t.location),
        auth_traps: t.auth_traps,
        autostart: t.autostart,
        object_access: t.access.keyword().into(),
        log_set: t.log_set,
        log_get: t.log_get,
        log_traps: t.log_trap,
        v3: t.v3.keyword().into(),
        default_timeout: t.default_timeout,
        max_timeout: t.max_timeout,
        stats_interval: t.stats_interval,
        engine_id: t.engine_id.clone(),
        trap_managers: t
            .trap_managers
            .iter()
            .map(|m| TrapManager {
                address: m.address.clone(),
                mask: m.mask.clone(),
                name: m.name.clone(),
                ascii: m.ascii,
                kind: m.kind.keyword().into(),
            })
            .collect(),
        local_start: t.local_trap_manager.start,
        local_forward: t.local_trap_manager.forward,
        local_user: t.local_trap_manager.user.clone(),
        local_inform_address: t.local_trap_manager.inform_address.clone(),
    }
}

/// `b` over the attributes `base`; `None` for a special value the
/// command does not have.
#[must_use]
pub fn attributes_in(b: &SnmpAttributes, base: &Attributes) -> Option<Attributes> {
    let up = |s: &str| s.trim().to_ascii_uppercase();
    let contact = |s: &str| match up(s).as_str() {
        "" | "*NONE" => Contact::None,
        "*CNTINF" => Contact::CntInf,
        _ => Contact::Text(s.trim().into()),
    };
    let mut t = base.clone();
    t.sysd = match up(&b.description).as_str() {
        "" | "*NONE" => Description::None,
        "*SYSGEN" => Description::SysGen,
        _ => Description::Text(b.description.trim().into()),
    };
    t.contact = contact(&b.contact);
    t.location = contact(&b.location);
    t.auth_traps = b.auth_traps;
    t.autostart = b.autostart;
    t.access = Access::parse(&b.object_access)?;
    t.log_set = b.log_set;
    t.log_get = b.log_get;
    t.log_trap = b.log_traps;
    t.v3 = at::V3Mode::parse(&b.v3)?;
    t.default_timeout = b.default_timeout;
    t.max_timeout = b.max_timeout;
    t.stats_interval = b.stats_interval;
    t.engine_id.clone_from(&b.engine_id);
    t.trap_managers = b
        .trap_managers
        .iter()
        .map(|m| {
            Some(at::TrapManager {
                address: m.address.clone(),
                mask: m.mask.clone(),
                name: m.name.clone(),
                ascii: m.ascii,
                kind: at::TrapKind::parse(&m.kind)?,
            })
        })
        .collect::<Option<_>>()?;
    t.local_trap_manager = LocalTrapManager {
        start: b.local_start,
        forward: b.local_forward,
        user: b.local_user.clone(),
        inform_address: b.local_inform_address.clone(),
    };
    Some(t)
}

/// A community as the protocol carries it.
#[must_use]
pub fn community_out(c: &cm::Community) -> Community {
    Community {
        name: c.name.clone(),
        ascii: c.ascii,
        managers: c
            .managers
            .iter()
            .map(|m| Manager {
                address: m.address.clone(),
                mask: m.mask.clone(),
            })
            .collect(),
        object_access: c.access.keyword().into(),
        log_set: c.log_set.keyword().into(),
        log_get: c.log_get.keyword().into(),
    }
}

/// A community of a request; `None` for a value the command does not
/// have.
#[must_use]
pub fn community_in(c: &Community) -> Option<cm::Community> {
    Some(cm::Community {
        name: c.name.clone(),
        ascii: c.ascii,
        managers: c
            .managers
            .iter()
            .map(|m| cm::Manager {
                address: m.address.clone(),
                mask: m.mask.clone(),
            })
            .collect(),
        access: ComAccess::parse(&c.object_access)?,
        log_set: Inherit::parse(&c.log_set)?,
        log_get: Inherit::parse(&c.log_get)?,
    })
}

/// A user as the protocol carries it, without its keys.
#[must_use]
pub fn user_out(u: &User) -> SnmpUser {
    SnmpUser {
        name: u.name.clone(),
        auth_protocol: u.auth.keyword().into(),
        privacy_protocol: u.privacy.keyword().into(),
        storage: u.storage.keyword().into(),
        log_set: u.log_set.keyword().into(),
        log_get: u.log_get.keyword().into(),
        has_auth_key: u.auth != AuthProtocol::None,
        has_privacy_key: u.privacy != PrivProtocol::None,
    }
}

fn user_in(u: &SnmpUser) -> Option<User> {
    Some(User {
        auth: AuthProtocol::parse(&u.auth_protocol)?,
        privacy: PrivProtocol::parse(&u.privacy_protocol)?,
        storage: StorageType::parse(&u.storage)?,
        log_set: Inherit::parse(&u.log_set)?,
        log_get: Inherit::parse(&u.log_get)?,
        ..User::new(&u.name)
    })
}

fn secret(s: Option<&qap_proto::Secret>) -> Secret {
    s.map_or(Secret::Absent, |s| Secret::Given(s.expose().to_string()))
}

/// A rule as the protocol carries it.
#[must_use]
pub fn rule_out(r: &Rule) -> VacmRule {
    VacmRule {
        name: r.name.clone(),
        exclude: r.access == RuleAccess::Exclude,
        read: r.views.read,
        write: r.views.write,
        notify: r.views.notify,
        objects: r.objects.iter().map(Object::keyword).collect(),
        users: r.users.clone(),
    }
}

/// A rule of a request; the refusal of an object ID the command would
/// refuse.
fn rule_in(r: &VacmRule) -> Result<Rule, AdminError> {
    Ok(Rule {
        access: if r.exclude {
            RuleAccess::Exclude
        } else {
            RuleAccess::Include
        },
        views: Views {
            read: r.read,
            write: r.write,
            notify: r.notify,
        },
        objects: r
            .objects
            .iter()
            .map(|o| Object::parse(o).map_err(|e| AdminError::of_refusal(&e)))
            .collect::<Result<_, _>>()?,
        users: r.users.clone(),
        ..Rule::new(&r.name)
    })
}

fn server_in(s: SnmpServer) -> Server {
    match s {
        SnmpServer::Agent => Server::Agent,
        SnmpServer::TrapManager => Server::TrapManager,
    }
}

/// The exit request for `op` with body `req`; `None` when the body
/// does not decode.
fn exit_request(user: &str, op: Op, req: &Envelope) -> Option<ExitRequest> {
    let (target, detail) = match op {
        Op::GetSnmpStatus
        | Op::GetSnmpAttributes
        | Op::ListCommunities
        | Op::ListSnmpUsers
        | Op::ListVacmRules => ("*ALL".into(), String::new()),
        Op::SetSnmpAttributes => {
            req.body_as::<SnmpAttributes>().ok()?;
            ("*SNMPA".into(), String::new())
        }
        Op::AddCommunity | Op::ChangeCommunity => {
            let b = req.body_as::<Community>().ok()?;
            (b.name, b.object_access)
        }
        Op::RemoveCommunity => (req.body_as::<CommunityRef>().ok()?.name, String::new()),
        Op::AddSnmpUser | Op::ChangeSnmpUser => {
            let b = req.body_as::<SetSnmpUser>().ok()?;
            (b.user.name, String::new())
        }
        Op::AddVacmRule | Op::ChangeVacmRule => {
            (req.body_as::<VacmRule>().ok()?.name, String::new())
        }
        Op::RemoveSnmpUser | Op::RemoveVacmRule => {
            (req.body_as::<NameRef>().ok()?.name, String::new())
        }
        Op::StartSnmp | Op::EndSnmp => {
            let b = req.body_as::<SnmpServerRef>().ok()?;
            let t = match b.server {
                SnmpServer::Agent => "*SNMP",
                SnmpServer::TrapManager => "*TRPMGR",
            };
            (t.into(), String::new())
        }
        _ => return None,
    };
    let (_, code) = op.code();
    Some(ExitRequest {
        user: user.to_string(),
        server: SERVER.to_string(),
        op: code,
        name: format!("{op:?}"),
        target,
        detail,
    })
}

/// The change a request asks for; `Ok(None)` for a body that does not
/// decode or a value the command does not have.
fn change_of(
    s: &dyn a::SnmpAdmin,
    user: &str,
    op: Op,
    req: &Envelope,
) -> Result<Option<Change>, AdminError> {
    Ok(match op {
        Op::SetSnmpAttributes => {
            let Ok(b) = req.body_as::<SnmpAttributes>() else {
                return Ok(None);
            };
            let base = s.read(user)?.config.attrs;
            attributes_in(&b, &base).map(|t| Change::Attributes(Box::new(t)))
        }
        Op::AddCommunity | Op::ChangeCommunity => {
            let c = req
                .body_as::<Community>()
                .ok()
                .and_then(|c| community_in(&c));
            c.map(|c| {
                if op == Op::AddCommunity {
                    Change::AddCommunity(c)
                } else {
                    Change::ChangeCommunity(c)
                }
            })
        }
        Op::RemoveCommunity => {
            req.body_as::<CommunityRef>()
                .ok()
                .map(|b| Change::RemoveCommunity {
                    name: b.name,
                    ascii: b.ascii,
                })
        }
        Op::AddSnmpUser | Op::ChangeSnmpUser => {
            let Ok(b) = req.body_as::<SetSnmpUser>() else {
                return Ok(None);
            };
            let auth = secret(b.auth_password.as_ref());
            let privacy = secret(b.privacy_password.as_ref());
            user_in(&b.user).map(|user| {
                if op == Op::AddSnmpUser {
                    Change::AddUser {
                        user,
                        auth,
                        privacy,
                    }
                } else {
                    Change::ChangeUser {
                        user,
                        auth,
                        privacy,
                    }
                }
            })
        }
        Op::RemoveSnmpUser => req
            .body_as::<NameRef>()
            .ok()
            .map(|b| Change::RemoveUser { name: b.name }),
        Op::AddVacmRule | Op::ChangeVacmRule => {
            let Ok(b) = req.body_as::<VacmRule>() else {
                return Ok(None);
            };
            let r = rule_in(&b)?;
            Some(if op == Op::AddVacmRule {
                Change::AddRule(r)
            } else {
                Change::ChangeRule(r)
            })
        }
        Op::RemoveVacmRule => req
            .body_as::<NameRef>()
            .ok()
            .map(|b| Change::RemoveRule { name: b.name }),
        _ => None,
    })
}

/// Ok, with the completion message.
fn done(host: &mut dyn ThreadHost, d: &a::Done) -> Answer {
    let mut ans = Answer::status(Status::Ok);
    ans.message = d.notes.last().map(|n| server_message(host, n, 0));
    ans
}

/// Answer one `Snmp` operation as `user`, on a secondary thread.
pub(crate) fn serve(host: &mut dyn ThreadHost, user: &str, op: Op, req: &Envelope) -> Answer {
    let Some(exit) = exit_request(user, op, req) else {
        return Answer::status(Status::InvalidRequest);
    };
    if let Err(r) = host.exit_allows(EXIT_POINT, EXIT_FORMAT, &exit) {
        return Answer::refused(r);
    }
    let Some(s) = host.snmp() else {
        let m = host.message(NO_MANAGE, &[]);
        return Answer::refused(no_database(m));
    };
    let r: Result<Out, AdminError> = (|| {
        Ok(match op {
            Op::GetSnmpStatus => Out::Answer(Answer::ok(&status_out(&s.read(user)?))),
            Op::GetSnmpAttributes => {
                Out::Answer(Answer::ok(&attributes_out(&s.read(user)?.config.attrs)))
            }
            Op::ListCommunities => Out::Answer(Answer::ok(&Communities {
                communities: s
                    .read(user)?
                    .config
                    .communities
                    .iter()
                    .map(community_out)
                    .collect(),
            })),
            Op::ListSnmpUsers => Out::Answer(Answer::ok(&SnmpUsers {
                users: s.read(user)?.config.users.iter().map(user_out).collect(),
            })),
            Op::ListVacmRules => Out::Answer(Answer::ok(&VacmRules {
                rules: s.read(user)?.config.rules.iter().map(rule_out).collect(),
            })),
            Op::StartSnmp | Op::EndSnmp => match req.body_as::<SnmpServerRef>() {
                Ok(b) if op == Op::StartSnmp => {
                    Out::Done(s.start(user, server_in(b.server), b.forward)?)
                }
                Ok(b) => Out::Done(s.end(user, server_in(b.server))?),
                Err(_) => Out::Answer(Answer::status(Status::InvalidRequest)),
            },
            _ => match change_of(s, user, op, req)? {
                Some(c) => Out::Done(s.change(user, &c)?),
                None => Out::Answer(Answer::status(Status::InvalidRequest)),
            },
        })
    })();
    match r {
        Ok(Out::Answer(a)) => a,
        Ok(Out::Done(d)) => done(host, &d),
        Err(e) => {
            let r = refusal(host, &e);
            Answer::refused(r)
        }
    }
}

/// What an operation gave: a reply, or a change made with its messages.
enum Out {
    Answer(Answer),
    Done(a::Done),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_cross_both_ways() {
        let mut t = Attributes {
            contact: Contact::CntInf,
            ..Attributes::default()
        };
        t.trap_managers.push(at::TrapManager {
            address: "10.0.0.1".into(),
            mask: "255.255.255.255".into(),
            name: "nms".into(),
            ascii: false,
            kind: at::TrapKind::InformV3,
        });
        let back = attributes_in(&attributes_out(&t), &Attributes::default()).unwrap();
        assert_eq!(back, t);
        let mut bad = attributes_out(&t);
        bad.v3 = "*MAYBE".into();
        assert!(attributes_in(&bad, &t).is_none());
    }
}
