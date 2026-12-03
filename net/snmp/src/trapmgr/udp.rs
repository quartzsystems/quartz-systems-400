// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The trap manager on UDP: a thread per socket reads datagrams, the
//! caller's thread takes them and answers from the socket each came in
//! on.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

/// One datagram: the socket's index, the bytes, the sender.
pub type Datagram = (usize, Vec<u8>, SocketAddr);

/// The trap manager's sockets.
pub struct Sockets {
    socks: Vec<Arc<UdpSocket>>,
    rx: Receiver<Datagram>,
}

impl Sockets {
    /// Bind `port` on `addr`, or on every address (IPv6 and IPv4).
    ///
    /// # Errors
    /// No socket could be bound.
    pub fn bind(addr: Option<IpAddr>, port: u16) -> io::Result<Self> {
        let addrs: Vec<SocketAddr> = match addr {
            Some(a) => vec![SocketAddr::new(a, port)],
            None => vec![
                SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)),
                SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)),
            ],
        };
        let mut socks = Vec::new();
        let mut last = None;
        for a in addrs {
            match UdpSocket::bind(a) {
                Ok(s) => socks.push(Arc::new(s)),
                Err(e) => last = Some(e),
            }
        }
        if socks.is_empty() {
            return Err(last.unwrap_or_else(|| io::Error::other("no address")));
        }
        let (tx, rx) = mpsc::channel();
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
                        Err(e)
                            if matches!(
                                e.kind(),
                                io::ErrorKind::Interrupted | io::ErrorKind::ConnectionReset
                            ) => {}
                        Err(e) => {
                            tracing::warn!("SNMP trap socket: {e}");
                            return;
                        }
                    }
                }
            });
        }
        Ok(Self { socks, rx })
    }

    /// The local addresses.
    #[must_use]
    pub fn local_addrs(&self) -> Vec<SocketAddr> {
        self.socks
            .iter()
            .filter_map(|s| s.local_addr().ok())
            .collect()
    }

    /// The next datagram within `wait`.
    #[must_use]
    pub fn next(&self, wait: Duration) -> Option<Datagram> {
        self.rx.recv_timeout(wait).ok()
    }

    /// Send `raw` to `peer` from socket `i`.
    pub fn reply(&self, i: usize, raw: &[u8], peer: SocketAddr) {
        if let Some(s) = self.socks.get(i)
            && let Err(e) = s.send_to(raw, peer)
        {
            tracing::warn!(to = %peer, "SNMP trap manager's answer not sent: {e}");
        }
    }
}
