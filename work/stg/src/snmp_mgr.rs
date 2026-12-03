// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The SNMP manager API's questions over the link (request 1586,
//! docs/SNMP.md §14): the versions `CHGSNMPA ALWSNMPV3` allows, and an
//! SNMP user's keys localized to the engine of the agent a program
//! speaks to. A key made from a password stays in the service; only
//! its localized form, good for that one engine, comes back.

use ipc::{wire_enum, wire_struct};

/// What a job asks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnmpMgrAsk {
    /// The user, case kept; `None` asks only for the attributes.
    pub user: Option<String>,
    /// The agent's engine ID the keys are for.
    pub engine_id: Vec<u8>,
}

wire_struct!(SnmpMgrAsk { user, engine_id });

/// A user's localized keys and protocols.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnmpMgrKeys {
    /// `AUTPCL`'s keyword (`*NONE` without authentication).
    pub auth: String,
    /// `PVYPCL`'s keyword (`*NONE` without privacy).
    pub privacy: String,
    /// The authentication key; empty without authentication.
    pub auth_key: Vec<u8>,
    /// The privacy key; empty without privacy.
    pub privacy_key: Vec<u8>,
}

wire_struct!(SnmpMgrKeys {
    auth,
    privacy,
    auth_key,
    privacy_key,
});

/// What is known of the user asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SnmpMgrUser {
    /// No user was asked about.
    NotAsked,
    /// No such SNMP user.
    Unknown,
    /// Its keys were given localized to this system's engine.
    Localized,
    /// Its keys cannot be made here (the reason).
    Unavailable {
        /// Why.
        reason: String,
    },
    /// Its keys.
    Keys {
        /// The keys.
        keys: SnmpMgrKeys,
    },
}

wire_enum!(SnmpMgrUser {
    0 => NotAsked,
    1 => Unknown,
    2 => Localized,
    3 => Unavailable { reason },
    4 => Keys { keys },
});

/// The answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnmpMgrReply {
    /// `ALWSNMPV3`'s keyword.
    pub allow_v3: String,
    /// The user.
    pub user: SnmpMgrUser,
}

wire_struct!(SnmpMgrReply { allow_v3, user });
