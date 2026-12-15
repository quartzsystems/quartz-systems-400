// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The connection test on loopback: a plain listener, a closed port and
//! a TLS server with a certificate made for the test.

use std::net::{IpAddr, TcpListener};
use std::sync::Arc;
use std::time::Duration;

use netdiag::engines::Names;
use netdiag::jobs::{Engines, Jobs, Sink};
use netdiag::model::{Connect, Line, Run, State, Tool};
use tls::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

struct Loop;

impl Names for Loop {
    fn addrs(&self, name: &str, _: Option<bool>) -> Vec<IpAddr> {
        if name == "here" {
            vec!["127.0.0.1".parse().unwrap()]
        } else {
            Vec::new()
        }
    }
    fn name_of(&self, _: IpAddr) -> Option<String> {
        None
    }
}

struct Only;

impl Engines for Only {
    fn run(&self, tool: &Tool, out: &Sink) -> Result<(), Line> {
        match tool {
            Tool::Connect(c) => netdiag::connect::run(c, &Loop, out),
            _ => Ok(()),
        }
    }
}

fn run(port: u16, tls: bool) -> Run {
    let j = Jobs::new(Arc::new(Only));
    let id = j
        .start(
            "U",
            &Tool::Connect(Connect {
                host: "here".into(),
                port,
                timeout: 5,
                tls,
            }),
        )
        .unwrap();
    for _ in 0..1000 {
        let r = j.get("U", id).unwrap();
        if r.state.ended() {
            return r;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the test did not end");
}

fn fact<'a>(r: &'a Run, label: &str) -> &'a str {
    r.facts
        .iter()
        .find(|f| f.label == label)
        .map_or("", |f| f.value.as_str())
}

#[test]
fn a_listener_answers() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let r = run(port, false);
    assert_eq!(r.state, State::Done, "{:?}", r.lines);
    assert_eq!(r.lines[0].id, "TCP1D25");
    assert_eq!(fact(&r, "Address"), "127.0.0.1");
}

#[test]
fn a_closed_port_fails() {
    let port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let r = run(port, false);
    assert_eq!(r.state, State::Failed);
    assert_eq!(r.lines.last().unwrap().id, "TCP1D26");
}

#[test]
fn a_tls_server_shows_its_certificate() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let id = x509kit::server::self_signed("diag.test", &["diag.test"], now - 60, 30).unwrap();
    let key = id.key.to_pkcs8_der().unwrap();
    let identity = tls::config::Identity {
        label: "TEST".into(),
        chain: vec![CertificateDer::from(id.cert.clone())],
        key: Arc::new(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.to_vec()))),
        info: id.info.clone(),
    };
    let cfg = tls::config::server_config(
        &identity,
        &tls::policy::TlsPolicy::opsys(),
        tls::config::ClientAuthMode::None,
        tls::rustls::RootCertStore::empty(),
    )
    .unwrap();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut e = tls::engine::Engine::server(cfg).unwrap();
        let _ = e.complete_io(&mut s);
    });
    let r = run(port, true);
    server.join().unwrap();
    assert_eq!(r.state, State::Done, "{:?}", r.lines);
    assert_eq!(r.lines.last().unwrap().id, "TCP1D28");
    assert_eq!(fact(&r, "Certificate subject"), "CN=diag.test");
    assert!(fact(&r, "TLS protocol").starts_with("TLSV1."));
    assert!(!fact(&r, "Cipher suite").is_empty());
}
