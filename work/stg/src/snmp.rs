// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SNMP over the link (docs/SNMP.md section 3.5): the configuration the
//! agent runs with (`snmp_config`, 1580), the engine's boots
//! (`snmp_boots`, 1582), the log, operator messages and message traps
//! (`snmp_log`, 1583) and a kept `SET` (`snmp_keep`, 1586), to jobs
//! `QTMSNMP` and `QTMSNMPTRP` running as `QTCP`. 1581 is reserved
//! (`snmp_change`); 1585 `snmp_admin` is [`crate::snmpadmin`].

use ipc::{wire_enum, wire_struct};

/// What the agent asks: the configuration, or only whether it changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SnmpConfigAsk {
    /// The change counter of the configuration the agent holds; `None`
    /// asks for the configuration whatever it is.
    pub since: Option<u64>,
}

wire_struct!(SnmpConfigAsk { since });

/// One SNMP v3 user's keys, localized to the engine ID in effect.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnmpUserKeys {
    /// The user's name, case kept.
    pub user: String,
    /// The authentication key; empty without authentication.
    pub auth: Vec<u8>,
    /// The privacy key; empty without privacy.
    pub privacy: Vec<u8>,
    /// The authentication key before localization (`Ku`), for an
    /// inform's receiver or a trap's sender; empty for keys given
    /// localized (`KEYTYPE(*LOCALIZED)`).
    pub master_auth: Vec<u8>,
    /// The privacy key before localization; as `master_auth`.
    pub master_privacy: Vec<u8>,
}

wire_struct!(SnmpUserKeys {
    user,
    auth,
    privacy,
    master_auth,
    master_privacy,
});

/// The configuration the agent runs with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnmpAgentConfig {
    /// The change counter: ask again with it in [`SnmpConfigAsk::since`].
    pub change: u64,
    /// `QUSRSYS/QATOSCFG`'s records (`snmp::config::record`, `snmpcfg`
    /// version 1), every user's sealed keys left out.
    pub records: Vec<Vec<u8>>,
    /// The engine ID in effect: `SNMPENGID`'s, or the one the system
    /// makes for `*SYSGEN`.
    pub engine_id: Vec<u8>,
    /// The users' keys, localized to `engine_id`. A user whose keys are
    /// localized to another engine ID is not here: it is refused until
    /// its keys are given again.
    pub keys: Vec<SnmpUserKeys>,
}

wire_struct!(SnmpAgentConfig {
    change,
    records,
    engine_id,
    keys,
});

/// The answer to [`SnmpConfigAsk`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SnmpConfigReply {
    /// The counter asked about is the current one.
    Unchanged,
    /// The configuration.
    Config {
        /// What the agent runs with.
        config: SnmpAgentConfig,
    },
}

wire_enum!(SnmpConfigReply {
    0 => Unchanged,
    1 => Config { config },
});

/// One SNMP log entry (journal `QUSRSYS/QSNMP`, `QATOSLOG`'s layout).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnmpLogEntry {
    /// `G` get, `S` set, `T` trap sent, `R` trap received, `A` failed
    /// authentication.
    pub kind: char,
    /// The community (v1, v2c).
    pub community: String,
    /// The peer's address, as text.
    pub address: String,
    /// The response's `error-status`.
    pub error_status: i32,
    /// The response's `error-index`.
    pub error_index: i32,
    /// A v1 trap's generic trap; -1 without.
    pub generic: i32,
    /// A v1 trap's specific trap; -1 without.
    pub specific: i32,
    /// The first object named, or the trap's OID, dotted.
    pub object: String,
    /// The v3 user.
    pub user: String,
    /// The v3 level: `NONE`, `AUTH`, `PRIV`.
    pub level: String,
    /// Why authentication failed, in four characters.
    pub msg_error: String,
    /// The engine named (v3).
    pub engine_id: Vec<u8>,
}

wire_struct!(SnmpLogEntry {
    kind,
    community,
    address,
    error_status,
    error_index,
    generic,
    specific,
    object,
    user,
    level,
    msg_error,
    engine_id,
});

/// An operator message whose ID `msgtrap.conf` names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnmpOperatorMsg {
    /// The message ID.
    pub id: String,
    /// Its severity.
    pub severity: i32,
    /// Its first-level text.
    pub text: String,
}

wire_struct!(SnmpOperatorMsg { id, severity, text });

/// What `snmp_log` does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SnmpLogOp {
    /// Journal an entry (the journal is made at the first).
    Entry {
        /// The entry.
        entry: SnmpLogEntry,
    },
    /// Send message `msgid` (`TCP4015`, `TCP4016`, `TCP4018`) to
    /// `QSYSOPR` with `values` as its data.
    Operator {
        /// The message ID.
        msgid: String,
        /// Its substitution values, in order.
        values: Vec<String>,
    },
    /// The operator messages `msgtrap.conf` names, sent after mark
    /// `after` (0: from the oldest kept).
    Messages {
        /// The mark of the last message taken.
        after: u64,
    },
}

wire_enum!(SnmpLogOp {
    0 => Entry { entry },
    1 => Operator { msgid, values },
    2 => Messages { after },
});

/// What `snmp_log` answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SnmpLogReply {
    /// Done.
    Done,
    /// The messages after the mark asked about, and the mark to ask
    /// with next.
    Messages {
        /// The mark of the last message here.
        next: u64,
        /// The messages, oldest first.
        messages: Vec<SnmpOperatorMsg>,
    },
}

wire_enum!(SnmpLogReply {
    0 => Done,
    1 => Messages { next, messages },
});
