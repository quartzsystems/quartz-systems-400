// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A session with one agent over UDP: requests with retries and a timeout,
//! v1 and v2c communities, v3 with discovery and time synchronization.

use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use super::rand;
use crate::Error;
use crate::usm::{Keys, Level, User, stats};
use crate::wire::secure::{self, Outgoing};
use crate::wire::{
    Message, Oid, Pdu, PduKind, Scoped, ScopedPdu, UsmParams, V3Message, Value, Version, msg,
};

/// The largest UDP payload.
pub const MAX_UDP: usize = 65507;

/// What a session knows of the authoritative engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Engine {
    /// `snmpEngineID`.
    pub id: Vec<u8>,
    /// `snmpEngineBoots`.
    pub boots: i64,
    /// `snmpEngineTime` when it was learned.
    pub time: i64,
    /// When it was learned.
    pub at: Instant,
}

impl Engine {
    /// The engine's time now, as estimated.
    pub fn now(&self) -> i64 {
        self.time + i64::try_from(self.at.elapsed().as_secs()).unwrap_or(0)
    }
}

/// A v3 session's security state, with the knobs the scenarios turn.
#[derive(Clone, Debug)]
pub struct V3State {
    /// The user.
    pub user: User,
    /// The level requests are sent at.
    pub level: Level,
    /// The engine, once discovered.
    pub engine: Option<Engine>,
    /// Keys used instead of the user's (a wrong key).
    pub keys_override: Option<Keys>,
    /// An engine ID sent instead of the discovered one.
    pub engine_override: Option<Vec<u8>>,
    /// Seconds added to the time sent.
    pub time_offset: i64,
    /// `msgPrivacyParameters` sent instead of the salt.
    pub privacy_override: Option<Vec<u8>>,
    /// Whether a `notInTimeWindow` Report updates the clock and retries once.
    pub resync: bool,
    /// `msgMaxSize`.
    pub max_size: i64,
    /// The context name.
    pub context: Vec<u8>,
    keys: Option<(Vec<u8>, Keys)>,
}

impl V3State {
    /// A state for `user` at its own level.
    pub fn new(user: User) -> V3State {
        V3State {
            level: user.level(),
            user,
            engine: None,
            keys_override: None,
            engine_override: None,
            time_offset: 0,
            privacy_override: None,
            resync: true,
            max_size: MAX_UDP as i64,
            context: Vec::new(),
            keys: None,
        }
    }

    fn keys_for(&mut self, engine: &[u8]) -> Keys {
        if let Some(k) = &self.keys_override {
            return k.clone();
        }
        match &self.keys {
            Some((e, k)) if e == engine => k.clone(),
            _ => {
                let k = self.user.keys(engine);
                self.keys = Some((engine.to_vec(), k.clone()));
                k
            }
        }
    }
}

/// How a session speaks.
#[derive(Clone, Debug)]
pub enum Security {
    /// v1 or v2c with a community.
    Community(Version, Vec<u8>),
    /// v3 with the USM.
    V3(Box<V3State>),
}

/// A session with one agent.
#[derive(Debug)]
pub struct Session {
    sock: UdpSocket,
    /// The agent.
    pub peer: SocketAddr,
    /// How long to wait for each answer.
    pub timeout: Duration,
    /// How many times a request is sent again.
    pub retries: u32,
    /// How the session speaks.
    pub security: Security,
    /// The size of the last answer, in bytes.
    pub last_len: usize,
    next_id: i32,
    salt: u64,
}

/// Resolves `HOST[:PORT]` (an IPv6 address in brackets) with `port` as the default.
pub fn resolve(target: &str, port: u16) -> Result<SocketAddr, Error> {
    let with_port = if target.starts_with('[') {
        if target.contains("]:") {
            target.to_string()
        } else {
            format!("{target}:{port}")
        }
    } else if target.matches(':').count() == 1 {
        target.to_string()
    } else if target.contains(':') {
        format!("[{target}]:{port}")
    } else {
        format!("{target}:{port}")
    };
    with_port
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| Error::Usage(format!("{target}: no address")))
}

impl Session {
    /// A session to `peer`.
    pub fn new(peer: SocketAddr, security: Security, timeout: Duration) -> Result<Session, Error> {
        let local: SocketAddr = if peer.is_ipv4() {
            ([0, 0, 0, 0], 0).into()
        } else {
            (std::net::Ipv6Addr::UNSPECIFIED, 0).into()
        };
        let sock = UdpSocket::bind(local)?;
        Ok(Session {
            sock,
            peer,
            timeout,
            retries: 1,
            security,
            last_len: 0,
            next_id: rand::id(),
            salt: rand::u64(),
        })
    }

    /// A v1 or v2c session.
    pub fn community(
        peer: SocketAddr,
        v: Version,
        c: &str,
        timeout: Duration,
    ) -> Result<Session, Error> {
        Session::new(peer, Security::Community(v, c.as_bytes().to_vec()), timeout)
    }

    /// A v3 session as `user`.
    pub fn v3(peer: SocketAddr, user: User, timeout: Duration) -> Result<Session, Error> {
        Session::new(peer, Security::V3(Box::new(V3State::new(user))), timeout)
    }

    /// The v3 state (an error for a community session).
    pub fn v3_state(&mut self) -> Result<&mut V3State, Error> {
        match &mut self.security {
            Security::V3(s) => Ok(s),
            Security::Community(..) => Err(Error::Usage("not a v3 session".into())),
        }
    }

    /// The version spoken.
    pub fn version(&self) -> Version {
        match &self.security {
            Security::Community(v, _) => *v,
            Security::V3(_) => Version::V3,
        }
    }

    fn take_id(&mut self) -> i32 {
        self.next_id = if self.next_id >= i32::MAX - 1 {
            1
        } else {
            self.next_id + 1
        };
        self.next_id
    }

    /// Sends bytes as they are.
    pub fn send_raw(&self, b: &[u8]) -> Result<(), Error> {
        self.sock.send_to(b, self.peer)?;
        Ok(())
    }

    /// The next datagram from the agent within `wait`, if any.
    pub fn recv_raw(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, Error> {
        let end = Instant::now() + wait;
        let mut buf = vec![0u8; 65536];
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            self.sock.set_read_timeout(Some(left))?;
            match self.sock.recv_from(&mut buf) {
                Ok((n, from)) if from == self.peer => {
                    self.last_len = n;
                    return Ok(Some(buf[..n].to_vec()));
                }
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    return Ok(None);
                }
                // A port unreachable from an earlier send (Windows reports it here).
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// A `GetRequest`.
    pub fn get(&mut self, oids: &[Oid]) -> Result<Pdu, Error> {
        self.request(
            PduKind::Get,
            oids.iter().map(|o| (o.clone(), Value::Null)).collect(),
        )
    }

    /// A `GetNextRequest`.
    pub fn get_next(&mut self, oids: &[Oid]) -> Result<Pdu, Error> {
        self.request(
            PduKind::GetNext,
            oids.iter().map(|o| (o.clone(), Value::Null)).collect(),
        )
    }

    /// A `GetBulkRequest`.
    pub fn get_bulk(
        &mut self,
        non_repeaters: i64,
        max_reps: i64,
        oids: &[Oid],
    ) -> Result<Pdu, Error> {
        let mut p = Pdu::bulk(0, non_repeaters, max_reps, oids);
        p.request_id = self.take_id();
        self.exchange(&p)
    }

    /// A `SetRequest`.
    pub fn set(&mut self, vbs: Vec<(Oid, Value)>) -> Result<Pdu, Error> {
        self.request(PduKind::Set, vbs)
    }

    /// One value by `GetRequest`: an error unless the answer is `noError`.
    pub fn get_one(&mut self, oid: &Oid) -> Result<Value, Error> {
        let p = self.get(std::slice::from_ref(oid))?;
        if p.error_status != 0 {
            return Err(Error::Check(format!(
                "get {oid}: {}",
                crate::wire::status::name(p.error_status)
            )));
        }
        p.varbinds
            .into_iter()
            .next()
            .map(|(_, v)| v)
            .ok_or_else(|| Error::Protocol(format!("get {oid}: no binding")))
    }

    /// A request of `kind` with these bindings: the Response.
    pub fn request(&mut self, kind: PduKind, vbs: Vec<(Oid, Value)>) -> Result<Pdu, Error> {
        let p = Pdu {
            kind,
            request_id: self.take_id(),
            error_status: 0,
            error_index: 0,
            varbinds: vbs,
        };
        self.exchange(&p)
    }

    /// Sends a PDU and waits for its Response (a Report is an error).
    pub fn exchange(&mut self, p: &Pdu) -> Result<Pdu, Error> {
        if matches!(self.security, Security::V3(_)) {
            self.exchange_v3(p)
        } else {
            self.exchange_community(p)
        }
    }

    /// Sends a PDU that is not answered (a trap).
    pub fn send_pdu(&mut self, p: Pdu) -> Result<(), Error> {
        match &self.security {
            Security::Community(v, c) => {
                let b = msg::encode(&Message::Community {
                    version: *v,
                    community: c.clone(),
                    pdu: p,
                })?;
                self.send_raw(&b)
            }
            Security::V3(_) => {
                let (b, _) = self.seal_v3(p, false)?;
                self.send_raw(&b)
            }
        }
    }

    fn exchange_community(&mut self, p: &Pdu) -> Result<Pdu, Error> {
        let Security::Community(v, c) = &self.security else {
            unreachable!()
        };
        let b = msg::encode(&Message::Community {
            version: *v,
            community: c.clone(),
            pdu: p.clone(),
        })?;
        let mut last_err = None;
        for _ in 0..=self.retries {
            self.send_raw(&b)?;
            let end = Instant::now() + self.timeout;
            while let Some(r) = self.recv_raw(end.saturating_duration_since(Instant::now()))? {
                match msg::decode(&r) {
                    Ok(Message::Community { pdu, .. })
                        if pdu.request_id == p.request_id && pdu.kind == PduKind::Response =>
                    {
                        return Ok(pdu);
                    }
                    Ok(_) => {}
                    // Kept: it is the error when nothing better comes.
                    Err(e) => last_err = Some(e),
                }
            }
        }
        Err(last_err.unwrap_or(Error::Timeout(self.timeout)))
    }

    /// Discovers the agent's engine (RFC 3414 4): the engine and the Report.
    pub fn discover(&mut self) -> Result<(Engine, Pdu), Error> {
        let msg_id = i64::from(self.take_id());
        let request_id = self.take_id();
        let max_size = self.v3_state()?.max_size;
        let m = Message::V3(V3Message {
            msg_id,
            max_size,
            flags: secure::REPORTABLE,
            security_model: 3,
            usm: UsmParams::default(),
            scoped: Scoped::Plain(ScopedPdu {
                context_engine_id: Vec::new(),
                context_name: Vec::new(),
                pdu: Pdu::request(PduKind::Get, request_id, &[]),
            }),
        });
        let b = msg::encode(&m)?;
        for _ in 0..=self.retries {
            self.send_raw(&b)?;
            let end = Instant::now() + self.timeout;
            while let Some(r) = self.recv_raw(end.saturating_duration_since(Instant::now()))? {
                let Ok(o) = secure::open(&r, &mut |_, _| None) else {
                    continue;
                };
                if o.msg.msg_id != msg_id {
                    continue;
                }
                if o.scoped.pdu.kind != PduKind::Report {
                    return Err(Error::Protocol(format!(
                        "discovery answered with {}",
                        o.scoped.pdu.kind.name()
                    )));
                }
                let e = Engine {
                    id: o.msg.usm.engine_id.clone(),
                    boots: o.msg.usm.boots,
                    time: o.msg.usm.time,
                    at: Instant::now(),
                };
                self.v3_state()?.engine = Some(e.clone());
                return Ok((e, o.scoped.pdu));
            }
        }
        Err(Error::Timeout(self.timeout))
    }

    /// Seals a PDU for the agent: the bytes and the msgID.
    fn seal_v3(&mut self, p: Pdu, reportable: bool) -> Result<(Vec<u8>, i64), Error> {
        let msg_id = i64::from(self.take_id());
        self.salt = self.salt.wrapping_add(1);
        let salt = self.salt;
        let st = self.v3_state()?;
        let engine = st
            .engine
            .clone()
            .ok_or_else(|| Error::Protocol("no engine".into()))?;
        let engine_id = st
            .engine_override
            .clone()
            .unwrap_or_else(|| engine.id.clone());
        let keys = st.keys_for(&engine_id);
        let o = Outgoing {
            user: &st.user,
            keys: &keys,
            level: st.level,
            user_name: st.user.name.as_bytes().to_vec(),
            engine_id: engine_id.clone(),
            boots: engine.boots,
            time: (engine.now() + st.time_offset).max(0),
            msg_id,
            max_size: st.max_size,
            reportable,
            salt,
            privacy_override: st.privacy_override.clone(),
        };
        let scoped = ScopedPdu {
            context_engine_id: engine_id,
            context_name: st.context.clone(),
            pdu: p,
        };
        Ok((secure::seal(&o, &scoped)?, msg_id))
    }

    fn exchange_v3(&mut self, p: &Pdu) -> Result<Pdu, Error> {
        if self.v3_state()?.engine.is_none() {
            self.discover()?;
        }
        let mut resynced = false;
        loop {
            let (b, msg_id) = self.seal_v3(p.clone(), true)?;
            match self.wait_v3(&b, msg_id, p.request_id)? {
                Ok(pdu) => return Ok(pdu),
                Err((report, usm)) => {
                    let oid = report
                        .varbinds
                        .first()
                        .map(|(o, _)| o.clone())
                        .unwrap_or_default();
                    let st = self.v3_state()?;
                    if oid.arcs() == stats::NOT_IN_TIME_WINDOWS && st.resync && !resynced {
                        st.engine = Some(Engine {
                            id: usm.engine_id.clone(),
                            boots: usm.boots,
                            time: usm.time,
                            at: Instant::now(),
                        });
                        st.time_offset = 0;
                        resynced = true;
                        continue;
                    }
                    let value = report
                        .varbinds
                        .into_iter()
                        .next()
                        .map_or(Value::Null, |(_, v)| v);
                    return Err(Error::Report { oid, value });
                }
            }
        }
    }

    /// Sends `b` and waits: the Response, or a Report with its USM parameters.
    fn wait_v3(
        &mut self,
        b: &[u8],
        msg_id: i64,
        request_id: i32,
    ) -> Result<Result<Pdu, (Pdu, UsmParams)>, Error> {
        let mut last_err = None;
        for _ in 0..=self.retries {
            self.send_raw(b)?;
            let end = Instant::now() + self.timeout;
            while let Some(r) = self.recv_raw(end.saturating_duration_since(Instant::now()))? {
                let st = self.v3_state()?;
                let user = st.user.clone();
                let mut keys = st.keys_override.clone();
                let cached = st.keys.clone();
                let got = secure::open(&r, &mut |name, engine| {
                    if name != user.name.as_bytes() {
                        return None;
                    }
                    let k = keys.take().or_else(|| match &cached {
                        Some((e, k)) if e == engine => Some(k.clone()),
                        _ => Some(user.keys(engine)),
                    })?;
                    Some((user.clone(), k))
                });
                let o = match got {
                    Ok(o) => o,
                    Err(e) => {
                        last_err = Some(e);
                        continue;
                    }
                };
                if o.msg.msg_id != msg_id {
                    continue;
                }
                match o.scoped.pdu.kind {
                    PduKind::Report => return Ok(Err((o.scoped.pdu, o.msg.usm))),
                    PduKind::Response if o.scoped.pdu.request_id == request_id => {
                        return Ok(Ok(o.scoped.pdu));
                    }
                    _ => {}
                }
            }
        }
        Err(last_err.unwrap_or(Error::Timeout(self.timeout)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_forms() {
        assert_eq!(resolve("127.0.0.1", 161).unwrap().port(), 161);
        assert_eq!(resolve("127.0.0.1:1161", 161).unwrap().port(), 1161);
        assert_eq!(resolve("::1", 161).unwrap().port(), 161);
        assert_eq!(resolve("[::1]:99", 161).unwrap().port(), 99);
    }
}
