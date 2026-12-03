// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A manager over UDP (IPv4 or IPv6): Get, GetNext, GetBulk and Set
//! with a timeout and retries; v1 and v2c by community, v3 as a USM user
//! with discovery and time resynchronization; walks; traps and informs.
//! Blocking, one request at a time.

mod v3;
mod walk;

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

pub use v3::{KeySource, UsmCredentials};

use crate::msg::{CommunityMessage, Message, Version};
use crate::oid::Oid;
use crate::pdu::{AnyPdu, Pdu, PduType, TrapV1};
use crate::usm::{EngineState, KeyError, SecurityLevel, UsmError};
use crate::value::VarBind;

/// How the client speaks to the peer.
#[derive(Clone, Debug)]
pub enum Security {
    /// v1 or v2c with a community.
    Community {
        /// [`Version::V1`] or [`Version::V2c`].
        version: Version,
        /// The community.
        community: Vec<u8>,
    },
    /// v3 as a USM user.
    Usm {
        /// The user and keys.
        user: UsmCredentials,
        /// The level of every request.
        level: SecurityLevel,
        /// `contextName` (empty: the default context).
        context_name: Vec<u8>,
        /// `contextEngineID`; the peer's engine ID when `None`.
        context_engine_id: Option<Vec<u8>>,
    },
}

/// Timeouts and sizes.
#[derive(Clone, Debug)]
pub struct Options {
    /// How long one attempt waits for its answer.
    pub timeout: Duration,
    /// How many times a request is sent again after a timeout.
    pub retries: u32,
    /// `msgMaxSize` sent with v3 requests.
    pub max_size: i32,
    /// The local engine a v3 trap is sent from (a trap's sender is
    /// authoritative); not needed for requests and informs.
    pub local_engine: Option<EngineState>,
}

impl Default for Options {
    /// Net-SNMP's defaults: one second, five retries.
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(1),
            retries: 5,
            max_size: i32::try_from(crate::msg::MAX_MESSAGE).unwrap_or(65_507),
            local_engine: None,
        }
    }
}

/// Why a request failed.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// The socket failed.
    #[error("the network request failed: {0}")]
    Io(#[from] io::Error),
    /// No answer after every retry.
    #[error("the agent did not answer")]
    Timeout,
    /// The request does not encode (a v1 PDU with v2 values, a v3
    /// request above the user's level).
    #[error("the request cannot be sent: {0}")]
    Request(&'static str),
    /// The agent answered with a USM Report.
    #[error("the agent refused the request: {0}")]
    Usm(UsmError),
    /// The agent answered with another Report.
    #[error("the agent reported {0}")]
    Report(Oid),
    /// The keys could not be made.
    #[error(transparent)]
    Key(#[from] KeyError),
    /// The agent answered a walk's request with an error status.
    #[error("the agent answered error status {status} at binding {index}")]
    Status {
        /// `error-status`.
        status: i32,
        /// `error-index`.
        index: i32,
    },
    /// A walk's answer went backwards.
    #[error("the agent's answers are not in order")]
    NotIncreasing,
}

/// A manager bound to one peer.
#[derive(Debug)]
pub struct Client {
    sock: UdpSocket,
    security: Security,
    opts: Options,
    next_id: i32,
    v3: Option<v3::Session>,
}

impl Client {
    /// A client for `peer`, on a socket of its address family.
    ///
    /// # Errors
    /// [`ClientError::Io`] when the socket cannot be made.
    pub fn new(peer: SocketAddr, security: Security, opts: Options) -> Result<Self, ClientError> {
        let local: SocketAddr = if peer.is_ipv4() {
            (Ipv4Addr::UNSPECIFIED, 0).into()
        } else {
            (Ipv6Addr::UNSPECIFIED, 0).into()
        };
        let sock = UdpSocket::bind(local)?;
        sock.connect(peer)?;
        let v3 = match &security {
            Security::Usm { user, level, .. } => Some(v3::Session::new(user.clone(), *level)?),
            Security::Community { .. } => None,
        };
        // A request ID nobody else is likely to be counting from.
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.subsec_nanos());
        Ok(Self {
            sock,
            security,
            opts,
            next_id: i32::try_from(seed & 0x3fff_ffff).unwrap_or(1),
            v3,
        })
    }

    /// The peer's engine ID once discovered (v3).
    #[must_use]
    pub fn engine_id(&self) -> Option<&[u8]> {
        self.v3.as_ref().and_then(v3::Session::engine_id)
    }

    /// Takes the peer's engine as an earlier discovery found it (v3), so
    /// the first request needs none; a stale one is set right as a
    /// discovered one is (one resynchronization or rediscovery).
    ///
    /// # Errors
    /// [`ClientError::Request`] for a community client.
    pub fn assume_engine(&mut self, e: &EngineState) -> Result<(), ClientError> {
        self.v3
            .as_mut()
            .ok_or(ClientError::Request("discovery is v3's"))?
            .assume(e);
        Ok(())
    }

    /// `GetRequest`.
    ///
    /// # Errors
    /// [`ClientError`].
    pub fn get(&mut self, oids: &[Oid]) -> Result<Pdu, ClientError> {
        self.request(PduType::Get, 0, 0, nulls(oids))
    }

    /// `GetNextRequest`.
    ///
    /// # Errors
    /// [`ClientError`].
    pub fn get_next(&mut self, oids: &[Oid]) -> Result<Pdu, ClientError> {
        self.request(PduType::GetNext, 0, 0, nulls(oids))
    }

    /// `GetBulkRequest` (v2c and v3).
    ///
    /// # Errors
    /// [`ClientError`]; [`ClientError::Request`] under v1.
    pub fn get_bulk(
        &mut self,
        non_repeaters: i32,
        max_repetitions: i32,
        oids: &[Oid],
    ) -> Result<Pdu, ClientError> {
        self.request(
            PduType::GetBulk,
            non_repeaters,
            max_repetitions,
            nulls(oids),
        )
    }

    /// `SetRequest`.
    ///
    /// # Errors
    /// [`ClientError`].
    pub fn set(&mut self, varbinds: Vec<VarBind>) -> Result<Pdu, ClientError> {
        self.request(PduType::Set, 0, 0, varbinds)
    }

    /// `InformRequest` (v2c and v3): sent until the receiver answers.
    /// `varbinds` start with `sysUpTime.0` and `snmpTrapOID.0`.
    ///
    /// # Errors
    /// [`ClientError`]; [`ClientError::Request`] under v1.
    pub fn inform(&mut self, varbinds: Vec<VarBind>) -> Result<Pdu, ClientError> {
        self.request(PduType::Inform, 0, 0, varbinds)
    }

    /// `SNMPv2-Trap` (v2c and v3), sent once. Under v3 the trap comes
    /// from [`Options::local_engine`].
    ///
    /// # Errors
    /// [`ClientError`]; [`ClientError::Request`] under v1 or without a
    /// local engine under v3.
    pub fn trap(&mut self, varbinds: Vec<VarBind>) -> Result<(), ClientError> {
        let id = self.next_request_id();
        let pdu = Pdu::new(PduType::TrapV2, id, varbinds);
        let raw = match &self.security {
            Security::Community { version, community } => {
                if *version == Version::V1 {
                    return Err(ClientError::Request("v1 has no SNMPv2 trap"));
                }
                community_message(*version, community, pdu.into())
            }
            Security::Usm { .. } => {
                let local = self
                    .opts
                    .local_engine
                    .clone()
                    .ok_or(ClientError::Request("a v3 trap needs a local engine"))?;
                let scoped = self.scoped(pdu, &local.id);
                let s = self.v3.as_mut().ok_or(ClientError::Request("no session"))?;
                s.secure_from(&local, id, self.opts.max_size, &scoped)?
            }
        };
        self.sock.send(&raw)?;
        Ok(())
    }

    /// v1's `Trap-PDU`, sent once.
    ///
    /// # Errors
    /// [`ClientError::Request`] for anything but v1.
    pub fn trap_v1(&mut self, trap: TrapV1) -> Result<(), ClientError> {
        let Security::Community {
            version: Version::V1,
            community,
        } = &self.security
        else {
            return Err(ClientError::Request("only v1 has the v1 trap"));
        };
        let raw = community_message(Version::V1, community, trap.into());
        self.sock.send(&raw)?;
        Ok(())
    }

    /// Asks the peer's engine ID, boots and time (v3; also done by the
    /// first request).
    ///
    /// # Errors
    /// [`ClientError`].
    pub fn discover(&mut self) -> Result<EngineState, ClientError> {
        let id = self.next_request_id();
        let s = self
            .v3
            .as_mut()
            .ok_or(ClientError::Request("discovery is v3's"))?;
        let raw = s.discovery(id, self.opts.max_size);
        let deadline_each = self.opts.timeout;
        for _ in 0..=self.opts.retries {
            self.sock.send(&raw)?;
            let end = Instant::now() + deadline_each;
            while let Some(buf) = recv_until(&self.sock, end)? {
                let s = self.v3.as_mut().ok_or(ClientError::Request("no session"))?;
                if let Some(e) = s.take_discovery(&buf, id) {
                    return Ok(e);
                }
            }
        }
        Err(ClientError::Timeout)
    }

    fn next_request_id(&mut self) -> i32 {
        self.next_id = if self.next_id >= i32::MAX - 1 {
            1
        } else {
            self.next_id + 1
        };
        self.next_id
    }

    fn scoped(&self, pdu: Pdu, engine_id: &[u8]) -> crate::msg::ScopedPdu {
        let Security::Usm {
            context_name,
            context_engine_id,
            ..
        } = &self.security
        else {
            unreachable!("v3 only")
        };
        crate::msg::ScopedPdu {
            context_engine_id: context_engine_id
                .clone()
                .unwrap_or_else(|| engine_id.to_vec()),
            context_name: context_name.clone(),
            pdu,
        }
    }

    /// Sends a confirmed request until its answer comes.
    fn request(
        &mut self,
        kind: PduType,
        a: i32,
        b: i32,
        varbinds: Vec<VarBind>,
    ) -> Result<Pdu, ClientError> {
        let id = self.next_request_id();
        let pdu = Pdu {
            kind,
            request_id: id,
            error_status: a,
            error_index: b,
            varbinds,
        };
        match self.security.clone() {
            Security::Community { version, community } => {
                if version == Version::V1 && !kind.in_v1() {
                    return Err(ClientError::Request("v1 has no such PDU"));
                }
                let raw = community_message(version, &community, pdu.into());
                exchange(&self.sock, &self.opts, &raw, |buf| {
                    match Message::decode(buf) {
                        Ok(Message::Community(CommunityMessage {
                            pdu: AnyPdu::Pdu(p),
                            ..
                        })) if p.kind == PduType::Response && p.request_id == id => Some(Ok(p)),
                        _ => None,
                    }
                })
            }
            Security::Usm { .. } => self.request_v3(&pdu),
        }
    }

    fn request_v3(&mut self, pdu: &Pdu) -> Result<Pdu, ClientError> {
        if self.engine_id().is_none() {
            self.discover()?;
        }
        // One resynchronization (notInTimeWindow) or rediscovery
        // (unknownEngineID) per request.
        let mut again = true;
        loop {
            let engine = self.v3.as_ref().and_then(v3::Session::engine_id);
            let engine = engine.unwrap_or_default().to_vec();
            let scoped = self.scoped(pdu.clone(), &engine);
            let msg_id = self.next_request_id();
            let max = self.opts.max_size;
            let s = self.v3.as_mut().ok_or(ClientError::Request("no session"))?;
            let raw = s.secure_request(msg_id, max, &scoped)?;
            let id = pdu.request_id;
            let v3 = &mut self.v3;
            let answer = exchange(&self.sock, &self.opts, &raw, |buf| {
                v3.as_mut()?.take_answer(buf, msg_id, id)
            });
            match answer {
                Err(ClientError::Usm(UsmError::NotInTimeWindow)) if again => again = false,
                Err(ClientError::Usm(UsmError::UnknownEngineId)) if again => {
                    again = false;
                    self.discover()?;
                }
                other => return other,
            }
        }
    }
}

/// Sends `raw` and waits for an answer `take` accepts, with retries.
fn exchange(
    sock: &UdpSocket,
    opts: &Options,
    raw: &[u8],
    mut take: impl FnMut(&[u8]) -> Option<Result<Pdu, ClientError>>,
) -> Result<Pdu, ClientError> {
    for _ in 0..=opts.retries {
        sock.send(raw)?;
        let end = Instant::now() + opts.timeout;
        while let Some(buf) = recv_until(sock, end)? {
            if let Some(r) = take(&buf) {
                return r;
            }
        }
    }
    Err(ClientError::Timeout)
}

fn nulls(oids: &[Oid]) -> Vec<VarBind> {
    oids.iter().cloned().map(VarBind::null).collect()
}

fn community_message(version: Version, community: &[u8], pdu: AnyPdu) -> Vec<u8> {
    CommunityMessage {
        version,
        community: community.to_vec(),
        pdu,
    }
    .encode()
}

/// The next datagram before `end`, or `None` at `end`.
fn recv_until(sock: &UdpSocket, end: Instant) -> io::Result<Option<Vec<u8>>> {
    let now = Instant::now();
    if now >= end {
        return Ok(None);
    }
    sock.set_read_timeout(Some(end - now))?;
    let mut buf = vec![0u8; 65_536];
    match sock.recv(&mut buf) {
        Ok(n) => {
            buf.truncate(n);
            Ok(Some(buf))
        }
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) =>
        {
            Ok(None)
        }
        // A port unreachable from an earlier datagram: wait on.
        Err(e) if e.kind() == io::ErrorKind::ConnectionReset => Ok(Some(Vec::new())),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests;
