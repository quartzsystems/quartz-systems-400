// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The IPv6 socket beside the IPv4 one: both bind the same port, an
//! IPv6 peer comes through the IPv6 socket, and an IPv4 peer still
//! through the IPv4 one.

use std::io::ErrorKind;
use std::net::{Ipv4Addr, Ipv6Addr, TcpListener, TcpStream};

use servers::listen;

#[test]
fn both_families_on_one_port() {
    // A free port for both.
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let v4 = listen::bind(port).unwrap();
    let v6 = match listen::bind_v6(port) {
        Ok(l) => l,
        // A host without IPv6 says so at once.
        Err(e) if e.kind() != ErrorKind::AddrInUse => return,
        Err(e) => panic!("{e}"),
    };
    assert!(v6.local_addr().unwrap().is_ipv6());
    let _c6 = TcpStream::connect((Ipv6Addr::LOCALHOST, port)).unwrap();
    let (_, peer) = v6.accept().unwrap();
    assert!(peer.is_ipv6());
    let _c4 = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    let (_, peer) = v4.accept().unwrap();
    assert_eq!(peer.ip(), Ipv4Addr::LOCALHOST);
}
