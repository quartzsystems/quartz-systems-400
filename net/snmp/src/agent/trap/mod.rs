// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The agent's notifications (docs/SNMP.md §6): the generic traps, the
//! operator message trap and a forwarded trap as events, their bindings
//! in v1 and v2 form (RFC 3584 §3), and the [`Notifier`] that sends
//! them ([`send::UdpNotifier`]).

pub mod msgtrap;
pub mod send;

pub use send::{InformOutcome, UdpNotifier};

use crate::mib::AGENT_OID;
use crate::mib::host::IfStatus;
use crate::mib::modules::qs400::{MESSAGE, MESSAGE_TRAP};
use crate::oid::Oid;
use crate::pdu::{GenericTrap, TrapV1};
use crate::value::{Value, VarBind};

/// `sysUpTime.0`.
pub const SYS_UPTIME: &[u32] = &[1, 3, 6, 1, 2, 1, 1, 3, 0];
/// `snmpTrapOID.0`.
pub const TRAP_OID: &[u32] = &[1, 3, 6, 1, 6, 3, 1, 1, 4, 1, 0];
/// `snmpTrapEnterprise.0`.
const TRAP_ENTERPRISE: &[u32] = &[1, 3, 6, 1, 6, 3, 1, 1, 4, 3, 0];
/// `snmpTrapAddress.0` (RFC 3584).
const TRAP_ADDRESS: &[u32] = &[1, 3, 6, 1, 6, 3, 18, 1, 3, 0];
/// `snmpTraps`: the generic traps' v2 OIDs are below it.
const SNMP_TRAPS: &[u32] = &[1, 3, 6, 1, 6, 3, 1, 1, 5];
/// `ifEntry`.
const IF_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 2, 2, 1];
/// The longest message text a message trap carries.
pub const MAX_MSG_TEXT: usize = 255;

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

/// A message sent to `QSYSOPR` whose ID `msgtrap.conf` lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageTrap {
    /// The message ID (`CPF0907`).
    pub id: String,
    /// Its severity.
    pub severity: i32,
    /// Its first-level text.
    pub text: String,
}

/// Where a v1 trap came from, kept when it is forwarded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V1Origin {
    /// `enterprise`.
    pub enterprise: Oid,
    /// `agent-addr`.
    pub agent_addr: [u8; 4],
    /// `generic-trap`.
    pub generic: i32,
    /// `specific-trap`.
    pub specific: i32,
}

/// A notification another system sent, as the trap manager forwards it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Received {
    /// `snmpTrapOID.0` (for a v1 trap, RFC 3584 §3.1's translation).
    pub trap_oid: Oid,
    /// The sender's `sysUpTime` when it sent it.
    pub uptime: u32,
    /// Its bindings after `sysUpTime.0` and `snmpTrapOID.0`.
    pub objects: Vec<VarBind>,
    /// The v1 trap's own fields, when it was one.
    pub v1: Option<V1Origin>,
}

impl Received {
    /// Its objects as a BER `VarBindList`.
    #[must_use]
    pub fn objects_ber(&self) -> Vec<u8> {
        let mut w = crate::ber::Writer::new();
        crate::ber::smi::write_varbinds(&mut w, &self.objects);
        w.into_bytes()
    }

    /// A v1 trap in v2 terms (RFC 3584 §3.1).
    #[must_use]
    pub fn from_v1(t: &TrapV1) -> Self {
        let trap_oid = match GenericTrap::from_i32(t.generic).and_then(GenericTrap::v2_oid) {
            Some(o) => o,
            None => t
                .enterprise
                .child(&[0, u32::try_from(t.specific).unwrap_or(0)]),
        };
        Self {
            trap_oid,
            uptime: t.time_stamp,
            objects: t.varbinds.clone(),
            v1: Some(V1Origin {
                enterprise: t.enterprise.clone(),
                agent_addr: t.agent_addr,
                generic: t.generic,
                specific: t.specific,
            }),
        }
    }

    /// A v2 notification's bindings (`sysUpTime.0`, `snmpTrapOID.0`,
    /// the rest); `None` when they do not start so (RFC 3416 §4.2.6).
    #[must_use]
    pub fn from_v2(varbinds: &[VarBind]) -> Option<Self> {
        let up = varbinds.first()?;
        let oid = varbinds.get(1)?;
        let (Value::TimeTicks(uptime), Value::ObjectId(trap_oid)) = (&up.value, &oid.value) else {
            return None;
        };
        if up.oid.arcs() != SYS_UPTIME || oid.oid.arcs() != TRAP_OID {
            return None;
        }
        Some(Self {
            trap_oid: trap_oid.clone(),
            uptime: *uptime,
            objects: varbinds[2..].to_vec(),
            v1: None,
        })
    }
}

/// A notification the agent or the trap manager sends.
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// `qs400MessageTrap`: an operator message `msgtrap.conf` names.
    Message(MessageTrap),
    /// A trap received and forwarded (`FWDTRP(*YES)`).
    Forward(Box<Received>),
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
            Self::Message(_) => GenericTrap::EnterpriseSpecific,
            Self::Forward(r) => r
                .trap_oid
                .suffix(&Oid::from_slice(SNMP_TRAPS))
                .filter(|s| s.len() == 1 && (1..=6).contains(&s[0]))
                .and_then(|s| GenericTrap::from_i32(i32::try_from(s[0]).unwrap_or(0) - 1))
                .unwrap_or(GenericTrap::EnterpriseSpecific),
        }
    }

    /// Its name, as the MIB that defines it calls it.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::ColdStart => "coldStart",
            Self::WarmStart => "warmStart",
            Self::AuthenticationFailure => "authenticationFailure",
            Self::LinkDown(_) => "linkDown",
            Self::LinkUp(_) => "linkUp",
            Self::Message(_) => "qs400MessageTrap",
            Self::Forward(_) => "forwarded",
        }
    }

    /// `snmpTrapOID.0`.
    #[must_use]
    pub fn trap_oid(&self) -> Oid {
        match self {
            Self::Message(_) => Oid::from_slice(MESSAGE_TRAP),
            Self::Forward(r) => r.trap_oid.clone(),
            _ => self.generic().v2_oid().unwrap_or_default(),
        }
    }

    /// The objects it carries: IF-MIB's `ifIndex`, `ifAdminStatus`,
    /// `ifOperStatus` for the link traps, QS400-MIB's message objects.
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
            Self::Message(m) => {
                let obj = |n: u32| Oid::from_slice(MESSAGE).child(&[n, 0]);
                let mut text = m.text.clone();
                if text.len() > MAX_MSG_TEXT {
                    let mut cut = MAX_MSG_TEXT;
                    while !text.is_char_boundary(cut) {
                        cut -= 1;
                    }
                    text.truncate(cut);
                }
                vec![
                    VarBind::new(obj(1), Value::OctetString(m.id.clone().into_bytes())),
                    VarBind::new(obj(2), Value::Integer(m.severity)),
                    VarBind::new(obj(3), Value::OctetString(text.into_bytes())),
                ]
            }
            Self::Forward(r) => r.objects.clone(),
            _ => Vec::new(),
        }
    }

    /// The bindings of its SNMPv2 form: `sysUpTime.0`, `snmpTrapOID.0`,
    /// its objects; a forwarded v1 trap also carries `snmpTrapAddress.0`
    /// and `snmpTrapEnterprise.0` (RFC 3584 §3.1). A forwarded trap keeps
    /// its sender's `sysUpTime`.
    #[must_use]
    pub fn v2_varbinds(&self, uptime: u32) -> Vec<VarBind> {
        let up = match self {
            Self::Forward(r) => r.uptime,
            _ => uptime,
        };
        let mut v = vec![
            VarBind::new(Oid::from_slice(SYS_UPTIME), Value::TimeTicks(up)),
            VarBind::new(Oid::from_slice(TRAP_OID), Value::ObjectId(self.trap_oid())),
        ];
        v.extend(self.objects());
        if let Self::Forward(r) = self
            && let Some(o) = &r.v1
        {
            v.push(VarBind::new(
                Oid::from_slice(TRAP_ADDRESS),
                Value::IpAddress(o.agent_addr),
            ));
            v.push(VarBind::new(
                Oid::from_slice(TRAP_ENTERPRISE),
                Value::ObjectId(o.enterprise.clone()),
            ));
        }
        v
    }

    /// Its v1 form from the agent at `agent_addr`. A notification of its
    /// own is translated as RFC 3584 §3.2 says (the enterprise is the
    /// trap OID less its last arc, and less a `0` before it; specific
    /// the last arc); `Counter64` bindings are left out, as v1 has none.
    #[must_use]
    pub fn v1(&self, agent_addr: [u8; 4], uptime: u32) -> TrapV1 {
        let objects: Vec<VarBind> = self
            .objects()
            .into_iter()
            .filter(|b| !matches!(b.value, Value::Counter64(_)))
            .collect();
        if let Self::Forward(r) = self
            && let Some(o) = &r.v1
        {
            return TrapV1 {
                enterprise: o.enterprise.clone(),
                agent_addr: o.agent_addr,
                generic: o.generic,
                specific: o.specific,
                time_stamp: r.uptime,
                varbinds: objects,
            };
        }
        let generic = self.generic();
        let time_stamp = match self {
            Self::Forward(r) => r.uptime,
            _ => uptime,
        };
        if generic != GenericTrap::EnterpriseSpecific {
            return TrapV1 {
                enterprise: Oid::from_slice(AGENT_OID),
                agent_addr,
                generic: generic as i32,
                specific: 0,
                time_stamp,
                varbinds: objects,
            };
        }
        let oid = self.trap_oid();
        let arcs = oid.arcs();
        let (head, last) = arcs.split_at(arcs.len().saturating_sub(1));
        let head = match head.split_last() {
            Some((0, rest)) => rest,
            _ => head,
        };
        TrapV1 {
            enterprise: Oid::from_slice(head),
            agent_addr,
            generic: GenericTrap::EnterpriseSpecific as i32,
            specific: last
                .first()
                .map_or(0, |s| i32::try_from(*s).unwrap_or(i32::MAX)),
            time_stamp,
            varbinds: objects,
        }
    }
}

/// Where notifications go.
pub trait Notifier: Send {
    /// Send `n` to every target; how many it went to (an inform counts
    /// when it is sent, not when it is answered).
    fn notify(&mut self, n: &Notification) -> usize;

    /// The targets changed (`CHGSNMPA TRPMGR`).
    fn set_targets(&mut self, targets: &[super::config::TrapTarget]) {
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

    #[test]
    fn message_traps_in_both_forms() {
        let n = Notification::Message(MessageTrap {
            id: "CPF0907".into(),
            severity: 80,
            text: "x".repeat(400),
        });
        let v2 = n.v2_varbinds(9);
        assert_eq!(v2[1].value, Value::ObjectId(Oid::from_slice(MESSAGE_TRAP)));
        assert_eq!(
            v2[2].oid.to_string(),
            format!("1.3.6.1.4.1.{}.400.1.4.1.0", crate::oid::QUARTZ_PEN)
        );
        assert_eq!(v2[3].value, Value::Integer(80));
        assert!(matches!(&v2[4].value, Value::OctetString(t) if t.len() == MAX_MSG_TEXT));
        // RFC 3584 3.2: qs400Notifications.0.1 is enterprise
        // qs400Notifications, specific 1.
        let v1 = n.v1([192, 0, 2, 1], 9);
        assert_eq!(v1.generic, 6);
        assert_eq!(v1.specific, 1);
        assert_eq!(
            v1.enterprise.to_string(),
            format!("1.3.6.1.4.1.{}.400.2", crate::oid::QUARTZ_PEN)
        );
    }

    #[test]
    fn forwarded_traps_round_trip() {
        let t = TrapV1 {
            enterprise: "1.3.6.1.4.1.9999".parse().unwrap(),
            agent_addr: [192, 0, 2, 7],
            generic: 6,
            specific: 42,
            time_stamp: 1234,
            varbinds: vec![VarBind::new(
                "1.3.6.1.4.1.9999.1.0".parse().unwrap(),
                Value::Integer(5),
            )],
        };
        let r = Received::from_v1(&t);
        assert_eq!(r.trap_oid.to_string(), "1.3.6.1.4.1.9999.0.42");
        let n = Notification::Forward(Box::new(r));
        assert_eq!(n.v1([0; 4], 0), t);
        let v2 = n.v2_varbinds(0);
        assert_eq!(v2[0].value, Value::TimeTicks(1234));
        assert_eq!(v2.len(), 5);
        let back = Received::from_v2(&v2[..3]).unwrap();
        assert_eq!(back.trap_oid, "1.3.6.1.4.1.9999.0.42".parse().unwrap());
        let cold = Received::from_v1(&TrapV1 { generic: 0, ..t });
        assert_eq!(
            Notification::Forward(Box::new(cold)).generic(),
            GenericTrap::ColdStart
        );
        assert!(Received::from_v2(&v2[2..]).is_none());
    }
}
