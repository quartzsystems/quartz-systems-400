// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The notification receiver: v1 traps, v2c and v3 traps and informs, the
//! informs acknowledged (and, for v3, the receiver's engine discovered by
//! the sender as RFC 3414 4 says).

use std::collections::HashMap;
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use crate::Error;
use crate::client::send::v2_trap_oid;
use crate::usm::{Keys, User, stats};
use crate::wire::secure::{self, Outgoing};
use crate::wire::{Message, Oid, Pdu, PduKind, ScopedPdu, V1Trap, Value, Version, mib, msg};

/// One notification received.
#[derive(Clone, Debug)]
pub struct Notification {
    /// Its sender.
    pub from: SocketAddr,
    /// The version.
    pub version: Version,
    /// The community (v1, v2c) or user (v3).
    pub principal: String,
    /// The PDU's type (a v1 trap's fields inside).
    pub kind: PduKind,
    /// The bindings.
    pub varbinds: Vec<(Oid, Value)>,
    /// Whether a Response was sent (an inform).
    pub acked: bool,
}

impl Notification {
    /// The notification's OID: `snmpTrapOID.0`, or a v1 trap's mapped.
    pub fn trap_oid(&self) -> Option<Oid> {
        if let PduKind::V1Trap(t) = &self.kind {
            return Some(v2_trap_oid(t));
        }
        self.varbinds.iter().find_map(|(o, v)| match v {
            Value::Oid(x) if o.arcs() == mib::SNMP_TRAP_OID => Some(x.clone()),
            _ => None,
        })
    }

    /// The generic trap's name, if it is one.
    pub fn generic_name(&self) -> Option<&'static str> {
        let o = self.trap_oid()?;
        let [n] = o.suffix(mib::SNMP_TRAPS)? else {
            return None;
        };
        mib::GENERIC_TRAPS
            .iter()
            .find(|(_, g)| *g + 1 == i64::from(*n))
            .map(|(name, _)| *name)
    }

    /// One line describing it.
    pub fn line(&self) -> String {
        let what = self
            .generic_name()
            .map(str::to_string)
            .or_else(|| self.trap_oid().map(|o| o.to_string()))
            .unwrap_or_else(|| "?".into());
        format!(
            "{} v{} {} {} from {}{} ({} bindings)",
            self.kind.name(),
            self.version.name(),
            what,
            self.principal,
            self.from,
            if self.acked { " acknowledged" } else { "" },
            self.varbinds.len()
        )
    }
}

/// A receiver on one UDP port.
#[derive(Debug)]
pub struct Receiver {
    sock: UdpSocket,
    /// The receiver's own engine ID (informs are sent to it).
    pub engine_id: Vec<u8>,
    start: Instant,
    users: Vec<User>,
    keys: HashMap<(String, Vec<u8>), Keys>,
    /// Communities accepted (empty: any).
    pub communities: Vec<Vec<u8>>,
    unknown_engine: u32,
    /// Messages dropped, with why.
    pub dropped: Vec<String>,
}

impl Receiver {
    /// Binds `addr` (port 0 for any).
    pub fn bind(addr: SocketAddr, users: Vec<User>) -> Result<Receiver, Error> {
        let sock = UdpSocket::bind(addr)?;
        let mut engine_id = vec![0x80, 0x00, 0x7e, 0xd9, 0x04];
        engine_id.extend_from_slice(b"snmptest-");
        engine_id.extend_from_slice(&crate::client::rand::u64().to_be_bytes()[..4]);
        Ok(Receiver {
            sock,
            engine_id,
            start: Instant::now(),
            users,
            keys: HashMap::new(),
            communities: Vec::new(),
            unknown_engine: 0,
            dropped: Vec::new(),
        })
    }

    /// The bound address.
    pub fn local_addr(&self) -> Result<SocketAddr, Error> {
        Ok(self.sock.local_addr()?)
    }

    fn time(&self) -> i64 {
        i64::try_from(self.start.elapsed().as_secs()).unwrap_or(0)
    }

    /// The next notification within `wait`, answering what it must.
    pub fn recv(&mut self, wait: Duration) -> Result<Option<Notification>, Error> {
        let end = Instant::now() + wait;
        let mut buf = vec![0u8; 65536];
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            self.sock.set_read_timeout(Some(left))?;
            let (n, from) = match self.sock.recv_from(&mut buf) {
                Ok(x) => x,
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock
                            | std::io::ErrorKind::TimedOut
                            | std::io::ErrorKind::ConnectionReset
                    ) =>
                {
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            let b = buf[..n].to_vec();
            match self.handle(&b, from) {
                Ok(Some(x)) => return Ok(Some(x)),
                Ok(None) => {}
                Err(e) => self.dropped.push(format!("{from}: {e}")),
            }
        }
    }

    fn handle(&mut self, b: &[u8], from: SocketAddr) -> Result<Option<Notification>, Error> {
        if msg::peek_version(b) == Some(3) {
            return self.handle_v3(b, from);
        }
        let Message::Community {
            version,
            community,
            pdu,
        } = msg::decode(b)?
        else {
            unreachable!("peeked")
        };
        if !self.communities.is_empty() && !self.communities.contains(&community) {
            return Err(Error::Protocol("unknown community".into()));
        }
        let acked = match pdu.kind {
            PduKind::Inform => {
                let r = Message::Community {
                    version,
                    community: community.clone(),
                    pdu: response(&pdu),
                };
                self.sock.send_to(&msg::encode(&r)?, from)?;
                true
            }
            PduKind::Trap | PduKind::V1Trap(_) => false,
            _ => return Err(Error::Protocol(format!("a {} PDU", pdu.kind.name()))),
        };
        Ok(Some(Notification {
            from,
            version,
            principal: String::from_utf8_lossy(&community).into_owned(),
            kind: pdu.kind,
            varbinds: pdu.varbinds,
            acked,
        }))
    }

    fn keys_for(&mut self, name: &[u8], engine: &[u8]) -> Option<(User, Keys)> {
        let user = self
            .users
            .iter()
            .find(|u| u.name.as_bytes() == name)?
            .clone();
        let k = self
            .keys
            .entry((user.name.clone(), engine.to_vec()))
            .or_insert_with(|| user.keys(engine))
            .clone();
        Some((user, k))
    }

    fn handle_v3(&mut self, b: &[u8], from: SocketAddr) -> Result<Option<Notification>, Error> {
        let Message::V3(m) = msg::decode(b)? else {
            unreachable!("peeked")
        };
        // A request to this engine with another engine ID: discovery.
        if m.flags & secure::REPORTABLE != 0 && m.usm.engine_id != self.engine_id {
            self.unknown_engine += 1;
            let request_id = match &m.scoped {
                crate::wire::Scoped::Plain(s) => s.pdu.request_id,
                crate::wire::Scoped::Encrypted(_) => 0,
            };
            let report = Pdu {
                kind: PduKind::Report,
                request_id,
                error_status: 0,
                error_index: 0,
                varbinds: vec![(
                    Oid::new(stats::UNKNOWN_ENGINE_IDS),
                    Value::Counter32(self.unknown_engine),
                )],
            };
            let r = Message::V3(crate::wire::V3Message {
                msg_id: m.msg_id,
                max_size: 65507,
                flags: 0,
                security_model: 3,
                usm: crate::wire::UsmParams {
                    engine_id: self.engine_id.clone(),
                    boots: 1,
                    time: self.time(),
                    user: m.usm.user.clone(),
                    auth: Vec::new(),
                    privacy: Vec::new(),
                },
                scoped: crate::wire::Scoped::Plain(ScopedPdu {
                    context_engine_id: self.engine_id.clone(),
                    context_name: Vec::new(),
                    pdu: report,
                }),
            });
            self.sock.send_to(&msg::encode(&r)?, from)?;
            return Ok(None);
        }
        let o = secure::open(b, &mut |n, e| self.keys_for(n, e))?;
        let pdu = o.scoped.pdu.clone();
        let acked = match pdu.kind {
            PduKind::Inform => {
                let (user, keys) = self
                    .keys_for(&o.msg.usm.user, &self.engine_id.clone())
                    .unwrap_or_else(|| {
                        let u = User::no_auth(&String::from_utf8_lossy(&o.msg.usm.user));
                        (
                            u,
                            Keys {
                                auth: vec![],
                                privacy: vec![],
                            },
                        )
                    });
                let level = match o.msg.flags & 3 {
                    0 => crate::usm::Level::NoAuthNoPriv,
                    1 => crate::usm::Level::AuthNoPriv,
                    _ => crate::usm::Level::AuthPriv,
                };
                let out = Outgoing {
                    user: &user,
                    keys: &keys,
                    level,
                    user_name: o.msg.usm.user.clone(),
                    engine_id: self.engine_id.clone(),
                    boots: 1,
                    time: self.time(),
                    msg_id: o.msg.msg_id,
                    max_size: 65507,
                    reportable: false,
                    salt: crate::client::rand::u64(),
                    privacy_override: None,
                };
                let scoped = ScopedPdu {
                    context_engine_id: o.scoped.context_engine_id.clone(),
                    context_name: o.scoped.context_name.clone(),
                    pdu: response(&pdu),
                };
                self.sock.send_to(&secure::seal(&out, &scoped)?, from)?;
                true
            }
            PduKind::Trap => false,
            _ => return Err(Error::Protocol(format!("a {} PDU", pdu.kind.name()))),
        };
        Ok(Some(Notification {
            from,
            version: Version::V3,
            principal: String::from_utf8_lossy(&o.msg.usm.user).into_owned(),
            kind: pdu.kind,
            varbinds: pdu.varbinds,
            acked,
        }))
    }
}

/// The Response to an inform: its request ID and bindings.
fn response(p: &Pdu) -> Pdu {
    Pdu {
        kind: PduKind::Response,
        request_id: p.request_id,
        error_status: 0,
        error_index: 0,
        varbinds: p.varbinds.clone(),
    }
}

/// A v1 trap's description for a line.
pub fn v1_line(t: &V1Trap) -> String {
    format!(
        "enterprise {} generic {} specific {}",
        t.enterprise, t.generic, t.specific
    )
}
