// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A v3 message in (RFC 3414 §3.2) and out (§3.1).

use super::key::mac;
use super::params::UsmParams;
use super::privacy::{Salt, decrypt, encrypt};
use super::time::{EngineState, TimeCache, in_local_window};
use super::{SecurityLevel, UsmUser};
use crate::msg::{HeaderData, MsgError, MsgFlags, ScopedPdu, ScopedPduData, USM_MODEL, V3Message};
use crate::oid::Oid;
use crate::pdu::{Pdu, PduType};
use crate::value::{Value, VarBind};

/// Finds a user's keys localized to an engine.
pub trait UserLookup {
    /// The user `name` with keys for `engine_id`, if there is one.
    fn lookup(&self, engine_id: &[u8], name: &[u8]) -> Option<UsmUser>;
}

impl<F: Fn(&[u8], &[u8]) -> Option<UsmUser>> UserLookup for F {
    fn lookup(&self, engine_id: &[u8], name: &[u8]) -> Option<UsmUser> {
        self(engine_id, name)
    }
}

/// Which engine is authoritative for messages the caller takes.
#[derive(Debug)]
pub enum Role<'a> {
    /// An agent: every message must name the local engine.
    Authoritative,
    /// A manager or notification receiver: remote engines' clocks are
    /// tracked; a message naming the local engine is checked against
    /// its window.
    NonAuthoritative(&'a mut TimeCache),
}

/// Why USM refused a message, by its `usmStats` counter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum UsmError {
    /// `usmStatsUnsupportedSecLevels`.
    #[error("the user does not support the message's security level")]
    UnsupportedSecLevel,
    /// `usmStatsNotInTimeWindows`.
    #[error("the message is outside the time window")]
    NotInTimeWindow,
    /// `usmStatsUnknownUserNames`.
    #[error("the user is not known")]
    UnknownUserName,
    /// `usmStatsUnknownEngineIDs`.
    #[error("the engine ID is not known")]
    UnknownEngineId,
    /// `usmStatsWrongDigests`.
    #[error("the message's digest is wrong")]
    WrongDigest,
    /// `usmStatsDecryptionErrors`.
    #[error("the message could not be decrypted")]
    DecryptionError,
}

impl UsmError {
    /// The counter's instance, `usmStats.n.0`.
    #[must_use]
    pub fn stats_oid(self) -> Oid {
        let n = match self {
            Self::UnsupportedSecLevel => 1,
            Self::NotInTimeWindow => 2,
            Self::UnknownUserName => 3,
            Self::UnknownEngineId => 4,
            Self::WrongDigest => 5,
            Self::DecryptionError => 6,
        };
        Oid::from_slice(&[1, 3, 6, 1, 6, 3, 15, 1, 1, n, 0])
    }

    /// The counter of a Report's binding, for a manager reading one.
    #[must_use]
    pub fn from_stats_oid(oid: &Oid) -> Option<Self> {
        [
            Self::UnsupportedSecLevel,
            Self::NotInTimeWindow,
            Self::UnknownUserName,
            Self::UnknownEngineId,
            Self::WrongDigest,
            Self::DecryptionError,
        ]
        .into_iter()
        .find(|e| &e.stats_oid() == oid)
    }
}

/// A message USM refused, with what a Report needs.
#[derive(Clone, Debug)]
pub struct UsmFailure {
    /// Why.
    pub error: UsmError,
    /// The message's header.
    pub header: HeaderData,
    /// Its security parameters.
    pub params: UsmParams,
    /// The user, when found (a `notInTimeWindow` Report is
    /// authenticated with its key).
    pub user: Option<UsmUser>,
    /// The scoped PDU when it came in the clear.
    pub request: Option<ScopedPdu>,
}

/// Why an incoming v3 message is not taken.
#[derive(Clone, Debug, thiserror::Error)]
pub enum InError {
    /// Not a valid message: count [`MsgError::counter`] and drop it.
    #[error(transparent)]
    Msg(#[from] MsgError),
    /// Refused by USM: count [`UsmError::stats_oid`], then answer with
    /// [`UsmFailure::report`].
    #[error("{}", .0.error)]
    Usm(Box<UsmFailure>),
}

/// A message USM took.
#[derive(Clone, Debug)]
pub struct Incoming {
    /// Its header.
    pub header: HeaderData,
    /// Its security level.
    pub level: SecurityLevel,
    /// Its security parameters (the authoritative engine's ID, boots and
    /// time, the user name).
    pub params: UsmParams,
    /// The user and keys that checked it, for securing the answer.
    pub user: UsmUser,
    /// The scoped PDU, decrypted.
    pub scoped: ScopedPdu,
}

/// A v3 message to send.
#[derive(Clone, Debug)]
pub struct Outgoing<'a> {
    /// `msgID`.
    pub msg_id: i32,
    /// `msgMaxSize`: the largest message the sender takes.
    pub max_size: i32,
    /// The level to send at.
    pub level: SecurityLevel,
    /// The user (an empty one without keys for discovery).
    pub user: &'a UsmUser,
    /// The authoritative engine: the local one for a response, trap or
    /// report; the remote one for a request or inform.
    pub engine: &'a EngineState,
    /// The scoped PDU.
    pub scoped: &'a ScopedPdu,
}

/// Checks and opens an incoming v3 message (RFC 3414 §3.2).
///
/// # Errors
/// [`InError`].
pub fn process_incoming(
    raw: &[u8],
    local: &EngineState,
    users: &dyn UserLookup,
    role: Role<'_>,
) -> Result<Incoming, InError> {
    let (msg, sp_off) = V3Message::decode_with_offset(raw)?;
    let (params, auth_off) =
        UsmParams::decode(&msg.security_parameters, sp_off).map_err(MsgError::Ber)?;
    let level = SecurityLevel::from_flags(msg.header.flags);
    let fail = |error, user: Option<UsmUser>| {
        InError::Usm(Box::new(UsmFailure {
            error,
            header: msg.header,
            params: params.clone(),
            user,
            request: match &msg.data {
                ScopedPduData::Plain(s) => Some(s.clone()),
                ScopedPduData::Encrypted(_) => None,
            },
        }))
    };
    let is_local = params.engine_id == local.id;
    let cache = match role {
        Role::Authoritative if !is_local => return Err(fail(UsmError::UnknownEngineId, None)),
        Role::Authoritative => None,
        Role::NonAuthoritative(c) => Some(c),
    };
    let Some(user) = users.lookup(&params.engine_id, &params.user_name) else {
        return Err(fail(UsmError::UnknownUserName, None));
    };
    if level > user.max_level() {
        return Err(fail(UsmError::UnsupportedSecLevel, None));
    }
    if let Some(a) = user.auth.as_ref().filter(|_| level.auth()) {
        let n = a.protocol.mac_len();
        if params.auth.len() != n {
            return Err(fail(UsmError::WrongDigest, None));
        }
        let mut zeroed = raw.to_vec();
        zeroed[auth_off..auth_off + n].fill(0);
        if !same(&mac(a.protocol, &a.key, &zeroed), &params.auth) {
            return Err(fail(UsmError::WrongDigest, None));
        }
        let timely = match cache {
            Some(c) if !is_local => c.check(&params.engine_id, params.boots, params.time),
            _ => in_local_window(local, params.boots, params.time),
        };
        if !timely {
            return Err(fail(UsmError::NotInTimeWindow, Some(user)));
        }
    }
    let scoped = match &msg.data {
        ScopedPduData::Plain(s) => s.clone(),
        ScopedPduData::Encrypted(e) => {
            let Some(p) = &user.privacy else {
                return Err(fail(UsmError::UnsupportedSecLevel, None));
            };
            let plain = decrypt(
                p.protocol,
                &p.key,
                params.boots,
                params.time,
                &params.privacy,
                e,
            )
            .map_err(|_| fail(UsmError::DecryptionError, None))?;
            ScopedPdu::decode_padded(&plain)?
        }
    };
    Ok(Incoming {
        header: msg.header,
        level,
        params,
        user,
        scoped,
    })
}

/// Builds a v3 message, encrypted and authenticated as its level says
/// (RFC 3414 §3.1).
///
/// # Errors
/// [`UsmError::UnsupportedSecLevel`] when the user has no key for the
/// level.
pub fn secure(out: &Outgoing<'_>, salt: &mut Salt) -> Result<Vec<u8>, UsmError> {
    if out.level > out.user.max_level() {
        return Err(UsmError::UnsupportedSecLevel);
    }
    let e = out.engine;
    let mut params = UsmParams {
        engine_id: e.id.clone(),
        boots: e.boots,
        time: e.time,
        user_name: out.user.name.clone(),
        auth: Vec::new(),
        privacy: Vec::new(),
    };
    let auth = out.user.auth.as_ref().filter(|_| out.level.auth());
    if let Some(a) = auth {
        params.auth = vec![0; a.protocol.mac_len()];
    }
    let data = match out.user.privacy.as_ref().filter(|_| out.level.privacy()) {
        Some(p) => {
            let s = salt.next(p.protocol);
            params.privacy = s.to_vec();
            ScopedPduData::Encrypted(encrypt(
                p.protocol,
                &p.key,
                e.boots,
                e.time,
                s,
                &out.scoped.to_bytes(),
            ))
        }
        None => ScopedPduData::Plain(out.scoped.clone()),
    };
    let msg = V3Message {
        header: HeaderData {
            msg_id: out.msg_id,
            max_size: out.max_size,
            flags: MsgFlags::for_pdu(out.scoped.pdu.kind, out.level.auth(), out.level.privacy()),
            security_model: USM_MODEL,
        },
        security_parameters: params.encode(),
        data,
    };
    let mut raw = msg.encode();
    if let Some(a) = auth {
        // Our own encoding: it parses.
        let (_, sp_off) = V3Message::decode_with_offset(&raw).map_err(|_| UsmError::WrongDigest)?;
        let (_, off) =
            UsmParams::decode(&params.encode(), sp_off).map_err(|_| UsmError::WrongDigest)?;
        let m = mac(a.protocol, &a.key, &raw);
        raw[off..off + m.len()].copy_from_slice(&m);
    }
    Ok(raw)
}

impl Incoming {
    /// The response to this request: the same `msgID`, level, user and
    /// context, the local engine authoritative.
    ///
    /// # Errors
    /// As [`secure`].
    pub fn respond(
        &self,
        pdu: Pdu,
        local: &EngineState,
        max_size: i32,
        salt: &mut Salt,
    ) -> Result<Vec<u8>, UsmError> {
        let scoped = ScopedPdu {
            context_engine_id: self.scoped.context_engine_id.clone(),
            context_name: self.scoped.context_name.clone(),
            pdu,
        };
        secure(
            &Outgoing {
                msg_id: self.header.msg_id,
                max_size,
                level: self.level,
                user: &self.user,
                engine: local,
                scoped: &scoped,
            },
            salt,
        )
    }
}

impl UsmFailure {
    /// The Report for this failure (RFC 3412 §7.1 step 3, RFC 3414
    /// §3.2), carrying `counter`, the counter's value after it was
    /// moved. `None` when the message was not reportable.
    #[must_use]
    pub fn report(
        &self,
        counter: u32,
        local: &EngineState,
        max_size: i32,
        salt: &mut Salt,
    ) -> Option<Vec<u8>> {
        if !self.header.flags.reportable {
            return None;
        }
        let (request_id, context_name) = self.request.as_ref().map_or((0, Vec::new()), |s| {
            (s.pdu.request_id, s.context_name.clone())
        });
        let scoped = ScopedPdu {
            context_engine_id: local.id.clone(),
            context_name,
            pdu: Pdu::new(
                PduType::Report,
                request_id,
                vec![VarBind::new(
                    self.error.stats_oid(),
                    Value::Counter32(counter),
                )],
            ),
        };
        // notInTimeWindow goes back authenticated, so the manager can
        // trust the clock in it; the rest go without security.
        let timed = self.error == UsmError::NotInTimeWindow;
        let user = match (&self.user, timed) {
            (Some(u), true) if u.auth.is_some() => UsmUser {
                name: u.name.clone(),
                auth: u.auth.clone(),
                privacy: None,
            },
            _ => UsmUser::no_auth(&self.params.user_name),
        };
        let level = if user.auth.is_some() {
            SecurityLevel::AuthNoPriv
        } else {
            SecurityLevel::NoAuthNoPriv
        };
        secure(
            &Outgoing {
                msg_id: self.header.msg_id,
                max_size,
                level,
                user: &user,
                engine: local,
                scoped: &scoped,
            },
            salt,
        )
        .ok()
    }
}

/// Compares two digests in time that does not depend on where they
/// differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}
