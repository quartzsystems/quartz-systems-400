// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `Snmp` (version 14, draft): the SNMP agent's attributes, communities,
//! `SNMPv3` users, VACM rules and trap managers, and the agent's and trap
//! manager's jobs, each change as the command a program would run does
//! it (`CHGSNMPA`, `ADDCOMSNMP`, `CHGCOMSNMP`, `RMVCOMSNMP`,
//! `ADDUSRSNMP`, `CHGUSRSNMP`, `RMVUSRSNMP`, `ADDVACSNMP`, `CHGVACSNMP`,
//! `RMVVACSNMP`, `STRTCPSVR SERVER(*SNMP)`, `ENDTCPSVR SERVER(*SNMP)`,
//! `STRTRPMGR`, `ENDTRPMGR`) (docs/QAP.md, "Service 15 `Snmp`"). Values
//! the commands give as special values travel as those values
//! (`*READ`, `*SNMPATR`, `*HMACSHA`); keys never travel.

use ipc::{wire_enum, wire_struct};

use crate::secret::Secret;
use crate::types::JobId;

/// One of the agent's jobs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnmpJob {
    /// The job.
    pub job: JobId,
    /// When it started, milliseconds since 1970.
    pub since: i64,
    /// Ending.
    pub ending: bool,
}

wire_struct!(SnmpJob { job, since, ending });

/// `GetSnmpStatus`'s reply.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnmpStatus {
    /// The agent's jobs (`QTMSNMP`, `QSNMPSA`, `QTMSNMPTRP`).
    pub jobs: Vec<SnmpJob>,
    /// The engine ID in use.
    pub engine_id: Vec<u8>,
    /// The engine's boots.
    pub engine_boots: u32,
    /// The agent is active.
    pub agent_active: bool,
    /// The trap manager is active.
    pub trap_manager_active: bool,
}

wire_struct!(SnmpStatus {
    jobs,
    engine_id,
    engine_boots,
    agent_active,
    trap_manager_active
});

/// A manager the agent sends traps to (`TRPMGR`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrapManager {
    /// Its address.
    pub address: String,
    /// The mask.
    pub mask: String,
    /// The community, or the `SNMPv3` user.
    pub name: String,
    /// The community is translated to ASCII.
    pub ascii: bool,
    /// `*TRAPV1`, `*TRAPV3` or `*INFORMV3`.
    pub kind: String,
}

wire_struct!(TrapManager {
    address,
    mask,
    name,
    ascii,
    kind
});

/// The agent's attributes (`CHGSNMPA`); the block sizes and the
/// additional information are not carried and keep their values.
#[allow(clippy::struct_excessive_bools)] // one per yes-or-no parameter
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnmpAttributes {
    /// `SYSD`: text, `*SYSGEN` or `*NONE`.
    pub description: String,
    /// `SYSCONTACT`: text, `*CNTINF` or `*NONE`.
    pub contact: String,
    /// `SYSLOC`: text, `*CNTINF` or `*NONE`.
    pub location: String,
    /// `SNDAUTTRP`.
    pub auth_traps: bool,
    /// `AUTOSTART`.
    pub autostart: bool,
    /// `OBJACC`: `*READ`, `*WRITE` or `*NONE`.
    pub object_access: String,
    /// `LOGSET`.
    pub log_set: bool,
    /// `LOGGET`.
    pub log_get: bool,
    /// `LOGTRP`.
    pub log_traps: bool,
    /// `ALWSNMPV3`: `*NO`, `*YES`, `*V3ONLY` or `*V3AGENT`.
    pub v3: String,
    /// `DFTTIMEOUT`, seconds.
    pub default_timeout: u16,
    /// `MAXTIMEOUT`, seconds.
    pub max_timeout: u16,
    /// `STCTIMITV`, seconds.
    pub stats_interval: u16,
    /// `SNMPENGID`; `None` is `*SYSGEN`.
    pub engine_id: Option<Vec<u8>>,
    /// `TRPMGR`; empty is `*NONE`.
    pub trap_managers: Vec<TrapManager>,
    /// `LCLTRPMGR`: start it with the agent.
    pub local_start: bool,
    /// `LCLTRPMGR`: forward the traps it receives.
    pub local_forward: bool,
    /// `LCLTRPMGR`: its `SNMPv3` user.
    pub local_user: Option<String>,
    /// `LCLTRPMGR`: its inform address.
    pub local_inform_address: Option<String>,
}

wire_struct!(SnmpAttributes {
    description,
    contact,
    location,
    auth_traps,
    autostart,
    object_access,
    log_set,
    log_get,
    log_traps,
    v3,
    default_timeout,
    max_timeout,
    stats_interval,
    engine_id,
    trap_managers,
    local_start,
    local_forward,
    local_user,
    local_inform_address
});

/// A manager address and mask of a community (`INTNETADR`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Manager {
    /// The address.
    pub address: String,
    /// The mask.
    pub mask: String,
}

wire_struct!(Manager { address, mask });

/// A community.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Community {
    /// The name, as typed.
    pub name: String,
    /// Translated to ASCII (with the name, the key).
    pub ascii: bool,
    /// The managers it answers; empty is `*ANY`.
    pub managers: Vec<Manager>,
    /// `OBJACC`: `*SNMPATR`, `*READ`, `*WRITE` or `*NONE`.
    pub object_access: String,
    /// `LOGSET`: `*SNMPATR`, `*YES` or `*NO`.
    pub log_set: String,
    /// `LOGGET`: `*SNMPATR`, `*YES` or `*NO`.
    pub log_get: String,
}

wire_struct!(Community {
    name,
    ascii,
    managers,
    object_access,
    log_set,
    log_get
});

/// `ListCommunities`' reply.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Communities {
    /// Every community.
    pub communities: Vec<Community>,
}

wire_struct!(Communities { communities });

/// `RemoveCommunity`'s body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommunityRef {
    /// The name.
    pub name: String,
    /// Its translation.
    pub ascii: bool,
}

wire_struct!(CommunityRef { name, ascii });

/// An `SNMPv3` user, without its keys.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnmpUser {
    /// The name.
    pub name: String,
    /// `AUTPCL`: `*NONE`, `*HMACMD5`, `*HMACSHA`, `*HMACSHA256`, ...
    pub auth_protocol: String,
    /// `PVYPCL`: `*NONE`, `*CBCDES` or `*CFBAES`.
    pub privacy_protocol: String,
    /// `STGTYPE`: `*NONVOLATILE`, `*PERMANENT` or `*READONLY`.
    pub storage: String,
    /// `LOGSET`: `*SNMPATR`, `*YES` or `*NO`.
    pub log_set: String,
    /// `LOGGET`: `*SNMPATR`, `*YES` or `*NO`.
    pub log_get: String,
    /// It has an authentication key.
    pub has_auth_key: bool,
    /// It has a privacy key.
    pub has_privacy_key: bool,
}

wire_struct!(SnmpUser {
    name,
    auth_protocol,
    privacy_protocol,
    storage,
    log_set,
    log_get,
    has_auth_key,
    has_privacy_key
});

/// `ListSnmpUsers`' reply.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnmpUsers {
    /// Every user.
    pub users: Vec<SnmpUser>,
}

wire_struct!(SnmpUsers { users });

/// `AddSnmpUser`'s and `ChangeSnmpUser`'s body; the `has_*` fields are
/// not read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SetSnmpUser {
    /// The user as it is to be.
    pub user: SnmpUser,
    /// `AUTPWD`; `None` keeps the key (`*SAME`) or gives none.
    pub auth_password: Option<Secret>,
    /// `PVYPWD`; as `auth_password`.
    pub privacy_password: Option<Secret>,
}

wire_struct!(SetSnmpUser {
    user,
    auth_password,
    privacy_password
});

/// A user's, or a rule's, name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NameRef {
    /// The name.
    pub name: String,
}

wire_struct!(NameRef { name });

/// A VACM rule.
#[allow(clippy::struct_excessive_bools)] // the views are flags
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VacmRule {
    /// The name.
    pub name: String,
    /// Excludes rather than includes.
    pub exclude: bool,
    /// In the read view.
    pub read: bool,
    /// In the write view.
    pub write: bool,
    /// In the notify view.
    pub notify: bool,
    /// Object identifiers, dotted, or `*SYSTEM`, `*TCP` ...; empty is
    /// `*ALL`.
    pub objects: Vec<String>,
    /// The users; empty is `*ALL`.
    pub users: Vec<String>,
}

wire_struct!(VacmRule {
    name,
    exclude,
    read,
    write,
    notify,
    objects,
    users
});

/// `ListVacmRules`' reply.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VacmRules {
    /// Every rule.
    pub rules: Vec<VacmRule>,
}

wire_struct!(VacmRules { rules });

/// Which server.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SnmpServer {
    /// The agent (`*SNMP`).
    #[default]
    Agent,
    /// The trap manager.
    TrapManager,
}

wire_enum!(SnmpServer {
    0 => Agent,
    1 => TrapManager,
});

/// `StartSnmp`'s and `EndSnmp`'s body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnmpServerRef {
    /// Which.
    pub server: SnmpServer,
    /// The trap manager's `FWDTRP`, at a start.
    pub forward: bool,
}

wire_struct!(SnmpServerRef { server, forward });

#[cfg(test)]
mod tests {
    use ipc::Wire as _;

    use super::*;

    #[test]
    fn bodies_cross() {
        let b = SetSnmpUser {
            user: SnmpUser {
                name: "nms".into(),
                auth_protocol: "*HMACSHA".into(),
                ..SnmpUser::default()
            },
            auth_password: Some(Secret::new("pw")),
            privacy_password: None,
        };
        let mut v = Vec::new();
        b.put(&mut v);
        assert_eq!(SetSnmpUser::get(&mut ipc::Dec::new(&v)).unwrap(), b);
        assert!(!format!("{b:?}").contains("pw\""));
    }
}
