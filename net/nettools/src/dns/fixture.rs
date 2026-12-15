// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A small authoritative name server for the tests and the QEMU steps:
//! zones in memory over UDP and TCP, `AXFR`, dynamic updates with
//! `TSIG`, `NXDOMAIN` and `NODATA` with the zone's `SOA`, truncation of
//! large UDP answers (so the client asks again over TCP), and names
//! under `slow.` that are never answered (time-outs).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::name::Name;
use super::tsig::Key;
use super::types::{class, opcode, rcode, rtype};
use super::wire::{Edns, Message, Rdata, Record};

/// What the server holds.
#[derive(Clone, Debug, Default)]
pub struct Data {
    /// Every record of every zone.
    pub records: Vec<Record>,
    /// The key updates must be signed with; unsigned updates are
    /// refused when there is one.
    pub update_key: Option<Key>,
}

impl Data {
    /// The zone apexes (the owners of `SOA` records).
    fn zones(&self) -> Vec<&Record> {
        self.records
            .iter()
            .filter(|r| r.rtype == rtype::SOA)
            .collect()
    }

    /// The `SOA` of the zone `n` is in.
    fn zone_of(&self, n: &Name) -> Option<Record> {
        self.zones()
            .into_iter()
            .filter(|z| n.is_subdomain_of(&z.name))
            .max_by_key(|z| z.name.label_count())
            .cloned()
    }

    fn at(&self, n: &Name) -> Vec<&Record> {
        self.records
            .iter()
            .filter(|r| r.name.eq_ignore_case(n))
            .collect()
    }
}

/// The server's sample zone `example.test` with its reverse zone, as
/// the QEMU steps and the tests use it.
#[must_use]
pub fn sample() -> Data {
    let n = |s: &str| Name::parse(s).unwrap_or_default();
    let r = |o: &str, t: u16, d: Rdata| Record::new(n(o), t, 300, d);
    let soa = |z: &str| Rdata::Soa {
        mname: n(&format!("ns1.{z}")),
        rname: n(&format!("hostmaster.{z}")),
        serial: 2_026_121_501,
        refresh: 7200,
        retry: 3600,
        expire: 1_209_600,
        minimum: 300,
    };
    let big: Vec<Vec<u8>> = (0..16)
        .map(|i| format!("{i}{}", "x".repeat(99)).into_bytes())
        .collect();
    Data {
        records: vec![
            r("example.test", rtype::SOA, soa("example.test")),
            r(
                "example.test",
                rtype::NS,
                Rdata::Name(n("ns1.example.test")),
            ),
            r(
                "example.test",
                rtype::MX,
                Rdata::NumName(10, n("mail.example.test")),
            ),
            r(
                "example.test",
                rtype::TXT,
                Rdata::Strings(vec![b"v=spf1 -all".to_vec()]),
            ),
            r(
                "ns1.example.test",
                rtype::A,
                Rdata::A([192, 0, 2, 53].into()),
            ),
            r(
                "www.example.test",
                rtype::A,
                Rdata::A([192, 0, 2, 10].into()),
            ),
            r(
                "www.example.test",
                rtype::AAAA,
                Rdata::Aaaa(
                    "2001:db8::10"
                        .parse()
                        .unwrap_or(std::net::Ipv6Addr::LOCALHOST),
                ),
            ),
            r(
                "mail.example.test",
                rtype::A,
                Rdata::A([192, 0, 2, 25].into()),
            ),
            r(
                "alias.example.test",
                rtype::CNAME,
                Rdata::Name(n("www.example.test")),
            ),
            r("big.example.test", rtype::TXT, Rdata::Strings(big)),
            r(
                "_ldap._tcp.example.test",
                rtype::SRV,
                Rdata::Srv {
                    priority: 0,
                    weight: 5,
                    port: 389,
                    target: n("www.example.test"),
                },
            ),
            r("2.0.192.in-addr.arpa", rtype::SOA, soa("example.test")),
            r(
                "10.2.0.192.in-addr.arpa",
                rtype::PTR,
                Rdata::Name(n("www.example.test")),
            ),
            r(
                "25.2.0.192.in-addr.arpa",
                rtype::PTR,
                Rdata::Name(n("mail.example.test")),
            ),
        ],
        update_key: None,
    }
}

/// A running server; it stops when dropped.
pub struct Server {
    /// The UDP and TCP address it listens on.
    pub addr: SocketAddr,
    /// What it holds (updates change it).
    pub data: Arc<Mutex<Data>>,
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl Server {
    /// Serve `data` on `bind` (port 0: any free port, the same for UDP
    /// and TCP).
    pub fn start(bind: SocketAddr, data: Data) -> std::io::Result<Self> {
        let (udp, tcp) = bind_both(bind)?;
        let addr = udp.local_addr()?;
        let data = Arc::new(Mutex::new(data));
        let stop = Arc::new(AtomicBool::new(false));
        udp.set_read_timeout(Some(Duration::from_millis(100)))?;
        tcp.set_nonblocking(true)?;
        let (d1, s1) = (data.clone(), stop.clone());
        let t1 = std::thread::spawn(move || serve_udp(&udp, &d1, &s1));
        let (d2, s2) = (data.clone(), stop.clone());
        let t2 = std::thread::spawn(move || serve_tcp(&tcp, &d2, &s2));
        Ok(Self {
            addr,
            data,
            stop,
            threads: vec![t1, t2],
        })
    }

    /// Stop and wait for the threads.
    pub fn stop(mut self) {
        self.halt();
    }

    fn halt(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.halt();
    }
}

fn bind_both(bind: SocketAddr) -> std::io::Result<(UdpSocket, TcpListener)> {
    if bind.port() != 0 {
        return Ok((UdpSocket::bind(bind)?, TcpListener::bind(bind)?));
    }
    let mut last = None;
    for _ in 0..20 {
        let udp = UdpSocket::bind(bind)?;
        match TcpListener::bind(udp.local_addr()?) {
            Ok(t) => return Ok((udp, t)),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("no port")))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn serve_udp(sock: &UdpSocket, data: &Mutex<Data>, stop: &AtomicBool) {
    let mut buf = vec![0u8; 65_535];
    while !stop.load(Ordering::SeqCst) {
        let Ok((n, peer)) = sock.recv_from(&mut buf) else {
            continue;
        };
        let mut d = data.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(out) = answer(&buf[..n], &mut d, false) {
            let _ = sock.send_to(&out, peer);
        }
    }
}

fn serve_tcp(l: &TcpListener, data: &Arc<Mutex<Data>>, stop: &Arc<AtomicBool>) {
    while !stop.load(Ordering::SeqCst) {
        match l.accept() {
            Ok((s, _)) => {
                let (d, st) = (data.clone(), stop.clone());
                std::thread::spawn(move || conn(s, &d, &st));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn conn(mut s: TcpStream, data: &Mutex<Data>, stop: &AtomicBool) {
    let _ = s.set_nonblocking(false);
    let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
    while !stop.load(Ordering::SeqCst) {
        let mut len = [0u8; 2];
        match s.read_exact(&mut len) {
            Ok(()) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => return,
        }
        let mut q = vec![0u8; usize::from(u16::from_be_bytes(len))];
        if s.read_exact(&mut q).is_err() {
            return;
        }
        let outs = {
            let mut d = data.lock().unwrap_or_else(PoisonError::into_inner);
            match Message::parse(&q) {
                Ok(m) if m.questions.first().is_some_and(|x| x.qtype == rtype::AXFR) => {
                    axfr(&m, &d)
                }
                _ => answer(&q, &mut d, true).into_iter().collect(),
            }
        };
        for out in outs {
            let Ok(n) = u16::try_from(out.len()) else {
                return;
            };
            let mut b = n.to_be_bytes().to_vec();
            b.extend_from_slice(&out);
            if s.write_all(&b).is_err() {
                return;
            }
        }
    }
}

fn reply(q: &Message) -> Message {
    let mut m = Message {
        header: q.header,
        questions: q.questions.clone(),
        ..Message::default()
    };
    m.header.qr = true;
    m.header.ra = false;
    m.header.tc = false;
    m.header.ad = false;
    m
}

fn edns_reply(q: &Message, m: &mut Message) {
    if let Some(e) = q.edns() {
        let mut opts = Vec::new();
        if e.options
            .iter()
            .any(|(c, _)| *c == super::types::ednsopt::NSID)
        {
            opts.push((super::types::ednsopt::NSID, b"fixture".to_vec()));
        }
        m.additional.push(
            Edns {
                udp_size: 1232,
                dnssec_ok: e.dnssec_ok,
                options: opts,
                ..Edns::default()
            }
            .record(),
        );
    }
}

/// The answer to a query's bytes; `None` to stay silent.
#[allow(clippy::many_single_char_names)]
fn answer(qb: &[u8], d: &mut Data, tcp: bool) -> Option<Vec<u8>> {
    let q = Message::parse(qb).ok()?;
    if q.header.qr {
        return None;
    }
    if q.header.opcode == opcode::UPDATE {
        return Some(update(qb, &q, d));
    }
    let mut m = reply(&q);
    let Some(question) = q.questions.first() else {
        m.header.rcode = 1;
        return m.encode().ok();
    };
    if question
        .name
        .labels()
        .iter()
        .any(|l| l.eq_ignore_ascii_case(b"slow"))
    {
        return None;
    }
    if q.edns().is_some_and(|e| e.version > 0) {
        m.header.rcode = u8::try_from(rcode::BADVERS & 0xf).unwrap_or(0);
        m.additional.push(
            Edns {
                udp_size: 1232,
                ext_rcode: 1,
                ..Edns::default()
            }
            .record(),
        );
        return m.encode().ok();
    }
    let Some(zone) = d.zone_of(&question.name) else {
        m.header.rcode = u8::try_from(rcode::REFUSED).unwrap_or(5);
        return m.encode().ok();
    };
    m.header.aa = true;
    let mut cur = question.name.clone();
    for _ in 0..8 {
        let own: Vec<Record> = d.at(&cur).into_iter().cloned().collect();
        if own.is_empty() {
            if m.answers.is_empty() {
                m.header.rcode = u8::try_from(rcode::NXDOMAIN).unwrap_or(3);
            }
            m.authority.push(zone.clone());
            break;
        }
        let hits: Vec<Record> = own
            .iter()
            .filter(|r| question.qtype == rtype::ANY || r.rtype == question.qtype)
            .map(|r| Record {
                name: if r.name.eq_ignore_case(&question.name) {
                    question.name.clone()
                } else {
                    r.name.clone()
                },
                ..r.clone()
            })
            .collect();
        if !hits.is_empty() {
            m.answers.extend(hits);
            break;
        }
        let Some(c) = own.iter().find(|r| r.rtype == rtype::CNAME) else {
            m.authority.push(zone.clone());
            break;
        };
        m.answers.push(c.clone());
        let Rdata::Name(t) = &c.data else { break };
        cur = t.clone();
    }
    if question.qtype == rtype::NS && m.answers.iter().any(|r| r.rtype == rtype::NS) {
        for r in m.answers.clone() {
            if let Rdata::Name(t) = &r.data {
                m.additional
                    .extend(d.at(t).into_iter().filter(|x| x.rtype == rtype::A).cloned());
            }
        }
    }
    edns_reply(&q, &mut m);
    let out = m.encode().ok()?;
    let limit = q.edns().map_or(512, |e| usize::from(e.udp_size.max(512)));
    if !tcp && out.len() > limit {
        let mut t = reply(&q);
        t.header.aa = true;
        t.header.tc = true;
        edns_reply(&q, &mut t);
        return t.encode().ok();
    }
    Some(out)
}

fn axfr(q: &Message, d: &Data) -> Vec<Vec<u8>> {
    let mut m = reply(q);
    let Some(question) = q.questions.first() else {
        return Vec::new();
    };
    let Some(soa) = d
        .zones()
        .into_iter()
        .find(|z| z.name.eq_ignore_case(&question.name))
        .cloned()
    else {
        m.header.rcode = u8::try_from(rcode::NOTAUTH).unwrap_or(9);
        return m.encode().ok().into_iter().collect();
    };
    m.header.aa = true;
    m.answers.push(soa.clone());
    m.answers.extend(
        d.records
            .iter()
            .filter(|r| r.rtype != rtype::SOA && r.name.is_subdomain_of(&soa.name))
            .filter(|r| {
                d.zone_of(&r.name)
                    .is_some_and(|z| z.name.eq_ignore_case(&soa.name))
            })
            .cloned(),
    );
    m.answers.push(soa);
    // Two messages: the first record alone, then the rest.
    let rest = m.answers.split_off(1);
    let mut second = reply(q);
    second.header.aa = true;
    second.questions.clear();
    second.answers = rest;
    [m, second].iter().filter_map(|x| x.encode().ok()).collect()
}

/// An update (RFC 2136): the key checked, the prerequisites tested,
/// the changes made, the serial raised.
fn update(qb: &[u8], q: &Message, d: &mut Data) -> Vec<u8> {
    let mut m = reply(q);
    let mut req_mac = None;
    if let Some(k) = d.update_key.clone() {
        let Ok(mac) = k.verify_request(qb, now()) else {
            m.header.rcode = u8::try_from(rcode::NOTAUTH).unwrap_or(9);
            return m.encode().unwrap_or_default();
        };
        req_mac = Some((k, mac));
    }
    let rc = apply_update(q, d);
    m.header.rcode = u8::try_from(rc).unwrap_or(2);
    match req_mac {
        Some((k, mac)) => k.sign_answer(&m, &mac, now(), 300).unwrap_or_default(),
        None => m.encode().unwrap_or_default(),
    }
}

fn apply_update(q: &Message, d: &mut Data) -> u16 {
    let Some(zq) = q.questions.first() else {
        return rcode::FORMERR;
    };
    let Some(zone) = d
        .zones()
        .into_iter()
        .find(|z| z.name.eq_ignore_case(&zq.name))
        .cloned()
    else {
        return rcode::NOTAUTH;
    };
    for p in &q.answers {
        if !p.name.is_subdomain_of(&zone.name) {
            return rcode::NOTZONE;
        }
        let at = d.at(&p.name);
        let ok = match (p.class, p.rtype) {
            (class::ANY, rtype::ANY) => !at.is_empty(),
            (class::NONE, rtype::ANY) => at.is_empty(),
            (class::ANY, t) => at.iter().any(|r| r.rtype == t),
            (class::NONE, t) => !at.iter().any(|r| r.rtype == t),
            (_, t) => at.iter().any(|r| r.rtype == t && r.data == p.data),
        };
        if !ok {
            return match (p.class, p.rtype) {
                (class::ANY, rtype::ANY) => rcode::NXDOMAIN,
                (class::NONE, rtype::ANY) => rcode::YXDOMAIN,
                (class::NONE, _) => rcode::YXRRSET,
                _ => rcode::NXRRSET,
            };
        }
    }
    for u in &q.authority {
        if !u.name.is_subdomain_of(&zone.name) {
            return rcode::NOTZONE;
        }
    }
    for u in &q.authority {
        match u.class {
            class::ANY if u.rtype == rtype::ANY => {
                d.records
                    .retain(|r| !r.name.eq_ignore_case(&u.name) || r.rtype == rtype::SOA);
            }
            class::ANY => d
                .records
                .retain(|r| !(r.name.eq_ignore_case(&u.name) && r.rtype == u.rtype)),
            class::NONE => d.records.retain(|r| {
                !(r.name.eq_ignore_case(&u.name) && r.rtype == u.rtype && r.data == u.data)
            }),
            _ => {
                let dup = d.records.iter().any(|r| {
                    r.name.eq_ignore_case(&u.name) && r.rtype == u.rtype && r.data == u.data
                });
                if !dup {
                    d.records.push(u.clone());
                }
            }
        }
    }
    if !q.authority.is_empty() {
        for r in &mut d.records {
            if r.rtype == rtype::SOA
                && r.name.eq_ignore_case(&zone.name)
                && let Rdata::Soa { serial, .. } = &mut r.data
            {
                *serial = serial.wrapping_add(1);
            }
        }
    }
    rcode::NOERROR
}
