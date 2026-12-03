// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The local trap manager's receiver (docs/SNMP.md §6.4), without the
//! socket: v1 and v2c traps under any community, v2c informs answered,
//! v3 traps and informs as `LCLTRPMGR`'s user. A v3 trap's sender is
//! authoritative, so the user's keys before localization are localized
//! to each sender's engine; an inform names this engine, which answers
//! discovery and the inform as the agent answers a request.

pub mod udp;

use std::collections::HashMap;
use std::net::SocketAddr;

use crate::agent::config::MasterKeys;
use crate::agent::trap::Received;
use crate::engine::Engine;
use crate::msg::{CommunityMessage, MAX_MESSAGE, Message, Version};
use crate::pdu::{AnyPdu, Pdu, PduType};
use crate::usm::{
    InError, Role, Salt, SecurityLevel, TimeCache, UsmError, UsmParams, UsmUser, process_incoming,
};

/// A trap or inform taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Got {
    /// Where it came from.
    pub from: SocketAddr,
    /// The message's version.
    pub version: Version,
    /// The community (v1, v2c) or user (v3).
    pub principal: Vec<u8>,
    /// The v3 level; `None` for a community.
    pub level: Option<SecurityLevel>,
    /// An inform (answered).
    pub inform: bool,
    /// What it carried.
    pub trap: Received,
}

/// What became of one datagram.
#[derive(Clone, Debug, Default)]
pub struct Handled {
    /// The trap or inform, when one was taken.
    pub got: Option<Got>,
    /// What goes back: an inform's response or a v3 Report.
    pub answer: Option<Vec<u8>>,
    /// Why it was not taken.
    pub refused: Option<String>,
}

impl Handled {
    fn refused(why: impl Into<String>) -> Self {
        Self {
            refused: Some(why.into()),
            ..Self::default()
        }
    }
}

/// The receiver.
pub struct Receiver {
    engine: Engine,
    user: Option<UsmUser>,
    master: Option<MasterKeys>,
    times: TimeCache,
    salt: Salt,
    counts: HashMap<UsmError, u32>,
}

impl Receiver {
    /// A receiver whose own engine is `engine` (informs name it), taking
    /// v3 as `user` (its keys localized to `engine`) and, from other
    /// engines, as `master`'s keys localized to each.
    #[must_use]
    pub fn new(engine: Engine, user: Option<UsmUser>, master: Option<MasterKeys>) -> Self {
        let boots = engine.state().boots;
        Self {
            engine,
            user,
            master,
            times: TimeCache::new(),
            salt: Salt::new(boots),
            counts: HashMap::new(),
        }
    }

    /// The engine informs are sent to.
    #[must_use]
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// Take one datagram from `from`.
    pub fn handle(&mut self, raw: &[u8], from: SocketAddr) -> Handled {
        match Message::decode(raw) {
            Ok(Message::Community(m)) => Self::community(m, from),
            Ok(Message::V3(_)) => self.v3(raw, from),
            Err(e) => Handled::refused(format!("not an SNMP message: {e}")),
        }
    }

    fn community(m: CommunityMessage, from: SocketAddr) -> Handled {
        let (trap, inform, answer) = match m.pdu {
            AnyPdu::TrapV1(t) if m.version == Version::V1 => (Received::from_v1(&t), false, None),
            AnyPdu::Pdu(p) if m.version == Version::V2c && p.kind == PduType::TrapV2 => {
                let Some(r) = Received::from_v2(&p.varbinds) else {
                    return Handled::refused("a notification without sysUpTime and snmpTrapOID");
                };
                (r, false, None)
            }
            AnyPdu::Pdu(p) if m.version == Version::V2c && p.kind == PduType::Inform => {
                let Some(r) = Received::from_v2(&p.varbinds) else {
                    return Handled::refused("a notification without sysUpTime and snmpTrapOID");
                };
                let back = CommunityMessage {
                    version: m.version,
                    community: m.community.clone(),
                    pdu: Pdu::new(PduType::Response, p.request_id, p.varbinds).into(),
                };
                (r, true, Some(back.encode()))
            }
            _ => return Handled::refused("not a notification"),
        };
        Handled {
            got: Some(Got {
                from,
                version: m.version,
                principal: m.community,
                level: None,
                inform,
                trap,
            }),
            answer,
            refused: None,
        }
    }

    fn v3(&mut self, raw: &[u8], from: SocketAddr) -> Handled {
        let local = self.engine.state();
        // Discovery and informs name this engine (or none yet): it is
        // authoritative for them; a trap's sender is for the rest.
        let to_us = crate::msg::V3Message::decode_with_offset(raw)
            .ok()
            .and_then(|(m, off)| UsmParams::decode(&m.security_parameters, off).ok())
            .is_none_or(|(p, _)| p.engine_id.is_empty() || p.engine_id == local.id);
        let (user, master) = (self.user.clone(), self.master.clone());
        let lookup = |e: &[u8], n: &[u8]| lookup(user.as_ref(), master.as_ref(), &local.id, e, n);
        let role = if to_us {
            Role::Authoritative
        } else {
            Role::NonAuthoritative(&mut self.times)
        };
        let r = process_incoming(raw, &local, &lookup, role);
        let max = i32::try_from(MAX_MESSAGE).unwrap_or(i32::MAX);
        let inc = match r {
            Ok(i) => i,
            Err(InError::Msg(e)) => return Handled::refused(format!("not an SNMP message: {e}")),
            Err(InError::Usm(f)) => {
                let n = self.counts.entry(f.error).or_default();
                *n = n.wrapping_add(1);
                let counter = *n;
                let answer = if to_us {
                    f.report(counter, &local, max, &mut self.salt)
                } else {
                    None
                };
                // Discovery is not a failure to log.
                let discovery =
                    f.error == UsmError::UnknownEngineId && f.params.user_name.is_empty();
                return Handled {
                    got: None,
                    answer,
                    refused: (!discovery).then(|| f.error.to_string()),
                };
            }
        };
        let p = &inc.scoped.pdu;
        let inform = match p.kind {
            PduType::TrapV2 => false,
            PduType::Inform if to_us => true,
            _ => return Handled::refused("not a notification"),
        };
        let Some(trap) = Received::from_v2(&p.varbinds) else {
            return Handled::refused("a notification without sysUpTime and snmpTrapOID");
        };
        let answer = if inform {
            let resp = Pdu::new(PduType::Response, p.request_id, p.varbinds.clone());
            inc.respond(resp, &local, max, &mut self.salt)
                .map_err(|e| tracing::warn!(%from, "inform not answered: {e}"))
                .ok()
        } else {
            None
        };
        Handled {
            got: Some(Got {
                from,
                version: Version::V3,
                principal: inc.params.user_name.clone(),
                level: Some(inc.level),
                inform,
                trap,
            }),
            answer,
            refused: None,
        }
    }
}

/// The user `name` with keys for `engine_id`: as given for this engine
/// (or without keys), `master`'s localized to another.
fn lookup(
    user: Option<&UsmUser>,
    master: Option<&MasterKeys>,
    local: &[u8],
    engine_id: &[u8],
    name: &[u8],
) -> Option<UsmUser> {
    let u = user.filter(|u| u.name == name)?;
    if engine_id == local || u.auth.is_none() {
        return Some(u.clone());
    }
    let m = master?;
    UsmUser::from_keys(
        name,
        m.auth.as_ref().map(|(p, k)| (*p, k.as_slice())),
        m.privacy.as_ref().map(|(p, k)| (*p, k.as_slice())),
        engine_id,
    )
    .ok()
}

#[cfg(test)]
mod tests;
