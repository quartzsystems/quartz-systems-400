// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! What the agent shares with its own MIB modules: the counters of the
//! MPD, target and USM MIBs, the engine, and the tables the USM and VACM
//! modules show. The `snmp` group's counters are in `AgentStats`.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, RwLock};

use crate::engine::Engine;
use crate::mib::modules::snmp::AgentStats;
use crate::usm::{EngineState, UsmError, UsmUser};
use crate::vacm::Vacm;

/// A counter of RFC 3411-3414 the agent moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    /// `snmpUnknownSecurityModels`.
    UnknownSecurityModels,
    /// `snmpInvalidMsgs`.
    InvalidMsgs,
    /// `snmpUnknownPDUHandlers`.
    UnknownPduHandlers,
    /// `snmpUnavailableContexts`.
    UnavailableContexts,
    /// `snmpUnknownContexts`.
    UnknownContexts,
    /// One of `usmStats`.
    Usm(UsmError),
}

impl Count {
    fn slot(self) -> usize {
        match self {
            Self::UnknownSecurityModels => 0,
            Self::InvalidMsgs => 1,
            Self::UnknownPduHandlers => 2,
            Self::UnavailableContexts => 3,
            Self::UnknownContexts => 4,
            Self::Usm(e) => {
                5 + match e {
                    UsmError::UnsupportedSecLevel => 0,
                    UsmError::NotInTimeWindow => 1,
                    UsmError::UnknownUserName => 2,
                    UsmError::UnknownEngineId => 3,
                    UsmError::WrongDigest => 4,
                    UsmError::DecryptionError => 5,
                }
            }
        }
    }
}

/// The tables the USM and VACM modules show, as the configuration made
/// them.
#[derive(Clone, Debug, Default)]
pub struct Published {
    /// The v3 users.
    pub users: Vec<UsmUser>,
    /// The VACM tables.
    pub vacm: Vacm,
}

/// The agent's state its modules read.
#[derive(Debug)]
pub struct AgentState {
    /// The `snmp` group's counters and `sysUpTime`.
    pub stats: Arc<AgentStats>,
    counts: [AtomicU32; 11],
    engine: RwLock<Engine>,
    max_message: AtomicU32,
    published: RwLock<Published>,
}

impl AgentState {
    /// A state over `stats` for `engine`.
    #[must_use]
    pub fn new(stats: Arc<AgentStats>, engine: Engine) -> Self {
        Self {
            stats,
            counts: std::array::from_fn(|_| AtomicU32::new(0)),
            engine: RwLock::new(engine),
            max_message: AtomicU32::new(u32::try_from(crate::msg::MAX_MESSAGE).unwrap_or(0)),
            published: RwLock::new(Published::default()),
        }
    }

    /// Count one; the value after.
    pub fn bump(&self, c: Count) -> u32 {
        self.counts[c.slot()]
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1)
    }

    /// A counter's value.
    #[must_use]
    pub fn get(&self, c: Count) -> u32 {
        self.counts[c.slot()].load(Ordering::Relaxed)
    }

    /// The engine's ID, boots and time now.
    #[must_use]
    pub fn engine(&self) -> EngineState {
        self.engine.read().map(|e| e.state()).unwrap_or_default()
    }

    /// A new engine (a new ID or boots count).
    pub fn set_engine(&self, e: Engine) {
        if let Ok(mut g) = self.engine.write() {
            *g = e;
        }
    }

    /// `snmpEngineMaxMessageSize`.
    #[must_use]
    pub fn max_message(&self) -> u32 {
        self.max_message.load(Ordering::Relaxed)
    }

    /// Set `snmpEngineMaxMessageSize`.
    pub fn set_max_message(&self, n: usize) {
        self.max_message
            .store(u32::try_from(n).unwrap_or(u32::MAX), Ordering::Relaxed);
    }

    /// The tables the USM and VACM modules show.
    #[must_use]
    pub fn published(&self) -> Published {
        self.published.read().map(|p| p.clone()).unwrap_or_default()
    }

    /// Publish new tables.
    pub fn publish(&self, p: Published) {
        if let Ok(mut g) = self.published.write() {
            *g = p;
        }
    }
}
