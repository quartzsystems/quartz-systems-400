// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The agent's [`Host`]: the system group from TCP/IP's names and the
//! release, the network from the kernel (`snmp::mib::linux`) with each
//! link's line description from TCP/IP's interfaces. The job refreshes
//! the names on its own thread; the agent reads them when it reads the
//! network.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use snmp::mib::AGENT_OID;
use snmp::mib::host::{Host, Network, System};
use snmp::oid::Oid;
use stg::tcp::{TcpOp, TcpReply};
use stg::{Client, Shared};

/// `sysServices`: applications (64) and end to end (8), as RFC 3418
/// sums the layers.
const SERVICES: i32 = 72;

/// What the job reads from the storage service for the agent.
#[derive(Default)]
struct Names {
    /// `sysName`: the host and domain names.
    name: String,
    /// Kernel link to line description.
    lines: HashMap<String, String>,
}

/// The agent's host.
#[derive(Clone, Default)]
pub struct NetHost {
    names: Arc<Mutex<Names>>,
}

impl NetHost {
    /// Read TCP/IP's names again.
    pub fn refresh(&self, link: &Shared) {
        let name = match link.borrow_mut().with(|l| l.tcp(TcpOp::HostConfig)) {
            TcpReply::HostConfig { cfg } => {
                let host = cfg.host_name.trim().to_ascii_lowercase();
                let domain = cfg.dmn_name.trim().to_ascii_lowercase();
                if domain.is_empty() {
                    host
                } else {
                    format!("{host}.{domain}")
                }
            }
            _ => String::new(),
        };
        let mut lines = HashMap::new();
        if let TcpReply::Snapshot { snap } = link.borrow_mut().with(|l| l.tcp(TcpOp::Snapshot)) {
            for i in snap.ifcs {
                if !i.link.is_empty() && !i.line.starts_with('*') {
                    lines.entry(i.link).or_insert(i.line);
                }
            }
        }
        if let Ok(mut n) = self.names.lock() {
            n.name = name;
            n.lines = lines;
        }
    }
}

impl Host for NetHost {
    fn system(&self) -> Option<System> {
        let r = release::RELEASE;
        let name = self
            .names
            .lock()
            .map(|n| n.name.clone())
            .unwrap_or_default();
        Some(System {
            descr: format!("QS/400 V{}R{}M{} Quartz Systems", r.v, r.r, r.m),
            object_id: Oid::from_slice(AGENT_OID),
            // The configuration's (the agent lays it over these).
            contact: String::new(),
            name,
            location: String::new(),
            services: SERVICES,
            auth_traps: false,
        })
    }

    fn network(&self) -> Option<Network> {
        let lines = self
            .names
            .lock()
            .map(|n| n.lines.clone())
            .unwrap_or_default();
        match snmp::mib::linux::network(&|l| lines.get(l).cloned()) {
            Ok(n) => Some(n),
            Err(e) => {
                eprintln!("qsjob: QTMSNMP: reading the network: {e}");
                None
            }
        }
    }
}
