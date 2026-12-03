// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SNMP over the link (docs/SNMP.md section 3.5): the configuration the
//! agent runs with (`snmp_config`, 1580) and the engine's boots
//! (`snmp_boots`, 1582), both only to job `QTMSNMP` running as `QTCP`.
//! 1581 and 1583 to 1585 are reserved (`snmp_change`, `snmp_log`,
//! `snmp_host`, `snmp_admin`).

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
}

wire_struct!(SnmpUserKeys {
    user,
    auth,
    privacy,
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
