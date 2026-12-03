// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The SNMP administration interface (docs/SNMP.md section 8): what
//! Navigator's SNMP pages and QAP's `Snmp` service read and change. The
//! storage service answers it (request 1585 `snmp_admin`): a change is
//! the configuration command itself ([`Change::command`]), run with the
//! command's checks, messages and authority; a read gives the
//! configuration with no key and the agent's jobs.
//!
//! - [`command`]: a change as its CL command.
//! - [`mem`]: an interface over a configuration in memory, for tests
//!   and Navigator's fixture.

pub mod command;
pub mod mem;
#[cfg(feature = "wire")]
mod wire;

pub use command::{Command, Verb};
pub use mem::MemAdmin;

use crate::config::user::Secret;
use crate::config::{Community, Config, Rule, User};

/// The kind of a refusal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ErrorKind {
    /// The profile lacks the special authority (`CPF222E`).
    NotAuthorized,
    /// No such community, user or rule.
    NotFound,
    /// It exists already.
    Exists,
    /// A value is not valid.
    Invalid,
    /// The job is not in the state asked of it.
    Unavailable,
    /// Anything else.
    #[default]
    Failed,
}

/// A message: its ID, substitution data and first-level text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Note {
    /// `TCP4051`, `CPF222E`.
    pub msgid: String,
    /// The substitution data, laid out as the message declares it.
    pub data: Vec<u8>,
    /// The text, the data substituted.
    pub text: String,
}

impl Note {
    /// `msgid` with `text` and no data.
    #[must_use]
    pub fn new(msgid: &str, text: &str) -> Self {
        Self {
            msgid: msgid.into(),
            data: Vec::new(),
            text: text.into(),
        }
    }
}

/// A refusal, as the message the command sends for it (the diagnostic
/// that says why, when the command's escape only says that it failed).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdminError {
    /// What kind.
    pub kind: ErrorKind,
    /// The message.
    pub note: Note,
}

impl AdminError {
    /// A refusal of `kind` with `msgid` and `text`.
    #[must_use]
    pub fn new(kind: ErrorKind, msgid: &str, text: &str) -> Self {
        Self {
            kind,
            note: Note::new(msgid, text),
        }
    }

    /// The kind of refusal message `msgid` stands for.
    #[must_use]
    pub fn kind_of(msgid: &str) -> ErrorKind {
        match msgid {
            "CPF222E" | "CPF2189" => ErrorKind::NotAuthorized,
            "TCP4009" | "TCP4023" => ErrorKind::NotFound,
            "TCP4008" | "TCP402C" => ErrorKind::Exists,
            "TCP400B" | "TCP400C" | "TCP1A08" | "TCP1A09" => ErrorKind::Unavailable,
            "TCP4001" => ErrorKind::Failed,
            id if id.starts_with("TCP40") => ErrorKind::Invalid,
            _ => ErrorKind::Failed,
        }
    }
}

impl std::fmt::Display for AdminError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.note.msgid, self.note.text)
    }
}

impl std::error::Error for AdminError {}

/// An answer of the interface.
pub type Result<T> = std::result::Result<T, AdminError>;

/// What a change did: its completion message, then any information
/// (`TCP401D`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Done {
    /// The messages, the completion first.
    pub notes: Vec<Note>,
}

/// A job of the agent's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnmpJob {
    /// `QTMSNMP`, `QSNMPSA` or `QTMSNMPTRP`.
    pub name: String,
    /// `number/user/name`.
    pub job: String,
    /// When it started, seconds since 1970.
    pub since: u64,
    /// It was asked to end.
    pub ending: bool,
}

/// The agent's jobs and the engine in effect.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// The active jobs of the agent, the subagent and the trap manager.
    pub jobs: Vec<SnmpJob>,
    /// The engine ID in effect (`SNMPENGID`, or the system's for
    /// `*SYSGEN`).
    pub engine_id: Vec<u8>,
}

impl Status {
    /// Job `name`, when it is active.
    #[must_use]
    pub fn job(&self, name: &str) -> Option<&SnmpJob> {
        self.jobs.iter().find(|j| j.name.eq_ignore_ascii_case(name))
    }

    /// Whether the agent runs (`QTMSNMP` or `QSNMPSA` active).
    #[must_use]
    pub fn agent_active(&self) -> bool {
        self.job(AGENT_JOB).is_some() || self.job(SUBAGENT_JOB).is_some()
    }

    /// Whether the trap manager runs.
    #[must_use]
    pub fn trap_manager_active(&self) -> bool {
        self.job(TRAP_JOB).is_some()
    }
}

/// The agent's job.
pub const AGENT_JOB: &str = "QTMSNMP";
/// The subagent's job.
pub const SUBAGENT_JOB: &str = "QSNMPSA";
/// The trap manager's job.
pub const TRAP_JOB: &str = "QTMSNMPTRP";

/// The configuration and the jobs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// The configuration, every user's keys left out.
    pub config: Config,
    /// The jobs and the engine.
    pub status: Status,
}

/// What a start or an end acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Server {
    /// `*SNMP`: the agent and its subagent (`STRTCPSVR`, `ENDTCPSVR`;
    /// the end takes the trap manager too, as `ENDTCPSVR` does).
    Agent,
    /// The trap manager (`STRTRPMGR`, `ENDTRPMGR`).
    TrapManager,
}

/// One change, each a configuration command. An item is given whole,
/// as it is to be; the keys of a user are given only when they change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// `CHGSNMPA` with every attribute but the engine's boots, which the
    /// agent counts.
    Attributes(Box<crate::config::Attributes>),
    /// `ADDCOMSNMP`.
    AddCommunity(Community),
    /// `CHGCOMSNMP`.
    ChangeCommunity(Community),
    /// `RMVCOMSNMP`.
    RemoveCommunity {
        /// The name.
        name: String,
        /// Its translation.
        ascii: bool,
    },
    /// `ADDUSRSNMP`.
    AddUser {
        /// The user.
        user: User,
        /// `AUTPWD`.
        auth: Secret,
        /// `PVYPWD`.
        privacy: Secret,
    },
    /// `CHGUSRSNMP`; an absent secret is `*SAME`.
    ChangeUser {
        /// The user.
        user: User,
        /// `AUTPWD`.
        auth: Secret,
        /// `PVYPWD`.
        privacy: Secret,
    },
    /// `RMVUSRSNMP`.
    RemoveUser {
        /// The name.
        name: String,
    },
    /// `ADDVACSNMP`.
    AddRule(Rule),
    /// `CHGVACSNMP`.
    ChangeRule(Rule),
    /// `RMVVACSNMP`.
    RemoveRule {
        /// The name.
        name: String,
    },
}

/// The SNMP administration. `user` is the profile the caller acts as;
/// the implementation checks its authority (`*IOSYSCFG`, as the
/// commands; `CPF222E` without it) and words each refusal as the
/// command does.
pub trait SnmpAdmin {
    /// The configuration, no keys in it, and the jobs.
    ///
    /// # Errors
    /// `CPF222E`; `TCP4001` when the configuration cannot be read.
    fn read(&self, user: &str) -> Result<View>;
    /// Make `change`.
    ///
    /// # Errors
    /// The command's refusal.
    fn change(&self, user: &str, change: &Change) -> Result<Done>;
    /// Start `server`; `forward` is the trap manager's `FWDTRP`.
    ///
    /// # Errors
    /// `CPF222E`; `TCP400B` or `TCP1A08` when it runs already.
    fn start(&self, user: &str, server: Server, forward: bool) -> Result<Done>;
    /// End `server`.
    ///
    /// # Errors
    /// `CPF222E`; `TCP400C` or `TCP1A09` when it does not run.
    fn end(&self, user: &str, server: Server) -> Result<Done>;
}
