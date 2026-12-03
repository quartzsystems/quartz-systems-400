// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SNMP-USER-BASED-SM-MIB (RFC 3414): `usmStats` read live and
//! `usmUserTable` from the configuration. Users are made with
//! `ADDUSRSNMP`, so the table is read-only: a `SET` answers
//! `notWritable`, and the key-change columns read empty, as the RFC says.

use std::sync::Arc;

use crate::agent::state::{AgentState, Count};
use crate::mib::host::Snapshot;
use crate::mib::index::Index;
use crate::mib::{Capability, Instances, Module, Obj, Syntax};
use crate::oid::Oid;
use crate::usm::UsmError;
use crate::value::Value;

const STATS: &[u32] = &[1, 3, 6, 1, 6, 3, 15, 1, 1];
const USER: &[u32] = &[1, 3, 6, 1, 6, 3, 15, 1, 2];
const ENTRY: &[u32] = &[1, 3, 6, 1, 6, 3, 15, 1, 2, 2, 1];

/// `usmNoAuthProtocol`.
const NO_AUTH: &[u32] = &[1, 3, 6, 1, 6, 3, 10, 1, 1, 1];
/// `usmNoPrivProtocol`.
const NO_PRIV: &[u32] = &[1, 3, 6, 1, 6, 3, 10, 1, 2, 1];

static OBJS: &[Obj] = &[
    Obj::ro("usmStatsUnsupportedSecLevels", STATS, 1, Syntax::Counter32),
    Obj::ro("usmStatsNotInTimeWindows", STATS, 2, Syntax::Counter32),
    Obj::ro("usmStatsUnknownUserNames", STATS, 3, Syntax::Counter32),
    Obj::ro("usmStatsUnknownEngineIDs", STATS, 4, Syntax::Counter32),
    Obj::ro("usmStatsWrongDigests", STATS, 5, Syntax::Counter32),
    Obj::ro("usmStatsDecryptionErrors", STATS, 6, Syntax::Counter32),
    // TestAndIncr in RFC 3414; nothing here sets users.
    Obj::ro("usmUserSpinLock", USER, 1, Syntax::Integer),
    Obj::index("usmUserEngineID", ENTRY, 1, Syntax::OctetString),
    Obj::index("usmUserName", ENTRY, 2, Syntax::OctetString),
    Obj::ro("usmUserSecurityName", ENTRY, 3, Syntax::OctetString),
    Obj::ro("usmUserCloneFrom", ENTRY, 4, Syntax::ObjectId),
    Obj::ro("usmUserAuthProtocol", ENTRY, 5, Syntax::ObjectId),
    Obj::ro("usmUserAuthKeyChange", ENTRY, 6, Syntax::OctetString),
    Obj::ro("usmUserOwnAuthKeyChange", ENTRY, 7, Syntax::OctetString),
    Obj::ro("usmUserPrivProtocol", ENTRY, 8, Syntax::ObjectId),
    Obj::ro("usmUserPrivKeyChange", ENTRY, 9, Syntax::OctetString),
    Obj::ro("usmUserOwnPrivKeyChange", ENTRY, 10, Syntax::OctetString),
    Obj::ro("usmUserPublic", ENTRY, 11, Syntax::OctetString),
    Obj::ro("usmUserStorageType", ENTRY, 12, Syntax::Integer),
    Obj::ro("usmUserStatus", ENTRY, 13, Syntax::Integer),
];

const ERRORS: [UsmError; 6] = [
    UsmError::UnsupportedSecLevel,
    UsmError::NotInTimeWindow,
    UsmError::UnknownUserName,
    UsmError::UnknownEngineId,
    UsmError::WrongDigest,
    UsmError::DecryptionError,
];

/// `usmStats` and `usmUserTable`.
pub struct UsmMib {
    state: Arc<AgentState>,
}

impl UsmMib {
    /// The module over the agent's state.
    #[must_use]
    pub fn new(state: Arc<AgentState>) -> Self {
        Self { state }
    }
}

impl Module for UsmMib {
    fn name(&self) -> &'static str {
        "SNMP-USER-BASED-SM-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn capability(&self) -> Option<Capability> {
        Some(Capability {
            id: &[1, 3, 6, 1, 6, 3, 15, 2, 1, 1],
            descr: "The user-based security model MIB (RFC 3414)",
        })
    }

    fn fill(&self, _: &Snapshot, out: &mut Instances) {
        for (arc, _) in (1u32..).zip(ERRORS) {
            out.live(STATS, arc, arc);
        }
        out.scalar(USER, 1, Value::Integer(0));
        let engine = self.state.engine().id;
        for u in self.state.published().users {
            let idx = Index::new().octets(&engine).octets(&u.name);
            let auth = u
                .auth
                .as_ref()
                .map_or_else(|| Oid::from_slice(NO_AUTH), |a| a.protocol.oid());
            let privacy = u
                .privacy
                .as_ref()
                .map_or_else(|| Oid::from_slice(NO_PRIV), |p| p.protocol.oid());
            out.row(ENTRY, idx.arcs())
                .col(3, Value::OctetString(u.name.clone()))
                .col(4, Value::ObjectId(Oid::from_slice(&[0, 0])))
                .col(5, Value::ObjectId(auth))
                .col(6, Value::OctetString(Vec::new()))
                .col(7, Value::OctetString(Vec::new()))
                .col(8, Value::ObjectId(privacy))
                .col(9, Value::OctetString(Vec::new()))
                .col(10, Value::OctetString(Vec::new()))
                .col(11, Value::OctetString(Vec::new()))
                // nonVolatile(3), active(1).
                .col(12, Value::Integer(3))
                .col(13, Value::Integer(1));
        }
    }

    fn live(&self, key: u32) -> Value {
        usize::try_from(key)
            .ok()
            .and_then(|k| ERRORS.get(k.wrapping_sub(1)))
            .map_or(Value::NoSuchInstance, |e| {
                Value::Counter32(self.state.get(Count::Usm(*e)))
            })
    }
}
