// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A tiny fake agent on loopback with fixed objects, so the client and the
//! scenarios run in CI without an agent. It follows RFC 3416 and RFC 3414
//! closely enough for every scenario to pass; it is a test double, not an
//! agent.

#![allow(dead_code, missing_docs)]

use std::collections::BTreeMap;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use snmptest::usm::{Keys, Level, User, stats};
use snmptest::wire::secure::{self, Outgoing};
use snmptest::wire::{
    Message, Oid, Pdu, PduKind, Scoped, ScopedPdu, UsmParams, V1Trap, V3Message, Value, Version,
    mib, msg, status,
};

pub const ENGINE: &[u8] = b"\x80\x00\x7e\xd9\x04fake-agent";

/// The counters the fake keeps.
#[derive(Default)]
struct Counters {
    bad_versions: u32,
    bad_communities: u32,
    parse_errs: u32,
    usm: [u32; 7],
}

struct State {
    objects: BTreeMap<Oid, Value>,
    users: Vec<(User, Keys)>,
    counters: Counters,
    start: Instant,
    port: u16,
    trap_to: Option<SocketAddr>,
}

pub struct Fake {
    pub addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn o(a: &[u32]) -> Oid {
    Oid::new(a)
}

fn s(x: &str) -> Value {
    Value::OctetString(x.as_bytes().to_vec())
}

fn objects(port: u16) -> BTreeMap<Oid, Value> {
    let mut m = BTreeMap::new();
    let mut put = |a: &[u32], v: Value| {
        m.insert(o(a), v);
    };
    put(
        mib::SYS_DESCR,
        s("fake agent for snmptest's loopback tests"),
    );
    put(
        mib::SYS_OBJECT_ID,
        Value::Oid(o(&[1, 3, 6, 1, 4, 1, 32473, 400])),
    );
    put(mib::SYS_UP_TIME, Value::TimeTicks(0));
    put(mib::SYS_CONTACT, s("nobody"));
    put(mib::SYS_NAME, s("fake"));
    put(mib::SYS_LOCATION, s("loopback"));
    put(mib::SYS_SERVICES, Value::Integer(72));
    put(
        &[1, 3, 6, 1, 2, 1, 1, 9, 1, 2, 1],
        Value::Oid(o(&[1, 3, 6, 1, 6, 3, 1])),
    );
    put(&[1, 3, 6, 1, 2, 1, 1, 9, 1, 3, 1], s("SNMPv2-MIB"));
    put(&[1, 3, 6, 1, 2, 1, 1, 9, 1, 4, 1], Value::TimeTicks(0));
    put(mib::IF_NUMBER, Value::Integer(2));
    for i in 1..=2u32 {
        let e = |c: u32| [mib::IF_ENTRY, &[c, i]].concat();
        put(&e(1), Value::Integer(i64::from(i)));
        put(&e(2), s(if i == 1 { "lo" } else { "eth0" }));
        put(&e(3), Value::Integer(if i == 1 { 24 } else { 6 }));
        put(&e(4), Value::Integer(1500));
        put(&e(5), Value::Gauge32(1_000_000_000));
        put(&e(6), Value::OctetString(vec![0, 1, 2, 3, 4, i as u8]));
        put(&e(7), Value::Integer(1));
        put(&e(8), Value::Integer(1));
        put(&e(9), Value::TimeTicks(0));
        for c in [10, 11, 13, 14, 15, 16, 17, 19, 20] {
            put(&e(c), Value::Counter32(c * 100));
        }
        let x = |c: u32| [mib::IFX_ENTRY, &[c, i]].concat();
        put(&x(1), s(if i == 1 { "lo" } else { "eth0" }));
        put(&x(6), Value::Counter64(1 << 40));
        put(&x(10), Value::Counter64(1 << 41));
        put(&x(15), Value::Gauge32(1000));
    }
    put(&[1, 3, 6, 1, 2, 1, 4, 1, 0], Value::Integer(2));
    put(&[1, 3, 6, 1, 2, 1, 4, 2, 0], Value::Integer(64));
    put(&[1, 3, 6, 1, 2, 1, 4, 3, 0], Value::Counter32(5));
    put(
        &[1, 3, 6, 1, 2, 1, 4, 20, 1, 1, 127, 0, 0, 1],
        Value::IpAddress([127, 0, 0, 1]),
    );
    put(
        &[1, 3, 6, 1, 2, 1, 4, 20, 1, 2, 127, 0, 0, 1],
        Value::Integer(1),
    );
    put(&[1, 3, 6, 1, 2, 1, 6, 1, 0], Value::Integer(1));
    put(&[1, 3, 6, 1, 2, 1, 6, 5, 0], Value::Counter32(3));
    put(&[1, 3, 6, 1, 2, 1, 6, 9, 0], Value::Gauge32(0));
    put(
        &[1, 3, 6, 1, 2, 1, 6, 13, 1, 1, 0, 0, 0, 0, 22, 0, 0, 0, 0, 0],
        Value::Integer(2),
    );
    put(&[1, 3, 6, 1, 2, 1, 7, 1, 0], Value::Counter32(9));
    let p = u32::from(port);
    put(
        &[1, 3, 6, 1, 2, 1, 7, 5, 1, 1, 127, 0, 0, 1, p],
        Value::IpAddress([127, 0, 0, 1]),
    );
    put(
        &[1, 3, 6, 1, 2, 1, 7, 5, 1, 2, 127, 0, 0, 1, p],
        Value::Integer(i64::from(p)),
    );
    put(mib::SNMP_IN_BAD_VERSIONS, Value::Counter32(0));
    put(mib::SNMP_IN_BAD_COMMUNITY_NAMES, Value::Counter32(0));
    put(mib::SNMP_IN_ASN_PARSE_ERRS, Value::Counter32(0));
    put(mib::HR_SYSTEM_UPTIME, Value::TimeTicks(0));
    let st = |c: u32| [mib::HR_STORAGE_TABLE, &[1, c, 1]].concat();
    put(&st(1), Value::Integer(1));
    put(&st(2), Value::Oid(o(&[1, 3, 6, 1, 2, 1, 25, 2, 1, 2])));
    put(&st(3), s("Main storage"));
    put(&st(4), Value::Integer(4096));
    put(&st(5), Value::Integer(1000));
    put(&st(6), Value::Integer(10));
    for (t, n) in [
        (mib::HR_SW_RUN_TABLE, "QTMSNMP"),
        (mib::HR_SW_INSTALLED_TABLE, "QS00SS1"),
    ] {
        put(&[t, &[1, 1, 1]].concat(), Value::Integer(1));
        put(&[t, &[1, 2, 1]].concat(), s(n));
    }
    put(mib::SNMP_ENGINE_ID, Value::OctetString(ENGINE.to_vec()));
    put(mib::SNMP_ENGINE_BOOTS, Value::Integer(1));
    m
}

impl State {
    fn refresh(&mut self) {
        let t = (self.start.elapsed().as_millis() / 10) as u32;
        self.objects
            .insert(o(mib::SYS_UP_TIME), Value::TimeTicks(t));
        self.objects
            .insert(o(mib::HR_SYSTEM_UPTIME), Value::TimeTicks(t));
        let c = &self.counters;
        for (a, n) in [
            (mib::SNMP_IN_BAD_VERSIONS, c.bad_versions),
            (mib::SNMP_IN_BAD_COMMUNITY_NAMES, c.bad_communities),
            (mib::SNMP_IN_ASN_PARSE_ERRS, c.parse_errs),
        ] {
            self.objects.insert(o(a), Value::Counter32(n));
        }
    }

    fn time(&self) -> i64 {
        self.start.elapsed().as_secs() as i64
    }

    /// Answers a PDU.
    #[allow(clippy::too_many_lines)]
    fn answer(
        &mut self,
        p: &Pdu,
        v1: bool,
        write: bool,
        max: usize,
        fits: &dyn Fn(&Pdu) -> usize,
    ) -> Pdu {
        self.refresh();
        let mut r = Pdu {
            kind: PduKind::Response,
            request_id: p.request_id,
            error_status: 0,
            error_index: 0,
            varbinds: Vec::new(),
        };
        let visible = |v: &Value| !(v1 && matches!(v, Value::Counter64(_)));
        let next = |m: &BTreeMap<Oid, Value>, at: &Oid| {
            m.range(at.clone()..)
                .find(|(k, v)| *k > at && visible(v))
                .map(|(k, v)| (k.clone(), v.clone()))
        };
        let err = |mut r: Pdu, st: i64, i: usize| {
            r.error_status = st;
            r.error_index = i as i64 + 1;
            r.varbinds.clone_from(&p.varbinds);
            r
        };
        match p.kind {
            PduKind::Get => {
                for (i, (oid, _)) in p.varbinds.iter().enumerate() {
                    match self.objects.get(oid) {
                        Some(v) if visible(v) => r.varbinds.push((oid.clone(), v.clone())),
                        _ if v1 => return err(r, status::NO_SUCH_NAME, i),
                        _ => {
                            let parent = &oid.arcs()[..oid.arcs().len().saturating_sub(1)];
                            let obj = self.objects.keys().any(|k| {
                                k.arcs().len() == oid.arcs().len() && k.starts_with(parent)
                            });
                            r.varbinds.push((
                                oid.clone(),
                                if obj {
                                    Value::NoSuchInstance
                                } else {
                                    Value::NoSuchObject
                                },
                            ));
                        }
                    }
                }
            }
            PduKind::GetNext => {
                for (i, (oid, _)) in p.varbinds.iter().enumerate() {
                    match next(&self.objects, oid) {
                        Some(x) => r.varbinds.push(x),
                        None if v1 => return err(r, status::NO_SUCH_NAME, i),
                        None => r.varbinds.push((oid.clone(), Value::EndOfMibView)),
                    }
                }
            }
            PduKind::GetBulk => {
                let n = (p.error_status.max(0) as usize).min(p.varbinds.len());
                let m = p.error_index.max(0) as usize;
                for (oid, _) in &p.varbinds[..n] {
                    r.varbinds.push(
                        next(&self.objects, oid).unwrap_or((oid.clone(), Value::EndOfMibView)),
                    );
                }
                let mut at: Vec<Oid> = p.varbinds[n..].iter().map(|(o, _)| o.clone()).collect();
                'reps: for _ in 0..m {
                    if at.is_empty() {
                        break;
                    }
                    let mut all_end = true;
                    for a in &mut at {
                        let x = next(&self.objects, a).unwrap_or((a.clone(), Value::EndOfMibView));
                        if x.1 != Value::EndOfMibView {
                            all_end = false;
                        }
                        *a = x.0.clone();
                        r.varbinds.push(x);
                        if fits(&r) > max {
                            r.varbinds.pop();
                            break 'reps;
                        }
                    }
                    if all_end {
                        break;
                    }
                }
            }
            PduKind::Set => {
                for (i, (oid, v)) in p.varbinds.iter().enumerate() {
                    let writable =
                        oid.arcs() == mib::SYS_CONTACT || oid.arcs() == mib::SYS_LOCATION;
                    if !write {
                        return err(
                            r,
                            if v1 {
                                status::NO_SUCH_NAME
                            } else {
                                status::NO_ACCESS
                            },
                            i,
                        );
                    }
                    if !writable {
                        return err(
                            r,
                            if v1 {
                                status::NO_SUCH_NAME
                            } else {
                                status::NOT_WRITABLE
                            },
                            i,
                        );
                    }
                    if !matches!(v, Value::OctetString(_)) {
                        return err(
                            r,
                            if v1 {
                                status::BAD_VALUE
                            } else {
                                status::WRONG_TYPE
                            },
                            i,
                        );
                    }
                }
                for (oid, v) in &p.varbinds {
                    self.objects.insert(oid.clone(), v.clone());
                }
                r.varbinds.clone_from(&p.varbinds);
            }
            _ => {}
        }
        if fits(&r) > max {
            r.error_status = status::TOO_BIG;
            r.error_index = 0;
            r.varbinds.clear();
        }
        r
    }
}

impl Fake {
    /// Starts the fake with these users (keys made once, here).
    pub fn start(users: &[User], trap_to: Option<SocketAddr>) -> Fake {
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = sock.local_addr().unwrap();
        let st = State {
            objects: objects(addr.port()),
            users: users.iter().map(|u| (u.clone(), u.keys(ENGINE))).collect(),
            counters: Counters::default(),
            start: Instant::now()
                .checked_sub(Duration::from_secs(5))
                .unwrap_or_else(Instant::now),
            port: addr.port(),
            trap_to,
        };
        let state = Arc::new(Mutex::new(st));
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        sock.set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let thread = std::thread::spawn(move || {
            let mut buf = vec![0u8; 65536];
            while !stop2.load(Ordering::Relaxed) {
                let Ok((n, from)) = sock.recv_from(&mut buf) else {
                    continue;
                };
                let mut st = state.lock().unwrap();
                if let Some(out) = handle(&mut st, &buf[..n], &sock) {
                    let _ = sock.send_to(&out, from);
                }
            }
        });
        Fake {
            addr,
            stop,
            thread: Some(thread),
        }
    }
}

fn handle(st: &mut State, b: &[u8], sock: &UdpSocket) -> Option<Vec<u8>> {
    let Some(v) = msg::peek_version(b) else {
        st.counters.parse_errs += 1;
        return None;
    };
    if ![0, 1, 3].contains(&v) {
        st.counters.bad_versions += 1;
        return None;
    }
    let Ok(m) = msg::decode(b) else {
        st.counters.parse_errs += 1;
        return None;
    };
    match m {
        Message::Community {
            version,
            community,
            pdu,
        } => {
            if !matches!(
                pdu.kind,
                PduKind::Get | PduKind::GetNext | PduKind::GetBulk | PduKind::Set
            ) {
                return None;
            }
            let write = community == b"private";
            if community != b"public" && !write {
                st.counters.bad_communities += 1;
                send_traps(st, sock);
                return None;
            }
            let v1 = version == Version::V1;
            let enc = |p: &Pdu| {
                msg::encode(&Message::Community {
                    version,
                    community: community.clone(),
                    pdu: p.clone(),
                })
                .map_or(usize::MAX, |b| b.len())
            };
            let r = st.answer(&pdu, v1, write, 65507, &enc);
            msg::encode(&Message::Community {
                version,
                community,
                pdu: r,
            })
            .ok()
        }
        Message::V3(m) => v3(st, b, &m),
    }
}

fn report(
    st: &mut State,
    m: &V3Message,
    which: usize,
    oid: &[u32],
    user: Option<&(User, Keys)>,
) -> Option<Vec<u8>> {
    st.counters.usm[which] += 1;
    let request_id = match &m.scoped {
        Scoped::Plain(s) => s.pdu.request_id,
        Scoped::Encrypted(_) => 0,
    };
    let pdu = Pdu {
        kind: PduKind::Report,
        request_id,
        error_status: 0,
        error_index: 0,
        varbinds: vec![(o(oid), Value::Counter32(st.counters.usm[which]))],
    };
    let scoped = ScopedPdu {
        context_engine_id: ENGINE.to_vec(),
        context_name: Vec::new(),
        pdu,
    };
    if let Some((u, k)) = user {
        let out = Outgoing {
            user: u,
            keys: k,
            level: Level::AuthNoPriv,
            user_name: u.name.as_bytes().to_vec(),
            engine_id: ENGINE.to_vec(),
            boots: 1,
            time: st.time(),
            msg_id: m.msg_id,
            max_size: 65507,
            reportable: false,
            salt: 1,
            privacy_override: None,
        };
        return secure::seal(&out, &scoped).ok();
    }
    msg::encode(&Message::V3(V3Message {
        msg_id: m.msg_id,
        max_size: 65507,
        flags: 0,
        security_model: 3,
        usm: UsmParams {
            engine_id: ENGINE.to_vec(),
            boots: 1,
            time: st.time(),
            user: m.usm.user.clone(),
            ..UsmParams::default()
        },
        scoped: Scoped::Plain(scoped),
    }))
    .ok()
}

fn v3(st: &mut State, b: &[u8], m: &V3Message) -> Option<Vec<u8>> {
    if m.usm.engine_id != ENGINE {
        return report(st, m, 4, stats::UNKNOWN_ENGINE_IDS, None);
    }
    let Some(entry) = st
        .users
        .iter()
        .find(|(u, _)| u.name.as_bytes() == m.usm.user)
        .cloned()
    else {
        return report(st, m, 3, stats::UNKNOWN_USER_NAMES, None);
    };
    let (u, k) = &entry;
    let level = match m.flags & 3 {
        0 => Level::NoAuthNoPriv,
        1 => Level::AuthNoPriv,
        _ => Level::AuthPriv,
    };
    if level > u.level() {
        return report(st, m, 1, stats::UNSUPPORTED_SEC_LEVELS, None);
    }
    if level >= Level::AuthNoPriv {
        if !secure::verify(b, u, k, &m.usm.auth).unwrap_or(false) {
            return report(st, m, 5, stats::WRONG_DIGESTS, None);
        }
        if m.usm.boots != 1 || (m.usm.time - st.time()).abs() > 150 {
            return report(st, m, 2, stats::NOT_IN_TIME_WINDOWS, Some(&entry));
        }
    }
    let scoped = match &m.scoped {
        Scoped::Plain(s) if level < Level::AuthPriv => s.clone(),
        Scoped::Encrypted(ct) if level == Level::AuthPriv => {
            if m.usm.privacy.len() != 8 {
                return report(st, m, 6, stats::DECRYPTION_ERRORS, Some(&entry));
            }
            let Ok(plain) = u
                .privacy
                .decrypt(&k.privacy, 1, m.usm.time as u32, &m.usm.privacy, ct)
            else {
                return report(st, m, 6, stats::DECRYPTION_ERRORS, Some(&entry));
            };
            let Ok(s) = msg::decode_scoped(&plain) else {
                st.counters.parse_errs += 1;
                return None;
            };
            s
        }
        _ => {
            st.counters.parse_errs += 1;
            return None;
        }
    };
    let max = usize::try_from(m.max_size).unwrap_or(65507);
    let seal = |p: &Pdu, time: i64| {
        let out = Outgoing {
            user: u,
            keys: k,
            level,
            user_name: u.name.as_bytes().to_vec(),
            engine_id: ENGINE.to_vec(),
            boots: 1,
            time,
            msg_id: m.msg_id,
            max_size: 65507,
            reportable: false,
            salt: 7,
            privacy_override: None,
        };
        let sc = ScopedPdu {
            context_engine_id: ENGINE.to_vec(),
            context_name: Vec::new(),
            pdu: p.clone(),
        };
        secure::seal(&out, &sc)
    };
    let time = st.time();
    let fits = |p: &Pdu| seal(p, time).map_or(usize::MAX, |b| b.len());
    let r = st.answer(&scoped.pdu, false, true, max, &fits);
    seal(&r, time).ok()
}

/// What the fake sends when a wrong community arrives: the notifications
/// the traps suite expects.
fn send_traps(st: &mut State, sock: &UdpSocket) {
    let Some(to) = st.trap_to else { return };
    let up = (st.start.elapsed().as_millis() / 10) as u32;
    let v2 = |kind: PduKind, n: u32, id: i32| Pdu {
        kind,
        request_id: id,
        error_status: 0,
        error_index: 0,
        varbinds: vec![
            (o(mib::SYS_UP_TIME), Value::TimeTicks(up)),
            (
                o(mib::SNMP_TRAP_OID),
                Value::Oid(o(mib::SNMP_TRAPS).child(&[n])),
            ),
        ],
    };
    let community = |pdu: Pdu, version| {
        msg::encode(&Message::Community {
            version,
            community: b"public".to_vec(),
            pdu,
        })
        .unwrap()
    };
    let _ = sock.send_to(&community(v2(PduKind::Trap, 5, 1), Version::V2c), to);
    let cold = Pdu {
        kind: PduKind::V1Trap(Box::new(V1Trap {
            enterprise: o(&[1, 3, 6, 1, 4, 1, 32473, 400]),
            agent_addr: [127, 0, 0, 1],
            generic: 0,
            specific: 0,
            time_stamp: up,
        })),
        request_id: 0,
        error_status: 0,
        error_index: 0,
        varbinds: Vec::new(),
    };
    let _ = sock.send_to(&community(cold, Version::V1), to);
    let _ = sock.send_to(&community(v2(PduKind::Inform, 4, 99), Version::V2c), to);
    // linkDown as a v3 trap from this engine, by the first user that authenticates.
    if let Some((u, k)) = st
        .users
        .iter()
        .find(|(u, _)| u.level() >= Level::AuthNoPriv)
    {
        let out = Outgoing {
            user: u,
            keys: k,
            level: u.level(),
            user_name: u.name.as_bytes().to_vec(),
            engine_id: ENGINE.to_vec(),
            boots: 1,
            time: st.time(),
            msg_id: 5,
            max_size: 65507,
            reportable: false,
            salt: 3,
            privacy_override: None,
        };
        let sc = ScopedPdu {
            context_engine_id: ENGINE.to_vec(),
            context_name: Vec::new(),
            pdu: v2(PduKind::Trap, 3, 2),
        };
        let _ = sock.send_to(&secure::seal(&out, &sc).unwrap(), to);
    }
}
