// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! [`UdpNotifier`]: each notification to every `TRPMGR` entry. v1 traps,
//! v2c and v3 notifications go once; an inform (v2c, or `*INFORMV3`)
//! goes on a thread of its own until the receiver answers, three tries
//! five seconds apart. A v3 inform discovers the receiver's engine and
//! localizes the user's keys to it, so it needs the keys before
//! localization ([`super::super::config::MasterKeys`]).

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use super::Notification;
use crate::agent::config::{TrapSecurity, TrapTarget};
use crate::agent::state::AgentState;
use crate::client::{Client, Options, Security};
use crate::mib::modules::snmp::Counter;
use crate::msg::{CommunityMessage, MAX_MESSAGE, ScopedPdu, Version};
use crate::pdu::{AnyPdu, Pdu, PduType};
use crate::usm::{Outgoing, Salt, secure};
use crate::value::VarBind;

/// How long an inform waits for its answer before it is sent again.
pub const INFORM_WAIT: Duration = Duration::from_secs(5);
/// How many times an inform is sent at most.
pub const INFORM_TRIES: u32 = 3;

/// How an inform ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InformOutcome {
    /// Where it went.
    pub to: SocketAddr,
    /// The notification's name.
    pub name: &'static str,
    /// `None` when it was answered; why not otherwise.
    pub error: Option<String>,
}

/// Sends notifications over UDP to `TRPMGR`'s entries.
pub struct UdpNotifier {
    state: Arc<AgentState>,
    targets: Vec<TrapTarget>,
    salt: Salt,
    next_id: i32,
    wait: Duration,
    tries: u32,
    outcomes: Option<Sender<InformOutcome>>,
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
            wait: INFORM_WAIT,
            tries: INFORM_TRIES,
            outcomes: None,
        }
    }

    /// Informs wait `wait` for each answer and are sent `tries` times.
    #[must_use]
    pub fn with_inform_timing(mut self, wait: Duration, tries: u32) -> Self {
        self.wait = wait;
        self.tries = tries.max(1);
        self
    }

    /// Each inform's outcome is also sent to `tx`.
    #[must_use]
    pub fn with_outcomes(mut self, tx: Sender<InformOutcome>) -> Self {
        self.outcomes = Some(tx);
        self
    }

    fn id(&mut self) -> i32 {
        let id = self.next_id;
        self.next_id = if id == i32::MAX { 1 } else { id + 1 };
        id
    }

    /// The trap message for `t` (not an inform).
    fn message(&mut self, n: &Notification, t: &TrapTarget, local: Ipv4Addr) -> Option<Vec<u8>> {
        let uptime = self.state.stats.uptime();
        match &t.security {
            TrapSecurity::Community { version, community } => {
                let pdu: AnyPdu = if *version == Version::V1 {
                    n.v1(local.octets(), uptime).into()
                } else {
                    Pdu::new(PduType::TrapV2, self.id(), n.v2_varbinds(uptime)).into()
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
            TrapSecurity::Usm { user, level, .. } => {
                let engine = self.state.engine();
                let id = self.id();
                let scoped = ScopedPdu {
                    context_engine_id: engine.id.clone(),
                    context_name: Vec::new(),
                    pdu: Pdu::new(PduType::TrapV2, id, n.v2_varbinds(uptime)),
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

    /// Start an inform to `t` on its own thread; whether it started.
    fn inform(&self, n: &Notification, t: &TrapTarget) -> bool {
        let security = match &t.security {
            TrapSecurity::Community { version, .. } if *version == Version::V1 => {
                tracing::warn!(to = %t.addr, "v1 has no informs");
                return false;
            }
            TrapSecurity::Community { version, community } => Security::Community {
                version: *version,
                community: community.clone(),
            },
            TrapSecurity::Usm { level, master, .. } => {
                let Some(m) = master else {
                    tracing::warn!(to = %t.addr, "a v3 inform needs keys made from passwords");
                    return false;
                };
                Security::Usm {
                    user: m.credentials(),
                    level: *level,
                    context_name: Vec::new(),
                    context_engine_id: Some(self.state.engine().id),
                }
            }
        };
        let varbinds: Vec<VarBind> = n.v2_varbinds(self.state.stats.uptime());
        let opts = Options {
            timeout: self.wait,
            retries: self.tries - 1,
            ..Options::default()
        };
        let to = t.addr;
        let name = n.name();
        let state = Arc::clone(&self.state);
        let outcomes = self.outcomes.clone();
        let spawned = std::thread::Builder::new()
            .name("snmp-inform".into())
            .spawn(move || {
                let r = Client::new(to, security, opts).and_then(|mut c| c.inform(varbinds));
                let error = match r {
                    Ok(_) => {
                        state.stats.bump(Counter::InPkts);
                        None
                    }
                    Err(e) => {
                        tracing::warn!(%to, "inform {name} not answered: {e}");
                        Some(e.to_string())
                    }
                };
                if let Some(tx) = outcomes {
                    let _ = tx.send(InformOutcome { to, name, error });
                }
            });
        if let Err(e) = spawned {
            tracing::warn!(%to, "no thread for an inform: {e}");
            return false;
        }
        self.state.stats.bump(Counter::OutPkts);
        true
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

impl super::Notifier for UdpNotifier {
    fn notify(&mut self, n: &Notification) -> usize {
        let mut sent = 0;
        for t in self.targets.clone() {
            if t.inform {
                sent += usize::from(self.inform(n, &t));
                continue;
            }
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
