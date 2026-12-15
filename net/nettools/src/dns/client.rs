// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Asking a name server: one query over UDP with retries, over TCP when
//! the answer is truncated or TCP is asked for, server after server;
//! zone transfers over TCP; the search list. The sockets are the
//! standard library's, so the same code runs in a job and in the host
//! tests against [`super::server`].

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

use thiserror::Error;

use super::name::Name;
use super::types::{rcode, rtype};
use super::wire::{Message, WireError};

/// Why no answer came.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ClientError {
    /// No server to ask.
    #[error("no name server is configured")]
    NoServers,
    /// Every server was tried and none answered in time.
    #[error("connection timed out; no servers could be reached")]
    TimedOut,
    /// A socket call failed.
    #[error("{0}")]
    Io(String),
    /// The answer could not be read.
    #[error("the answer could not be read: {0}")]
    Wire(#[from] WireError),
    /// A zone transfer ended before its closing SOA.
    #[error("the transfer ended early")]
    Incomplete,
}

/// How to ask.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Options {
    /// The servers, in the order they are tried.
    pub servers: Vec<SocketAddr>,
    /// Over TCP from the start.
    pub tcp: bool,
    /// Keep a truncated UDP answer instead of asking again over TCP.
    pub ignore_truncation: bool,
    /// How long to wait for each answer.
    pub timeout: Duration,
    /// UDP tries per server.
    pub tries: u32,
    /// The local address to send from.
    pub source: Option<IpAddr>,
    /// On `SERVFAIL`, `REFUSED` or `NOTIMP` ask the next server.
    pub next_on_failure: bool,
    /// Keep an answer that does not read completely.
    pub best_effort: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            servers: Vec::new(),
            tcp: false,
            ignore_truncation: false,
            timeout: Duration::from_secs(5),
            tries: 3,
            source: None,
            next_on_failure: false,
            best_effort: false,
        }
    }
}

/// An answer and how it came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exchange {
    /// The answer.
    pub answer: Message,
    /// Its bytes.
    pub bytes: Vec<u8>,
    /// The server that answered.
    pub server: SocketAddr,
    /// Over TCP.
    pub tcp: bool,
    /// From sending to the answer.
    pub elapsed: Duration,
    /// A part of the answer that did not read (best effort).
    pub damage: Option<WireError>,
}

/// A query identifier from the system's random source.
#[must_use]
pub fn new_id() -> u16 {
    let mut h = RandomState::new().build_hasher();
    h.write_u64(u64::from(std::process::id()));
    u16::try_from(h.finish() & 0xffff).unwrap_or(0)
}

fn io(e: &std::io::Error) -> ClientError {
    ClientError::Io(e.to_string())
}

fn is_timeout(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    )
}

/// Whether `ans` answers the query `q` (identifier, response bit and
/// question).
fn matches(q: &[u8], ans: &[u8]) -> bool {
    ans.len() >= 12
        && q.len() >= 12
        && ans[..2] == q[..2]
        && ans[2] & 0x80 != 0
        && Message::parse_best_effort(q)
            .ok()
            .zip(Message::parse_best_effort(ans).ok())
            .is_none_or(|((a, _), (b, _))| {
                b.questions.is_empty()
                    || a.questions.first().is_some_and(|x| {
                        b.questions
                            .first()
                            .is_some_and(|y| x.qtype == y.qtype && x.name.eq_ignore_case(&y.name))
                    })
            })
}

fn read(
    bytes: Vec<u8>,
    best_effort: bool,
) -> Result<(Message, Vec<u8>, Option<WireError>), ClientError> {
    match Message::parse(&bytes) {
        Ok(m) => Ok((m, bytes, None)),
        Err(e) if best_effort => {
            let (m, _) = Message::parse_best_effort(&bytes)?;
            Ok((m, bytes, Some(e)))
        }
        Err(e) => Err(e.into()),
    }
}

/// Send `query` (a whole message in wire form) and take the answer.
pub fn exchange(query: &[u8], o: &Options) -> Result<Exchange, ClientError> {
    if o.servers.is_empty() {
        return Err(ClientError::NoServers);
    }
    let mut last = ClientError::TimedOut;
    let mut failed: Option<Exchange> = None;
    for server in &o.servers {
        let got = if o.tcp {
            tcp_once(query, *server, o)
        } else {
            udp(query, *server, o)
        };
        match got {
            Ok(x) => {
                let rc = x.answer.rcode();
                if o.next_on_failure
                    && matches!(rc, rcode::SERVFAIL | rcode::REFUSED | rcode::NOTIMP)
                {
                    failed.get_or_insert(x);
                    continue;
                }
                return Ok(x);
            }
            Err(e @ ClientError::Wire(_)) => last = e,
            Err(e) => {
                if !matches!(last, ClientError::Wire(_)) {
                    last = e;
                }
            }
        }
    }
    failed.ok_or(last)
}

fn bind_udp(server: SocketAddr, source: Option<IpAddr>) -> Result<UdpSocket, ClientError> {
    let local = match (source, server) {
        (Some(a), _) => SocketAddr::new(a, 0),
        (None, SocketAddr::V4(_)) => SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0),
        (None, SocketAddr::V6(_)) => SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0),
    };
    UdpSocket::bind(local).map_err(|e| io(&e))
}

fn udp(query: &[u8], server: SocketAddr, o: &Options) -> Result<Exchange, ClientError> {
    let sock = bind_udp(server, o.source)?;
    sock.connect(server).map_err(|e| io(&e))?;
    let mut buf = vec![0u8; 65_535];
    for _ in 0..o.tries.max(1) {
        let start = Instant::now();
        sock.send(query).map_err(|e| io(&e))?;
        let deadline = start + o.timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            sock.set_read_timeout(Some(left)).map_err(|e| io(&e))?;
            match sock.recv(&mut buf) {
                Ok(n) => {
                    let bytes = buf[..n].to_vec();
                    if !matches(query, &bytes) {
                        continue;
                    }
                    let tc = bytes.get(2).is_some_and(|f| f & 0x02 != 0);
                    if tc && !o.ignore_truncation {
                        return tcp_once(query, server, o);
                    }
                    let (answer, bytes, damage) = read(bytes, o.best_effort)?;
                    return Ok(Exchange {
                        answer,
                        bytes,
                        server,
                        tcp: false,
                        elapsed: start.elapsed(),
                        damage,
                    });
                }
                Err(e) if is_timeout(&e) => break,
                // An ICMP refusal: this server is not listening.
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                    return Err(io(&e));
                }
                Err(e) => return Err(io(&e)),
            }
        }
    }
    Err(ClientError::TimedOut)
}

fn connect(server: SocketAddr, o: &Options) -> Result<TcpStream, ClientError> {
    let s = TcpStream::connect_timeout(&server, o.timeout).map_err(|e| {
        if is_timeout(&e) {
            ClientError::TimedOut
        } else {
            io(&e)
        }
    })?;
    s.set_read_timeout(Some(o.timeout)).map_err(|e| io(&e))?;
    s.set_write_timeout(Some(o.timeout)).map_err(|e| io(&e))?;
    Ok(s)
}

fn send_tcp(s: &mut TcpStream, query: &[u8]) -> Result<(), ClientError> {
    let len = u16::try_from(query.len()).map_err(|_| ClientError::Wire(WireError::TooLong))?;
    let mut b = len.to_be_bytes().to_vec();
    b.extend_from_slice(query);
    s.write_all(&b).map_err(|e| io(&e))
}

fn recv_tcp(s: &mut TcpStream) -> Result<Option<Vec<u8>>, ClientError> {
    let mut len = [0u8; 2];
    match s.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) if is_timeout(&e) => return Err(ClientError::TimedOut),
        Err(e) => return Err(io(&e)),
    }
    let mut body = vec![0u8; usize::from(u16::from_be_bytes(len))];
    s.read_exact(&mut body).map_err(|e| {
        if is_timeout(&e) {
            ClientError::TimedOut
        } else {
            io(&e)
        }
    })?;
    Ok(Some(body))
}

fn tcp_once(query: &[u8], server: SocketAddr, o: &Options) -> Result<Exchange, ClientError> {
    let start = Instant::now();
    let mut s = connect(server, o)?;
    send_tcp(&mut s, query)?;
    loop {
        let Some(bytes) = recv_tcp(&mut s)? else {
            return Err(ClientError::Io("the server closed the connection".into()));
        };
        if !matches(query, &bytes) {
            continue;
        }
        let (answer, bytes, damage) = read(bytes, o.best_effort)?;
        return Ok(Exchange {
            answer,
            bytes,
            server,
            tcp: true,
            elapsed: start.elapsed(),
            damage,
        });
    }
}

/// A zone transfer (`AXFR`): every message to the closing `SOA`, each
/// handed to `each` as it comes; the server and the time taken.
pub fn transfer(
    query: &[u8],
    o: &Options,
    each: &mut dyn FnMut(&Message, usize),
) -> Result<(SocketAddr, Duration, usize), ClientError> {
    let server = *o.servers.first().ok_or(ClientError::NoServers)?;
    let start = Instant::now();
    let mut s = connect(server, o)?;
    send_tcp(&mut s, query)?;
    let mut soas = 0;
    let mut messages = 0;
    loop {
        let Some(bytes) = recv_tcp(&mut s)? else {
            return Err(ClientError::Incomplete);
        };
        let m = Message::parse(&bytes)?;
        messages += 1;
        each(&m, bytes.len());
        if m.rcode() != rcode::NOERROR {
            return Ok((server, start.elapsed(), messages));
        }
        soas += m.answers.iter().filter(|r| r.rtype == rtype::SOA).count();
        if soas >= 2 {
            return Ok((server, start.elapsed(), messages));
        }
    }
}

/// The names to try for `name` with the search list: an absolute name
/// alone; one with at least `ndots` dots first as it is, then with each
/// domain; one with fewer, each domain first.
#[must_use]
pub fn candidates(name: &str, search: &[String], ndots: usize, use_search: bool) -> Vec<String> {
    if name.ends_with('.') || !use_search || search.is_empty() {
        return vec![name.trim_end_matches('.').to_string()];
    }
    let dots = name.matches('.').count();
    let with: Vec<String> = search
        .iter()
        .filter(|d| !d.is_empty())
        .map(|d| format!("{name}.{}", d.trim_end_matches('.')))
        .collect();
    let mut v = Vec::new();
    if dots >= ndots {
        v.push(name.to_string());
        v.extend(with);
    } else {
        v.extend(with);
        v.push(name.to_string());
    }
    v
}

/// The socket addresses of servers given by address.
#[must_use]
pub fn addrs(servers: &[IpAddr], port: u16) -> Vec<SocketAddr> {
    servers.iter().map(|a| SocketAddr::new(*a, port)).collect()
}

/// Ask for `name`'s records of `qtype` through the search list: the
/// first answer that is not `NXDOMAIN`, or the last one.
pub fn search(
    name: &str,
    qtype: u16,
    qclass: u16,
    search: &[String],
    ndots: usize,
    recurse: bool,
    o: &Options,
) -> Result<Exchange, ClientError> {
    let mut last = None;
    for c in candidates(name, search, ndots, true) {
        let n = Name::parse(&c)?;
        let q = Message::query(new_id(), n, qtype, qclass, recurse);
        let x = exchange(&q.encode()?, o)?;
        if x.answer.rcode() != rcode::NXDOMAIN {
            return Ok(x);
        }
        last = Some(x);
    }
    last.ok_or(ClientError::NoServers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_candidates() {
        let s = vec!["example.com".to_string(), "corp.example".to_string()];
        assert_eq!(
            candidates("www", &s, 1, true),
            ["www.example.com", "www.corp.example", "www"]
        );
        assert_eq!(candidates("a.b", &s, 1, true)[0], "a.b");
        assert_eq!(candidates("a.b.", &s, 1, true), ["a.b"]);
        assert_eq!(candidates("www", &s, 1, false), ["www"]);
    }

    #[test]
    fn no_servers() {
        assert_eq!(
            exchange(&[0; 12], &Options::default()),
            Err(ClientError::NoServers)
        );
    }
}
