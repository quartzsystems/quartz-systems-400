// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A minimal responder on the crate's own codecs (not the agent): a
//! fixed table, communities `public` (read) and `private` (write), three
//! v3 users, and what it was sent.

use std::collections::BTreeMap;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::engine::EngineId;
use crate::msg::{CommunityMessage, Message, V3Message, Version, peek_version};
use crate::oid::Oid;
use crate::pdu::{AnyPdu, ErrorStatus, Pdu, PduType};
use crate::usm::{
    AuthProtocol, EngineState, InError, PrivProtocol, Role, Salt, TimeCache, UsmParams, UsmUser,
    process_incoming,
};
use crate::value::{Value, VarBind};

pub const MD5_DES: &[u8] = b"md5des";
pub const SHA_AES: &[u8] = b"shaaes";
pub const PLAIN: &[u8] = b"plain";

/// The v3 users, keys localized to `engine`.
pub fn user(name: &[u8], engine: &[u8]) -> Option<UsmUser> {
    match name {
        MD5_DES => UsmUser::from_passwords(
            name,
            Some((AuthProtocol::Md5, b"md5password")),
            Some((PrivProtocol::Des, b"despassword")),
            engine,
        )
        .ok(),
        SHA_AES => UsmUser::from_passwords(
            name,
            Some((AuthProtocol::Sha256, b"shapassword")),
            Some((PrivProtocol::Aes256, b"aespassword")),
            engine,
        )
        .ok(),
        PLAIN => Some(UsmUser::no_auth(name)),
        _ => None,
    }
}

pub struct State {
    pub mib: BTreeMap<Oid, Value>,
    pub engine: EngineId,
    pub boots: u32,
    pub started: Instant,
    pub stats: [u32; 6],
    pub received: Vec<AnyPdu>,
    /// Requests to drop unanswered (retries).
    pub drop: u32,
}

pub struct Responder {
    pub addr: SocketAddr,
    pub state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Responder {
    pub fn start(bind: &str) -> Option<Self> {
        let sock = UdpSocket::bind(bind).ok()?;
        sock.set_read_timeout(Some(Duration::from_millis(20)))
            .ok()?;
        let addr = sock.local_addr().ok()?;
        let mut mib = BTreeMap::new();
        for (i, v) in [
            Value::text("QS/400 test responder"),
            Value::ObjectId(Oid::from_slice(crate::oid::arcs::QS400)),
            Value::TimeTicks(4200),
            Value::text("ops"),
            Value::text("qs400"),
            Value::text("lab"),
            Value::Integer(72),
        ]
        .into_iter()
        .enumerate()
        {
            let n = u32::try_from(i).unwrap() + 1;
            mib.insert(Oid::from_slice(&[1, 3, 6, 1, 2, 1, 1, n, 0]), v);
        }
        for i in 1..=20u32 {
            mib.insert(
                Oid::from_slice(&[1, 3, 6, 1, 2, 1, 2, 2, 1, 1, i]),
                Value::Integer(i32::try_from(i).unwrap()),
            );
            mib.insert(
                Oid::from_slice(&[1, 3, 6, 1, 2, 1, 2, 2, 1, 10, i]),
                Value::Counter32(i * 1000),
            );
        }
        let state = Arc::new(Mutex::new(State {
            mib,
            engine: EngineId::qs400("TEST01"),
            boots: 1,
            started: Instant::now(),
            stats: [0; 6],
            received: Vec::new(),
            drop: 0,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let (s2, st2) = (state.clone(), stop.clone());
        let thread = std::thread::spawn(move || serve(&sock, &s2, &st2));
        Some(Self {
            addr,
            state,
            stop,
            thread: Some(thread),
        })
    }

    /// A restart: boots one more, time from 0.
    pub fn reboot(&self) {
        let mut s = self.state.lock().unwrap();
        s.boots += 1;
        s.started = Instant::now();
    }
}

impl Drop for Responder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn serve(sock: &UdpSocket, state: &Mutex<State>, stop: &AtomicBool) {
    let mut buf = vec![0u8; 65_536];
    let mut salt = Salt::starting(1, 7);
    let mut cache = TimeCache::new();
    while !stop.load(Ordering::Relaxed) {
        let Ok((n, from)) = sock.recv_from(&mut buf) else {
            continue;
        };
        let mut st = state.lock().unwrap();
        if st.drop > 0 {
            st.drop -= 1;
            continue;
        }
        let out = answer(&buf[..n], &mut st, &mut salt, &mut cache);
        drop(st);
        if let Some(out) = out {
            let _ = sock.send_to(&out, from);
        }
    }
}

fn answer(raw: &[u8], st: &mut State, salt: &mut Salt, cache: &mut TimeCache) -> Option<Vec<u8>> {
    if peek_version(raw).ok()? == Version::V3 {
        answer_v3(raw, st, salt, cache)
    } else {
        {
            let Message::Community(m) = Message::decode(raw).ok()? else {
                return None;
            };
            let write = m.community == b"private";
            if !write && m.community != b"public" {
                return None;
            }
            let p = match m.pdu {
                AnyPdu::Pdu(p) => p,
                t @ AnyPdu::TrapV1(_) => {
                    st.received.push(t);
                    return None;
                }
            };
            let resp = handle(p, m.version == Version::V1, write, st)?;
            Some(
                CommunityMessage {
                    version: m.version,
                    community: m.community,
                    pdu: resp.into(),
                }
                .encode(),
            )
        }
    }
}

fn answer_v3(
    raw: &[u8],
    st: &mut State,
    salt: &mut Salt,
    cache: &mut TimeCache,
) -> Option<Vec<u8>> {
    let local = EngineState {
        id: st.engine.as_bytes().to_vec(),
        boots: st.boots,
        time: u32::try_from(st.started.elapsed().as_secs()).unwrap(),
    };
    // A message naming another engine is a trap from it.
    let (m, off) = V3Message::decode_with_offset(raw).ok()?;
    let (p, _) = UsmParams::decode(&m.security_parameters, off).ok()?;
    let role = if p.engine_id.is_empty() || p.engine_id == local.id {
        Role::Authoritative
    } else {
        Role::NonAuthoritative(cache)
    };
    let lookup = |e: &[u8], n: &[u8]| user(n, e);
    match process_incoming(raw, &local, &lookup, role) {
        Ok(inc) => {
            let pdu = inc.scoped.pdu.clone();
            let resp = handle(pdu, false, true, st)?;
            inc.respond(resp, &local, 65_507, salt).ok()
        }
        Err(InError::Usm(f)) => {
            let i = match f.error.stats_oid().arcs()[9] {
                n @ 1..=6 => usize::try_from(n).unwrap() - 1,
                _ => return None,
            };
            st.stats[i] += 1;
            f.report(st.stats[i], &local, 65_507, salt)
        }
        Err(InError::Msg(_)) => None,
    }
}

fn handle(p: Pdu, v1: bool, write: bool, st: &mut State) -> Option<Pdu> {
    let id = p.request_id;
    let mut out = Vec::new();
    let v1_error = |i: usize| {
        Some(Pdu::response(
            id,
            ErrorStatus::NoSuchName,
            i32::try_from(i + 1).unwrap(),
            p.varbinds.clone(),
        ))
    };
    let next = |o: &Oid, st: &State| {
        st.mib
            .range((
                std::ops::Bound::Excluded(o.clone()),
                std::ops::Bound::Unbounded,
            ))
            .next()
            .map(|(k, v)| VarBind::new(k.clone(), v.clone()))
    };
    match p.kind {
        PduType::Get => {
            for (i, vb) in p.varbinds.iter().enumerate() {
                match st.mib.get(&vb.oid) {
                    Some(v) => out.push(VarBind::new(vb.oid.clone(), v.clone())),
                    None if v1 => return v1_error(i),
                    None => out.push(VarBind::new(vb.oid.clone(), Value::NoSuchObject)),
                }
            }
        }
        PduType::GetNext => {
            for (i, vb) in p.varbinds.iter().enumerate() {
                match next(&vb.oid, st) {
                    Some(n) => out.push(n),
                    None if v1 => return v1_error(i),
                    None => out.push(VarBind::new(vb.oid.clone(), Value::EndOfMibView)),
                }
            }
        }
        PduType::GetBulk => {
            let n = (p.non_repeaters() as usize).min(p.varbinds.len());
            for vb in &p.varbinds[..n] {
                out.push(
                    next(&vb.oid, st).unwrap_or(VarBind::new(vb.oid.clone(), Value::EndOfMibView)),
                );
            }
            let mut last: Vec<Oid> = p.varbinds[n..].iter().map(|v| v.oid.clone()).collect();
            for _ in 0..p.max_repetitions() {
                for o in &mut last {
                    let vb = next(o, st).unwrap_or(VarBind::new(o.clone(), Value::EndOfMibView));
                    o.clone_from(&vb.oid);
                    out.push(vb);
                }
            }
        }
        PduType::Set => {
            if !write {
                return Some(Pdu::response(
                    id,
                    ErrorStatus::NoAccess.min_v1(v1),
                    1,
                    p.varbinds,
                ));
            }
            for (i, vb) in p.varbinds.iter().enumerate() {
                if !st.mib.contains_key(&vb.oid) {
                    let s = if v1 {
                        ErrorStatus::NoSuchName
                    } else {
                        ErrorStatus::NotWritable
                    };
                    return Some(Pdu::response(
                        id,
                        s,
                        i32::try_from(i + 1).unwrap(),
                        p.varbinds,
                    ));
                }
            }
            for vb in &p.varbinds {
                st.mib.insert(vb.oid.clone(), vb.value.clone());
            }
            out = p.varbinds.clone();
        }
        PduType::Inform => {
            st.received.push(p.clone().into());
            out = p.varbinds.clone();
        }
        PduType::TrapV2 => {
            st.received.push(p.into());
            return None;
        }
        _ => return None,
    }
    Some(Pdu::response(id, ErrorStatus::NoError, 0, out))
}

trait MinV1 {
    fn min_v1(self, v1: bool) -> Self;
}

impl MinV1 for ErrorStatus {
    fn min_v1(self, v1: bool) -> Self {
        if v1 { self.to_v1() } else { self }
    }
}
