// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The agent's notifications (docs/SNMP.md §6): the generic traps as
//! events, their bindings in v1 and v2 form (RFC 3584 §3), and a
//! [`Notifier`] that sends them. [`UdpNotifier`] sends each to every
//! `TRPMGR` entry: v1 traps, v2c and v3 notifications, a v2c inform
//! once without waiting.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::Arc;

use super::config::{TrapSecurity, TrapTarget};
use super::state::AgentState;
use crate::mib::AGENT_OID;
use crate::mib::host::IfStatus;
use crate::mib::modules::snmp::Counter;
use crate::msg::ScopedPdu;
use crate::msg::{CommunityMessage, MAX_MESSAGE, Version};
use crate::oid::Oid;
use crate::pdu::{AnyPdu, GenericTrap, Pdu, PduType, TrapV1};
use crate::usm::{Outgoing, Salt, secure};
use crate::value::{Value, VarBind};

/// `sysUpTime.0`.
const SYS_UPTIME: &[u32] = &[1, 3, 6, 1, 2, 1, 1, 3, 0];
/// `snmpTrapOID.0`.
const TRAP_OID: &[u32] = &[1, 3, 6, 1, 6, 3, 1, 1, 4, 1, 0];
/// `ifEntry`.
const IF_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 2, 2, 1];

/// An interface in a `linkUp` or `linkDown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    /// `ifIndex`.
    pub index: u32,
    /// `ifAdminStatus` is `up(1)`.
    pub admin_up: bool,
    /// `ifOperStatus`.
    pub oper: IfStatus,
}

/// A notification the agent generates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notification {
    /// The agent's first start after an IPL.
    ColdStart,
    /// A start within one IPL.
    WarmStart,
    /// A request that failed authentication (`SNDAUTTRP(*YES)`).
    AuthenticationFailure,
    /// An interface left `up`.
    LinkDown(Link),
    /// An interface came `up`.
    LinkUp(Link),
}

impl Notification {
    /// Its v1 generic trap.
    #[must_use]
    pub fn generic(&self) -> GenericTrap {
        match self {
            Self::ColdStart => GenericTrap::ColdStart,
            Self::WarmStart => GenericTrap::WarmStart,
            Self::AuthenticationFailure => GenericTrap::AuthenticationFailure,
            Self::LinkDown(_) => GenericTrap::LinkDown,
            Self::LinkUp(_) => GenericTrap::LinkUp,
        }
    }

    /// Its name, as RFC 3418 and IF-MIB call it.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::ColdStart => "coldStart",
            Self::WarmStart => "warmStart",
            Self::AuthenticationFailure => "authenticationFailure",
            Self::LinkDown(_) => "linkDown",
            Self::LinkUp(_) => "linkUp",
        }
    }

    /// The objects it carries (IF-MIB's `ifIndex`, `ifAdminStatus`,
    /// `ifOperStatus` for the link traps).
    #[must_use]
    pub fn objects(&self) -> Vec<VarBind> {
        match self {
            Self::LinkDown(l) | Self::LinkUp(l) => {
                let col = |c: u32| {
                    let mut v = IF_ENTRY.to_vec();
                    v.extend([c, l.index]);
                    Oid::from_slice(&v)
                };
                vec![
                    VarBind::new(
                        col(1),
                        Value::Integer(i32::try_from(l.index).unwrap_or(i32::MAX)),
                    ),
                    VarBind::new(col(7), Value::Integer(if l.admin_up { 1 } else { 2 })),
                    VarBind::new(col(8), Value::Integer(l.oper as i32)),
                ]
            }
            _ => Vec::new(),
        }
    }

    /// The bindings of its SNMPv2 form: `sysUpTime.0`, `snmpTrapOID.0`,
    /// then its objects.
    #[must_use]
    pub fn v2_varbinds(&self, uptime: u32) -> Vec<VarBind> {
        let mut v = vec![
            VarBind::new(Oid::from_slice(SYS_UPTIME), Value::TimeTicks(uptime)),
            VarBind::new(
                Oid::from_slice(TRAP_OID),
                Value::ObjectId(self.generic().v2_oid().unwrap_or_default()),
            ),
        ];
        v.extend(self.objects());
        v
    }

    /// Its v1 form from the agent at `agent_addr`.
    #[must_use]
    pub fn v1(&self, agent_addr: [u8; 4], uptime: u32) -> TrapV1 {
        TrapV1 {
            enterprise: Oid::from_slice(AGENT_OID),
            agent_addr,
            generic: self.generic() as i32,
            specific: 0,
            time_stamp: uptime,
            varbinds: self.objects(),
        }
    }
}

/// Where the agent's notifications go. The trap manager's own logging
/// and forwarding are not the agent's.
pub trait Notifier: Send {
    /// Send `n` to every target; how many it went to.
    fn notify(&mut self, n: &Notification) -> usize;

    /// The targets changed (`CHGSNMPA TRPMGR`).
    fn set_targets(&mut self, targets: &[TrapTarget]) {
        let _ = targets;
    }
}

/// A notifier that sends nothing.
#[derive(Debug, Default)]
pub struct NoNotifier;

impl Notifier for NoNotifier {
    fn notify(&mut self, _: &Notification) -> usize {
        0
    }
}

/// Sends notifications over UDP to `TRPMGR`'s entries.
pub struct UdpNotifier {
    state: Arc<AgentState>,
    targets: Vec<TrapTarget>,
    salt: Salt,
    next_id: i32,
}

impl UdpNotifier {
    /// A notifier from the agent whose state is `state`.
    #[must_use]
    pub fn new(state: Arc<AgentState>, targets: Vec<TrapTarget>) -> Self {
        let boots = state.engine().boots;
        Self {
            state,
            targets,
            salt: Salt::new(boots),
            next_id: 1,
        }
    }

    fn id(&mut self) -> i32 {
        let id = self.next_id;
        self.next_id = if id == i32::MAX { 1 } else { id + 1 };
        id
    }

    /// The message for `t`, and the socket address it goes to.
    fn message(&mut self, n: &Notification, t: &TrapTarget, local: Ipv4Addr) -> Option<Vec<u8>> {
        let uptime = self.state.stats.uptime();
        let kind = if t.inform {
            PduType::Inform
        } else {
            PduType::TrapV2
        };
        match &t.security {
            TrapSecurity::Community { version, community } => {
                let pdu: AnyPdu = if *version == Version::V1 {
                    n.v1(local.octets(), uptime).into()
                } else {
                    Pdu::new(kind, self.id(), n.v2_varbinds(uptime)).into()
                };
                Some(
                    CommunityMessage {
                        version: *version,
                        community: community.clone(),
                        pdu,
                    }
                    .encode(),
                )
            }
            TrapSecurity::Usm { .. } if t.inform => {
                // BLOCKED(rel): a v3 inform needs the receiver's engine
                // discovered first; the trap manager's work (SN-6).
                tracing::warn!(to = %t.addr, "v3 informs are not sent yet");
                None
            }
            TrapSecurity::Usm { user, level } => {
                let engine = self.state.engine();
                let id = self.id();
                let scoped = ScopedPdu {
                    context_engine_id: engine.id.clone(),
                    context_name: Vec::new(),
                    pdu: Pdu::new(kind, id, n.v2_varbinds(uptime)),
                };
                secure(
                    &Outgoing {
                        msg_id: id,
                        max_size: i32::try_from(MAX_MESSAGE).unwrap_or(i32::MAX),
                        level: *level,
                        user,
                        engine: &engine,
                        scoped: &scoped,
                    },
                    &mut self.salt,
                )
                .map_err(|e| tracing::warn!(to = %t.addr, "trap not secured: {e}"))
                .ok()
            }
        }
    }
}

/// A socket of `to`'s family connected to it, and the IPv4 address it
/// sends from (0.0.0.0 over IPv6).
fn socket_to(to: SocketAddr) -> std::io::Result<(UdpSocket, Ipv4Addr)> {
    let local: SocketAddr = if to.is_ipv4() {
        (Ipv4Addr::UNSPECIFIED, 0).into()
    } else {
        (Ipv6Addr::UNSPECIFIED, 0).into()
    };
    let s = UdpSocket::bind(local)?;
    s.connect(to)?;
    let from = match s.local_addr()?.ip() {
        std::net::IpAddr::V4(a) => a,
        std::net::IpAddr::V6(_) => Ipv4Addr::UNSPECIFIED,
    };
    Ok((s, from))
}

impl Notifier for UdpNotifier {
    fn notify(&mut self, n: &Notification) -> usize {
        let mut sent = 0;
        for t in self.targets.clone() {
            let Ok((sock, from)) = socket_to(t.addr) else {
                tracing::warn!(to = %t.addr, "no socket for a trap");
                continue;
            };
            let Some(raw) = self.message(n, &t, from) else {
                continue;
            };
            match sock.send(&raw) {
                Ok(_) => {
                    self.state.stats.bump(Counter::OutTraps);
                    self.state.stats.bump(Counter::OutPkts);
                    sent += 1;
                }
                Err(e) => tracing::warn!(to = %t.addr, "trap not sent: {e}"),
            }
        }
        sent
    }

    fn set_targets(&mut self, targets: &[TrapTarget]) {
        self.targets = targets.to_vec();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms() {
        let l = Link {
            index: 3,
            admin_up: true,
            oper: IfStatus::Down,
        };
        let v2 = Notification::LinkDown(l).v2_varbinds(77);
        assert_eq!(v2.len(), 5);
        assert_eq!(v2[0].value, Value::TimeTicks(77));
        assert_eq!(
            v2[1].value,
            Value::ObjectId("1.3.6.1.6.3.1.1.5.3".parse().unwrap())
        );
        assert_eq!(v2[2].oid.to_string(), "1.3.6.1.2.1.2.2.1.1.3");
        assert_eq!(v2[4].value, Value::Integer(2));
        let v1 = Notification::AuthenticationFailure.v1([10, 0, 0, 1], 5);
        assert_eq!(v1.generic, 4);
        assert!(v1.varbinds.is_empty());
        assert_eq!(
            Notification::ColdStart.v2_varbinds(0)[1].value,
            Value::ObjectId("1.3.6.1.6.3.1.1.5.1".parse().unwrap())
        );
    }
}
