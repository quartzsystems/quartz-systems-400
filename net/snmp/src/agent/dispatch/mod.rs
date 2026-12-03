// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The agent: a datagram in, a datagram out (or none).
//!
//! v1 and v2c: the community and the manager's address (`INTNETADR`)
//! are checked; a bad one is counted (`snmpInBadCommunityNames`), logged,
//! may raise `authenticationFailure`, and is dropped. v3: USM checks the
//! message (Reports for its failures, `usmStats`); `ALWSNMPV3(*NO)`
//! drops it as a version not taken. Then VACM gives a view, the request
//! runs over the tree, and the response is cut or refused to fit the
//! manager's size (`tooBig`).

mod request;
mod sink;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use request::Principal;
pub use sink::{NoPersist, Persist, TextAttr};

use self::request::Ctx;
use self::sink::AgentSink;
use super::config::AgentConfig;
use super::log::{AgentLog, AuthFailure, LogEntry, LogKind, NoLog, TrapSent};
use super::mibs;
use super::state::{AgentState, Count, Published};
use super::sub::Hub;
use super::trap::{Link, NoNotifier, Notification, Notifier};
use crate::engine::Engine;
use crate::mib::host::{Host, IfStatus, Snapshot};
use crate::mib::modules::{self, snmp::AgentStats, snmp::Counter};
use crate::mib::{Tree, TreeError};
use crate::msg::{CommunityMessage, MAX_MESSAGE, Message, MpdCounter, MsgError, Version};
use crate::oid::Oid;
use crate::pdu::{AnyPdu, ErrorStatus, Pdu, PduType};
use crate::usm::{InError, Incoming, Role, Salt, SecurityLevel, UsmError, process_incoming};
use crate::vacm::{SecurityModel, Vacm};
use crate::value::{Value, VarBind};

/// How often the tree is read again from the host, at most.
pub const REFRESH: Duration = Duration::from_secs(1);

/// `snmpUnknownPDUHandlers.0`.
const UNKNOWN_PDU_HANDLERS: &[u32] = &[1, 3, 6, 1, 6, 3, 11, 2, 1, 3, 0];
/// `snmpUnknownContexts.0`.
const UNKNOWN_CONTEXTS: &[u32] = &[1, 3, 6, 1, 6, 3, 12, 1, 5, 0];

/// The agent.
pub struct Agent {
    cfg: AgentConfig,
    vacm: Vacm,
    tree: Tree,
    host: Box<dyn Host + Send>,
    state: Arc<AgentState>,
    salt: Salt,
    refreshed: Option<Instant>,
    links: HashMap<u32, IfStatus>,
    hub: Option<(Arc<Hub>, u64)>,
    notifier: Box<dyn Notifier>,
    persist: Box<dyn Persist>,
    log: Box<dyn AgentLog>,
}

/// What came in, for the logs.
struct Asked<'a> {
    version: Version,
    principal: &'a [u8],
    level: Option<SecurityLevel>,
    peer: SocketAddr,
    log_get: bool,
    log_set: bool,
}

impl Agent {
    /// An agent for `engine` over `host` (the system group and the
    /// network), running `cfg`. Notifications go nowhere, `SET`s are kept
    /// for the run only, nothing is logged, until the setters say
    /// otherwise.
    ///
    /// # Errors
    /// [`TreeError`] when the modules overlap (a bug).
    pub fn new(
        cfg: AgentConfig,
        engine: Engine,
        host: Box<dyn Host + Send>,
    ) -> Result<Self, TreeError> {
        let stats = Arc::new(AgentStats::new());
        let boots = engine.state().boots;
        let shared = Arc::new(AgentState::new(Arc::clone(&stats), engine));
        let mut or = modules::capabilities();
        or.extend(mibs::capabilities());
        let mut tree = Tree::new();
        for m in modules::agent(&stats, or)
            .into_iter()
            .chain(mibs::modules(&shared))
        {
            tree.add(m)?;
        }
        let mut a = Self {
            cfg: AgentConfig::default(),
            vacm: Vacm::new(),
            tree,
            host,
            state: shared,
            salt: Salt::new(boots),
            refreshed: None,
            links: HashMap::new(),
            hub: None,
            notifier: Box::new(NoNotifier),
            persist: Box::new(NoPersist),
            log: Box::new(NoLog),
        };
        a.apply(cfg);
        Ok(a)
    }

    /// Run with a new configuration.
    pub fn apply(&mut self, cfg: AgentConfig) {
        self.vacm = cfg.vacm();
        self.state.publish(Published {
            users: cfg.users.iter().map(|u| u.user.clone()).collect(),
            vacm: self.vacm.clone(),
        });
        self.state
            .set_max_message(cfg.attrs.max_message.min(MAX_MESSAGE));
        self.notifier.set_targets(&cfg.attrs.trap_managers);
        self.cfg = cfg;
        self.refreshed = None;
    }

    /// The configuration running.
    #[must_use]
    pub fn config(&self) -> &AgentConfig {
        &self.cfg
    }

    /// The state its modules read (counters, engine).
    #[must_use]
    pub fn state(&self) -> &Arc<AgentState> {
        &self.state
    }

    /// Where notifications go.
    pub fn set_notifier(&mut self, mut n: Box<dyn Notifier>) {
        n.set_targets(&self.cfg.attrs.trap_managers);
        self.notifier = n;
    }

    /// Where `SET`s of `sysContact` and `sysLocation` are kept.
    pub fn set_persist(&mut self, p: Box<dyn Persist>) {
        self.persist = p;
    }

    /// Where log events go.
    pub fn set_log(&mut self, l: Box<dyn AgentLog>) {
        self.log = l;
    }

    /// Forward the subtrees subagents register on `hub`.
    pub fn attach(&mut self, hub: Arc<Hub>) {
        self.hub = Some((hub, u64::MAX));
    }

    /// Send a notification to the trap managers.
    pub fn notify(&mut self, n: &Notification) -> usize {
        tracing::info!("notification {}", n.name());
        let sent = self.notifier.notify(n);
        if sent > 0 {
            self.log.trap(&TrapSent {
                name: n.name(),
                trap_oid: n.trap_oid(),
                to: self
                    .cfg
                    .attrs
                    .trap_managers
                    .iter()
                    .map(|t| t.addr)
                    .collect(),
                journal: self.cfg.attrs.log_traps,
            });
        }
        sent
    }

    /// The start: `coldStart` at the first after an IPL, `warmStart`
    /// after.
    pub fn started(&mut self, cold: bool) {
        self.refresh_now();
        let n = if cold {
            Notification::ColdStart
        } else {
            Notification::WarmStart
        };
        self.notify(&n);
    }

    /// Between requests: read the host when due (link traps come from
    /// it).
    pub fn tick(&mut self) {
        self.sync_remotes();
        if self.refreshed.is_none_or(|t| t.elapsed() >= REFRESH) {
            self.refresh_now();
        }
    }

    fn refresh_now(&mut self) {
        let mut snap = self.host.snapshot();
        self.overlay(&mut snap);
        self.tree.refresh_with(&snap);
        self.refreshed = Some(Instant::now());
        if let Some(net) = &snap.network {
            let first = self.links.is_empty();
            let mut events = Vec::new();
            for i in &net.interfaces {
                let was = self.links.insert(i.index, i.oper);
                if first {
                    continue;
                }
                let link = Link {
                    index: i.index,
                    admin_up: i.admin_up,
                    oper: i.oper,
                };
                match (was, i.oper) {
                    (Some(w), IfStatus::Up) if w != IfStatus::Up => {
                        events.push(Notification::LinkUp(link));
                    }
                    (Some(IfStatus::Up), o) if o != IfStatus::Up => {
                        events.push(Notification::LinkDown(link));
                    }
                    _ => {}
                }
            }
            for e in events {
                self.notify(&e);
            }
        }
    }

    /// The configuration's part of the system group over the host's.
    fn overlay(&self, snap: &mut Snapshot) {
        let a = &self.cfg.attrs;
        if let Some(s) = snap.system.as_mut() {
            if let Some(d) = &a.descr {
                s.descr.clone_from(d);
            }
            s.contact.clone_from(&a.contact);
            s.location.clone_from(&a.location);
            s.auth_traps = a.auth_traps;
        }
        // The subagent's groups are not this tree's.
        snap.resources = None;
        snap.entities = None;
        snap.qs400 = None;
    }

    /// Follow the hub's registrations.
    fn sync_remotes(&mut self) {
        let Some((hub, seen)) = &mut self.hub else {
            return;
        };
        let generation = hub.generation();
        if generation == *seen {
            return;
        }
        *seen = generation;
        let old: Vec<Oid> = self.tree.remote_roots().cloned().collect();
        for r in &old {
            self.tree.remove_remote(r);
        }
        for (root, remote) in hub.remotes() {
            if let Err(e) = self.tree.add_remote(root.clone(), remote) {
                tracing::warn!(root = %root, "subtree not forwarded: {e}");
            }
        }
    }

    fn bump_mpd(&self, e: &MsgError) {
        match e.counter() {
            MpdCounter::InAsnParseErrs => self.state.stats.bump(Counter::InAsnParseErrs),
            MpdCounter::InBadVersions => self.state.stats.bump(Counter::InBadVersions),
            MpdCounter::InvalidMsgs => {
                self.state.bump(Count::InvalidMsgs);
            }
            MpdCounter::UnknownSecurityModels => {
                self.state.bump(Count::UnknownSecurityModels);
            }
        }
    }

    /// One datagram from `peer`: the answer to send back, if any.
    pub fn handle(&mut self, raw: &[u8], peer: SocketAddr) -> Option<Vec<u8>> {
        self.state.stats.bump(Counter::InPkts);
        self.tick();
        let out = match crate::msg::peek_version(raw) {
            Err(e) => {
                self.bump_mpd(&e);
                None
            }
            Ok(Version::V3) => self.handle_v3(raw, peer),
            Ok(_) if !self.cfg.attrs.allow_v1 => {
                // ALWSNMPV3(*V3ONLY): v1 and v2c are versions not taken.
                self.state.stats.bump(Counter::InBadVersions);
                None
            }
            Ok(_) => self.handle_community(raw, peer),
        };
        if out.is_some() {
            self.state.stats.bump(Counter::OutPkts);
        }
        out
    }

    fn auth_failed(
        &mut self,
        version: Version,
        principal: &[u8],
        peer: SocketAddr,
        why: &'static str,
    ) {
        self.log.auth_failure(&AuthFailure {
            version,
            principal: principal.to_vec(),
            peer,
            why,
        });
        if self.cfg.attrs.auth_traps {
            self.notify(&Notification::AuthenticationFailure);
        }
    }

    /// Count a PDU an agent does not answer; whether it was one.
    fn unanswered(&self, kind: PduType) -> bool {
        match kind {
            PduType::Response => self.state.stats.bump(Counter::InGetResponses),
            PduType::TrapV1 | PduType::TrapV2 | PduType::Inform => {
                self.state.stats.bump(Counter::InTraps);
            }
            PduType::Report => {}
            _ => return false,
        }
        true
    }

    fn count_request(&self, kind: PduType) {
        match kind {
            PduType::Get => self.state.stats.bump(Counter::InGetRequests),
            PduType::GetNext => self.state.stats.bump(Counter::InGetNexts),
            PduType::Set => self.state.stats.bump(Counter::InSetRequests),
            _ => {}
        }
    }

    fn handle_community(&mut self, raw: &[u8], peer: SocketAddr) -> Option<Vec<u8>> {
        let m = match Message::decode(raw) {
            Ok(Message::Community(m)) => m,
            Ok(Message::V3(_)) => return None,
            Err(e) => {
                self.bump_mpd(&e);
                return None;
            }
        };
        let Some(c) = self.cfg.community(&m.community, peer.ip()).cloned() else {
            self.state.stats.bump(Counter::InBadCommunityNames);
            self.auth_failed(
                m.version,
                &m.community,
                peer,
                "community not known from this address",
            );
            return None;
        };
        let AnyPdu::Pdu(req) = m.pdu else {
            self.state.stats.bump(Counter::InTraps);
            return None;
        };
        if self.unanswered(req.kind) {
            return None;
        }
        self.count_request(req.kind);
        let model = if m.version == Version::V1 {
            SecurityModel::V1
        } else {
            SecurityModel::V2c
        };
        let who = Principal {
            model,
            name: &m.community,
            level: SecurityLevel::NoAuthNoPriv,
            context: b"",
        };
        let asked = Asked {
            version: m.version,
            principal: &m.community,
            level: None,
            peer,
            log_get: c.log_get,
            log_set: c.log_set,
        };
        let max = self.cfg.attrs.max_message.min(MAX_MESSAGE);
        let version = m.version;
        let community = m.community.clone();
        let mut encode = move |p: &Pdu| -> Option<Vec<u8>> {
            Some(
                CommunityMessage {
                    version,
                    community: community.clone(),
                    pdu: p.clone().into(),
                }
                .encode(),
            )
        };
        self.answer(&req, &who, &asked, max, &mut encode)
    }

    fn handle_v3(&mut self, raw: &[u8], peer: SocketAddr) -> Option<Vec<u8>> {
        if !self.cfg.attrs.allow_v3 {
            self.state.stats.bump(Counter::InBadVersions);
            return None;
        }
        let local = self.state.engine();
        let users = &self.cfg;
        let lookup = |engine: &[u8], name: &[u8]| {
            (engine == local.id.as_slice())
                .then(|| users.user(name).map(|u| u.user.clone()))
                .flatten()
        };
        let incoming = match process_incoming(raw, &local, &lookup, Role::Authoritative) {
            Ok(i) => i,
            Err(InError::Msg(e)) => {
                self.bump_mpd(&e);
                return None;
            }
            Err(InError::Usm(f)) => {
                let n = self.state.bump(Count::Usm(f.error));
                if f.error == UsmError::WrongDigest {
                    let name = f.params.user_name.clone();
                    self.auth_failed(Version::V3, &name, peer, "the message's digest is wrong");
                }
                let max = self.out_max(f.header.max_size);
                return f.report(n, &local, max, &mut self.salt);
            }
        };
        let req = incoming.scoped.pdu.clone();
        if self.unanswered(req.kind) {
            return None;
        }
        let ctx_engine = &incoming.scoped.context_engine_id;
        if !ctx_engine.is_empty() && *ctx_engine != local.id {
            let n = self.state.bump(Count::UnknownPduHandlers);
            return self.report(&incoming, UNKNOWN_PDU_HANDLERS, n);
        }
        if !self.vacm.contexts.contains(&incoming.scoped.context_name) {
            let n = self.state.bump(Count::UnknownContexts);
            return self.report(&incoming, UNKNOWN_CONTEXTS, n);
        }
        self.count_request(req.kind);
        let name = incoming.user.name.clone();
        let (log_get, log_set) = self
            .cfg
            .user(&name)
            .map_or((false, false), |u| (u.log_get, u.log_set));
        let context = incoming.scoped.context_name.clone();
        let who = Principal {
            model: SecurityModel::Usm,
            name: &name,
            level: incoming.level,
            context: &context,
        };
        let asked = Asked {
            version: Version::V3,
            principal: &name,
            level: Some(incoming.level),
            peer,
            log_get,
            log_set,
        };
        let max = usize::try_from(incoming.header.max_size)
            .unwrap_or(MAX_MESSAGE)
            .min(self.cfg.attrs.max_message)
            .min(MAX_MESSAGE);
        let our_max = self.out_max(i32::MAX);
        let mut salt = self.salt.clone();
        let state = Arc::clone(&self.state);
        let mut encode = |p: &Pdu| -> Option<Vec<u8>> {
            incoming
                .respond(p.clone(), &state.engine(), our_max, &mut salt)
                .ok()
        };
        let out = self.answer(&req, &who, &asked, max, &mut encode);
        self.salt = salt;
        out
    }

    /// `msgMaxSize` of what the agent sends: what it takes.
    fn out_max(&self, _peer: i32) -> i32 {
        i32::try_from(self.cfg.attrs.max_message.min(MAX_MESSAGE)).unwrap_or(i32::MAX)
    }

    /// A Report at the request's level, carrying `counter` at `oid`.
    fn report(&mut self, incoming: &Incoming, oid: &[u32], counter: u32) -> Option<Vec<u8>> {
        if !incoming.header.flags.reportable {
            return None;
        }
        let pdu = Pdu::new(
            PduType::Report,
            incoming.scoped.pdu.request_id,
            vec![VarBind::new(
                Oid::from_slice(oid),
                Value::Counter32(counter),
            )],
        );
        let max = self.out_max(i32::MAX);
        incoming
            .respond(pdu, &self.state.engine(), max, &mut self.salt)
            .ok()
    }

    /// Run `req` and encode the response within `max` bytes.
    fn answer(
        &mut self,
        req: &Pdu,
        who: &Principal<'_>,
        asked: &Asked<'_>,
        max: usize,
        encode: &mut dyn FnMut(&Pdu) -> Option<Vec<u8>>,
    ) -> Option<Vec<u8>> {
        let mut sink = AgentSink {
            persist: &mut *self.persist,
            attrs: &mut self.cfg.attrs,
            stats: &self.state.stats,
        };
        let mut ctx = Ctx {
            tree: &mut self.tree,
            vacm: &self.vacm,
            stats: &self.state.stats,
        };
        let outcome = ctx.answer(req, who, &mut sink);
        if outcome.refused && who.model != SecurityModel::Usm {
            self.state.stats.bump(Counter::InBadCommunityUses);
        }
        let mut response = outcome.response;
        let mut raw = encode(&response)?;
        if raw.len() > max {
            if req.kind == PduType::GetBulk && response.error_status == 0 {
                // Fewer bindings until it fits (RFC 3416 §4.2.3).
                let (mut lo, mut hi) = (0usize, response.varbinds.len());
                let all = std::mem::take(&mut response.varbinds);
                let mut best = None;
                while lo < hi {
                    let mid = usize::midpoint(lo, hi);
                    response.varbinds = all[..mid].to_vec();
                    match encode(&response) {
                        Some(r) if r.len() <= max => {
                            best = Some(r);
                            lo = mid + 1;
                        }
                        _ => hi = mid,
                    }
                }
                let Some(r) = best else {
                    self.state.stats.bump(Counter::SilentDrops);
                    return None;
                };
                raw = r;
            } else {
                // RFC 3416 §4.2.1: no bindings; v1 echoes the request.
                let binds = if who.model == SecurityModel::V1 {
                    req.varbinds.clone()
                } else {
                    Vec::new()
                };
                response = Pdu::response(req.request_id, ErrorStatus::TooBig, 0, binds);
                raw = match encode(&response) {
                    Some(r) if r.len() <= max => r,
                    _ => {
                        self.state.stats.bump(Counter::SilentDrops);
                        return None;
                    }
                };
            }
        }
        self.count_response(&response);
        self.log_request(req, &response, asked);
        Some(raw)
    }

    fn count_response(&self, p: &Pdu) {
        let s = &self.state.stats;
        s.bump(Counter::OutGetResponses);
        match p.status() {
            Some(ErrorStatus::TooBig) => s.bump(Counter::OutTooBigs),
            Some(ErrorStatus::NoSuchName) => s.bump(Counter::OutNoSuchNames),
            Some(ErrorStatus::BadValue) => s.bump(Counter::OutBadValues),
            Some(ErrorStatus::GenErr) => s.bump(Counter::OutGenErrs),
            _ => {}
        }
    }

    fn log_request(&mut self, req: &Pdu, resp: &Pdu, asked: &Asked<'_>) {
        let kind = if req.kind == PduType::Set {
            LogKind::Set
        } else {
            LogKind::Get
        };
        let on = match kind {
            LogKind::Set => asked.log_set,
            LogKind::Get => asked.log_get,
        };
        if !on {
            return;
        }
        self.log.request(&LogEntry {
            kind,
            version: asked.version,
            principal: asked.principal.to_vec(),
            level: asked.level,
            peer: asked.peer,
            status: resp.error_status,
            index: resp.error_index,
            oids: req.varbinds.iter().map(|v| v.oid.clone()).collect(),
        });
    }
}
