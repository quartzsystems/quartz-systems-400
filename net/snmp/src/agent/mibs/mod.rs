// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The agent's own MIB objects (RFC 3411-3415): the engine
//! (SNMP-FRAMEWORK-MIB), the MPD statistics (SNMP-MPD-MIB), the context
//! counters (SNMP-TARGET-MIB), `usmStats` and `usmUserTable`
//! (SNMP-USER-BASED-SM-MIB) and the VACM tables, all read-only.

mod usm;
mod vacm;

use std::sync::Arc;

pub use usm::UsmMib;
pub use vacm::VacmMib;

use super::state::{AgentState, Count};
use crate::mib::host::Snapshot;
use crate::mib::{Capability, Instances, Module, Obj, Syntax};
use crate::value::Value;

/// `snmpEngine` (RFC 3411).
const ENGINE: &[u32] = &[1, 3, 6, 1, 6, 3, 10, 2, 1];
/// `snmpMPDStats` (RFC 3412).
const MPD: &[u32] = &[1, 3, 6, 1, 6, 3, 11, 2, 1];
/// `snmpTargetObjects` (RFC 3413).
const TARGET: &[u32] = &[1, 3, 6, 1, 6, 3, 12, 1];

static ENGINE_OBJS: &[Obj] = &[
    Obj::ro("snmpEngineID", ENGINE, 1, Syntax::OctetString),
    Obj::ro("snmpEngineBoots", ENGINE, 2, Syntax::Integer),
    Obj::ro("snmpEngineTime", ENGINE, 3, Syntax::Integer),
    Obj::ro("snmpEngineMaxMessageSize", ENGINE, 4, Syntax::Integer),
    Obj::ro("snmpUnknownSecurityModels", MPD, 1, Syntax::Counter32),
    Obj::ro("snmpInvalidMsgs", MPD, 2, Syntax::Counter32),
    Obj::ro("snmpUnknownPDUHandlers", MPD, 3, Syntax::Counter32),
    Obj::ro("snmpUnavailableContexts", TARGET, 4, Syntax::Counter32),
    Obj::ro("snmpUnknownContexts", TARGET, 5, Syntax::Counter32),
];

const K_ID: u32 = 1;
const K_BOOTS: u32 = 2;
const K_TIME: u32 = 3;
const K_MAX: u32 = 4;
const K_COUNT: u32 = 10;

const COUNTS: [(u32, &[u32], u32, Count); 5] = [
    (K_COUNT, MPD, 1, Count::UnknownSecurityModels),
    (K_COUNT + 1, MPD, 2, Count::InvalidMsgs),
    (K_COUNT + 2, MPD, 3, Count::UnknownPduHandlers),
    (K_COUNT + 3, TARGET, 4, Count::UnavailableContexts),
    (K_COUNT + 4, TARGET, 5, Count::UnknownContexts),
];

/// The engine scalars and the message processing counters, read live.
pub struct EngineMib {
    state: Arc<AgentState>,
}

impl EngineMib {
    /// The module over the agent's state.
    #[must_use]
    pub fn new(state: Arc<AgentState>) -> Self {
        Self { state }
    }
}

fn int(v: u32) -> Value {
    Value::Integer(i32::try_from(v).unwrap_or(i32::MAX))
}

impl Module for EngineMib {
    fn name(&self) -> &'static str {
        "SNMP-FRAMEWORK-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        ENGINE_OBJS
    }

    fn capability(&self) -> Option<Capability> {
        Some(Capability {
            id: &[1, 3, 6, 1, 6, 3, 10, 3, 1, 1],
            descr: "The SNMP management architecture MIB (RFC 3411)",
        })
    }

    fn fill(&self, _: &Snapshot, out: &mut Instances) {
        out.live(ENGINE, 1, K_ID);
        out.live(ENGINE, 2, K_BOOTS);
        out.live(ENGINE, 3, K_TIME);
        out.live(ENGINE, 4, K_MAX);
        for (k, base, arc, _) in COUNTS {
            out.live(base, arc, k);
        }
    }

    fn live(&self, key: u32) -> Value {
        let e = || self.state.engine();
        match key {
            K_ID => Value::OctetString(e().id),
            K_BOOTS => int(e().boots),
            K_TIME => int(e().time),
            K_MAX => int(self.state.max_message()),
            k => COUNTS
                .iter()
                .find(|c| c.0 == k)
                .map_or(Value::NoSuchInstance, |c| {
                    Value::Counter32(self.state.get(c.3))
                }),
        }
    }
}

/// The capability rows of the MPD module, which has no objects of its
/// own here beyond [`EngineMib`]'s.
pub struct MpdCapability;

impl Module for MpdCapability {
    fn name(&self) -> &'static str {
        "SNMP-MPD-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        &[]
    }

    fn capability(&self) -> Option<Capability> {
        Some(Capability {
            id: &[1, 3, 6, 1, 6, 3, 11, 3, 1, 1],
            descr: "The message processing and dispatching MIB (RFC 3412)",
        })
    }

    fn fill(&self, _: &Snapshot, _: &mut Instances) {}
}

/// The agent's own modules over `state`.
#[must_use]
pub fn modules(state: &Arc<AgentState>) -> Vec<Box<dyn Module>> {
    vec![
        Box::new(EngineMib::new(Arc::clone(state))),
        Box::new(MpdCapability),
        Box::new(UsmMib::new(Arc::clone(state))),
        Box::new(VacmMib::new(Arc::clone(state))),
    ]
}

/// The `sysORTable` rows of the agent's own modules.
#[must_use]
pub fn capabilities() -> Vec<Capability> {
    let state = Arc::new(AgentState::new(
        Arc::new(crate::mib::modules::snmp::AgentStats::stopped(0)),
        crate::engine::Engine::new(crate::engine::EngineId::qs400("X"), 1),
    ));
    modules(&state)
        .iter()
        .filter_map(|m| m.capability())
        .collect()
}
