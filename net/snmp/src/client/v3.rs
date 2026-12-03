// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The client's v3 session: the peer's engine, the user's keys
//! localized to it, the peer's clock, the salts.

use super::ClientError;
use crate::msg::ScopedPdu;
use crate::pdu::{Pdu, PduType};
use crate::usm::key::password_to_key;
use crate::usm::{
    AuthProtocol, EngineState, Outgoing, PrivProtocol, Role, Salt, SecurityLevel, TimeCache,
    UsmError, UsmUser, process_incoming, secure,
};

/// Where a key comes from.
#[derive(Clone)]
pub enum KeySource {
    /// A password (RFC 3414 §A.2).
    Password(Vec<u8>),
    /// A key from a password, not localized (`Ku`).
    Master(Vec<u8>),
    /// A key localized to the peer's engine (`Kul`).
    Localized(Vec<u8>),
}

impl std::fmt::Debug for KeySource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Password(_) => "Password",
            Self::Master(_) => "Master",
            Self::Localized(_) => "Localized",
        })
    }
}

/// A user's name and keys.
#[derive(Clone, Debug)]
pub struct UsmCredentials {
    /// The user name.
    pub name: Vec<u8>,
    /// Authentication.
    pub auth: Option<(AuthProtocol, KeySource)>,
    /// Privacy (with authentication only).
    pub privacy: Option<(PrivProtocol, KeySource)>,
}

/// A key once a password has become `Ku`.
#[derive(Clone)]
enum Key {
    Master(Vec<u8>),
    Localized(Vec<u8>),
}

#[derive(Debug)]
pub(super) struct Session {
    name: Vec<u8>,
    level: SecurityLevel,
    auth: Option<(AuthProtocol, Key)>,
    privacy: Option<(PrivProtocol, Key)>,
    engine: Option<Vec<u8>>,
    user: Option<UsmUser>,
    cache: TimeCache,
    salt: Salt,
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key")
    }
}

impl Session {
    /// Turns passwords into keys once (each is a megabyte of hashing).
    pub(super) fn new(c: UsmCredentials, level: SecurityLevel) -> Result<Self, ClientError> {
        let ap = c.auth.as_ref().map(|(p, _)| *p);
        let key = |hash: Option<AuthProtocol>, k: KeySource| -> Result<Key, ClientError> {
            Ok(match k {
                KeySource::Password(pw) => {
                    let h = hash.ok_or(crate::usm::KeyError::PrivacyWithoutAuth)?;
                    Key::Master(password_to_key(h, &pw).map_err(crate::usm::KeyError::from)?)
                }
                KeySource::Master(k) => Key::Master(k),
                KeySource::Localized(k) => Key::Localized(k),
            })
        };
        let auth = c
            .auth
            .map(|(p, k)| key(Some(p), k).map(|k| (p, k)))
            .transpose()?;
        let privacy = c
            .privacy
            .map(|(p, k)| key(ap, k).map(|k| (p, k)))
            .transpose()?;
        Ok(Self {
            name: c.name,
            level,
            auth,
            privacy,
            engine: None,
            user: None,
            cache: TimeCache::new(),
            salt: Salt::new(0),
        })
    }

    pub(super) fn engine_id(&self) -> Option<&[u8]> {
        self.engine.as_deref()
    }

    /// The user with keys for `engine_id`.
    fn user_for(&self, engine_id: &[u8]) -> Result<UsmUser, ClientError> {
        let loc = |hash: AuthProtocol, k: &Key| match k {
            Key::Master(ku) => crate::usm::key::localize(hash, ku, engine_id),
            Key::Localized(kul) => kul.clone(),
        };
        let auth = self.auth.as_ref().map(|(p, k)| (*p, loc(*p, k)));
        let privacy = match (&self.privacy, &self.auth) {
            (Some((pp, k)), Some((ap, _))) => Some((*pp, loc(*ap, k))),
            (Some(_), None) => return Err(crate::usm::KeyError::PrivacyWithoutAuth.into()),
            (None, _) => None,
        };
        Ok(UsmUser::from_localized(&self.name, auth, privacy)?)
    }

    /// Takes a peer's engine discovered earlier (by another session).
    pub(super) fn assume(&mut self, e: &EngineState) {
        self.cache.set(&e.id, e.boots, e.time);
        self.user = self.user_for(&e.id).ok();
        self.engine = Some(e.id.clone());
    }

    /// The discovery request: no user, no engine, an empty Get.
    pub(super) fn discovery(&mut self, id: i32, max_size: i32) -> Vec<u8> {
        let scoped = ScopedPdu {
            context_engine_id: Vec::new(),
            context_name: Vec::new(),
            pdu: Pdu::new(PduType::Get, id, Vec::new()),
        };
        secure(
            &Outgoing {
                msg_id: id,
                max_size,
                level: SecurityLevel::NoAuthNoPriv,
                user: &UsmUser::no_auth(b""),
                engine: &EngineState::default(),
                scoped: &scoped,
            },
            &mut self.salt,
        )
        .unwrap_or_default()
    }

    /// The engine from a discovery Report, its keys made.
    pub(super) fn take_discovery(&mut self, buf: &[u8], id: i32) -> Option<EngineState> {
        let any = |_: &[u8], n: &[u8]| Some(UsmUser::no_auth(n));
        let inc = process_incoming(
            buf,
            &EngineState::default(),
            &any,
            Role::NonAuthoritative(&mut self.cache),
        )
        .ok()?;
        if inc.header.msg_id != id
            || inc.scoped.pdu.kind != PduType::Report
            || inc.params.engine_id.is_empty()
        {
            return None;
        }
        let p = inc.params;
        self.cache.set(&p.engine_id, p.boots, p.time);
        self.user = self.user_for(&p.engine_id).ok();
        self.engine = Some(p.engine_id.clone());
        Some(EngineState {
            id: p.engine_id,
            boots: p.boots,
            time: p.time,
        })
    }

    /// A request to the peer, the peer authoritative.
    pub(super) fn secure_request(
        &mut self,
        msg_id: i32,
        max_size: i32,
        scoped: &ScopedPdu,
    ) -> Result<Vec<u8>, ClientError> {
        let id = self.engine.clone().unwrap_or_default();
        let (boots, time) = self.cache.get(&id).unwrap_or((0, 0));
        let user = match &self.user {
            Some(u) => u.clone(),
            None => self.user_for(&id)?,
        };
        secure(
            &Outgoing {
                msg_id,
                max_size,
                level: self.level,
                user: &user,
                engine: &EngineState { id, boots, time },
                scoped,
            },
            &mut self.salt,
        )
        .map_err(|_| ClientError::Request("the user has no keys for the level"))
    }

    /// A trap from `local`, the local engine authoritative.
    pub(super) fn secure_from(
        &mut self,
        local: &EngineState,
        msg_id: i32,
        max_size: i32,
        scoped: &ScopedPdu,
    ) -> Result<Vec<u8>, ClientError> {
        let user = self.user_for(&local.id)?;
        secure(
            &Outgoing {
                msg_id,
                max_size,
                level: self.level,
                user: &user,
                engine: local,
                scoped,
            },
            &mut self.salt,
        )
        .map_err(|_| ClientError::Request("the user has no keys for the level"))
    }

    /// The answer to `msg_id`, if `buf` is it: the Response, or the
    /// Report as an error.
    pub(super) fn take_answer(
        &mut self,
        buf: &[u8],
        msg_id: i32,
        request_id: i32,
    ) -> Option<Result<Pdu, ClientError>> {
        let name = self.name.clone();
        let user = self.user.clone();
        let lookup = move |_: &[u8], n: &[u8]| {
            if n == name.as_slice() {
                user.clone().or_else(|| Some(UsmUser::no_auth(n)))
            } else {
                n.is_empty().then(|| UsmUser::no_auth(n))
            }
        };
        let inc = process_incoming(
            buf,
            &EngineState::default(),
            &lookup,
            Role::NonAuthoritative(&mut self.cache),
        )
        .ok()?;
        if inc.header.msg_id != msg_id {
            return None;
        }
        let pdu = inc.scoped.pdu;
        match pdu.kind {
            PduType::Report => {
                let oid = pdu
                    .varbinds
                    .first()
                    .map(|v| v.oid.clone())
                    .unwrap_or_default();
                let e = UsmError::from_stats_oid(&oid);
                if e == Some(UsmError::NotInTimeWindow) && !inc.level.auth() {
                    // An agent that reports the window without
                    // authentication: take its clock all the same.
                    let p = &inc.params;
                    self.cache.set(&p.engine_id, p.boots, p.time);
                }
                Some(Err(e.map_or(ClientError::Report(oid), ClientError::Usm)))
            }
            PduType::Response if pdu.request_id == request_id && inc.level == self.level => {
                Some(Ok(pdu))
            }
            _ => None,
        }
    }
}
