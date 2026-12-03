// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The agent on UDP: a thread per socket reads datagrams, the caller's
//! thread runs the agent over them and answers from the socket the
//! request came in on.

use std::io;
use std::net::{SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use super::Agent;

/// A datagram and the socket it came in on.
type Datagram = (usize, Vec<u8>, SocketAddr);

/// The agent's sockets.
pub struct Listener {
    socks: Vec<Arc<UdpSocket>>,
    rx: Receiver<Datagram>,
}

impl Listener {
    /// Read from `socks`.
    ///
    /// # Errors
    /// A socket could not be cloned for its reader.
    pub fn new(socks: Vec<UdpSocket>) -> io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let socks: Vec<Arc<UdpSocket>> = socks.into_iter().map(Arc::new).collect();
        for (i, s) in socks.iter().enumerate() {
            let s = Arc::clone(s);
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut buf = vec![0u8; 65_535];
                loop {
                    match s.recv_from(&mut buf) {
                        Ok((n, peer)) => {
                            if tx.send((i, buf[..n].to_vec(), peer)).is_err() {
                                return;
                            }
                        }
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                        // Windows reports an earlier send's ICMP refusal
                        // on the next receive.
                        Err(e) if e.kind() == io::ErrorKind::ConnectionReset => {}
                        Err(e) => {
                            tracing::warn!("SNMP socket: {e}");
                            return;
                        }
                    }
                }
            });
        }
        Ok(Self { socks, rx })
    }

    /// Bind UDP `port` on every address: IPv6 (which takes IPv4 too where
    /// the system lets one socket serve both) and IPv4.
    ///
    /// # Errors
    /// Neither could be bound.
    pub fn bind_any(port: u16) -> io::Result<Self> {
        let mut socks = Vec::new();
        let mut last = None;
        for a in [
            SocketAddr::from((std::net::Ipv6Addr::UNSPECIFIED, port)),
            SocketAddr::from((std::net::Ipv4Addr::UNSPECIFIED, port)),
        ] {
            match UdpSocket::bind(a) {
                Ok(s) => socks.push(s),
                Err(e) => last = Some(e),
            }
        }
        if socks.is_empty() {
            return Err(last.unwrap_or_else(|| io::Error::other("no address")));
        }
        Self::new(socks)
    }

    /// The local addresses.
    #[must_use]
    pub fn local_addrs(&self) -> Vec<SocketAddr> {
        self.socks
            .iter()
            .filter_map(|s| s.local_addr().ok())
            .collect()
    }

    /// Answer what comes within `wait`, then every datagram already
    /// waiting; ticks the agent when nothing came. Whether the readers
    /// still run.
    pub fn serve(&self, agent: &mut Agent, wait: Duration) -> bool {
        match self.rx.recv_timeout(wait) {
            Ok(d) => self.answer(agent, d),
            Err(RecvTimeoutError::Timeout) => {
                agent.tick();
                return true;
            }
            Err(RecvTimeoutError::Disconnected) => return false,
        }
        while let Ok(d) = self.rx.try_recv() {
            self.answer(agent, d);
        }
        true
    }

    fn answer(&self, agent: &mut Agent, (i, raw, peer): Datagram) {
        if let Some(out) = agent.handle(&raw, peer)
            && let Err(e) = self.socks[i].send_to(&out, peer)
        {
            tracing::warn!(to = %peer, "SNMP answer not sent: {e}");
        }
    }
}
