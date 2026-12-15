// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The DNS engine against the fixture server on loopback: answers,
//! `NXDOMAIN`, a time-out, the TCP fallback, a zone transfer and a
//! signed update.

use std::net::SocketAddr;
use std::time::Duration;

use nettools::dns::Name;
use nettools::dns::client::{self, ClientError, Options};
use nettools::dns::fixture::{Server, sample};
use nettools::dns::tsig::Key;
use nettools::dns::types::{class, rcode, rtype};
use nettools::dns::update::Session;
use nettools::dns::wire::{Edns, Message, Rdata};

fn server() -> Server {
    Server::start("127.0.0.1:0".parse().unwrap(), sample()).unwrap()
}

fn opts(addr: SocketAddr) -> Options {
    Options {
        servers: vec![addr],
        timeout: Duration::from_millis(500),
        tries: 2,
        ..Options::default()
    }
}

fn ask(s: &Server, name: &str, t: u16, edns: bool) -> Result<client::Exchange, ClientError> {
    let mut q = Message::query(
        client::new_id(),
        Name::parse(name).unwrap(),
        t,
        class::IN,
        true,
    );
    if edns {
        q.additional.push(
            Edns {
                udp_size: 1232,
                ..Edns::default()
            }
            .record(),
        );
    }
    client::exchange(&q.encode().unwrap(), &opts(s.addr))
}

#[test]
fn forward_reverse_mx_txt() {
    let s = server();
    let x = ask(&s, "www.example.test", rtype::A, true).unwrap();
    assert!(x.answer.header.aa);
    assert_eq!(x.answer.answers[0].data, Rdata::A([192, 0, 2, 10].into()));
    let x = ask(&s, "10.2.0.192.in-addr.arpa", rtype::PTR, false).unwrap();
    assert_eq!(
        x.answer.answers[0].data,
        Rdata::Name(Name::parse("www.example.test").unwrap())
    );
    let x = ask(&s, "example.test", rtype::MX, false).unwrap();
    assert_eq!(x.answer.answers.len(), 1);
    let x = ask(&s, "example.test", rtype::TXT, false).unwrap();
    assert_eq!(
        x.answer.answers[0].data,
        Rdata::Strings(vec![b"v=spf1 -all".to_vec()])
    );
    let x = ask(&s, "alias.example.test", rtype::A, false).unwrap();
    assert_eq!(x.answer.answers.len(), 2);
}

#[test]
fn nxdomain_and_nodata() {
    let s = server();
    let x = ask(&s, "nosuch.example.test", rtype::A, false).unwrap();
    assert_eq!(x.answer.rcode(), rcode::NXDOMAIN);
    assert_eq!(x.answer.authority[0].rtype, rtype::SOA);
    let x = ask(&s, "mail.example.test", rtype::MX, false).unwrap();
    assert_eq!(x.answer.rcode(), rcode::NOERROR);
    assert!(x.answer.answers.is_empty());
}

#[test]
fn time_out() {
    let s = server();
    let e = ask(&s, "x.slow.example.test", rtype::A, false).unwrap_err();
    assert_eq!(e, ClientError::TimedOut);
}

#[test]
#[allow(clippy::many_single_char_names)]
fn truncated_answers_come_over_tcp() {
    let s = server();
    let x = ask(&s, "big.example.test", rtype::TXT, true).unwrap();
    assert!(x.tcp);
    let Rdata::Strings(v) = &x.answer.answers[0].data else {
        panic!("not text")
    };
    assert_eq!(v.len(), 16);
    let mut o = opts(s.addr);
    o.ignore_truncation = true;
    let q = Message::query(
        1,
        Name::parse("big.example.test").unwrap(),
        rtype::TXT,
        1,
        true,
    );
    let x = client::exchange(&q.encode().unwrap(), &o).unwrap();
    assert!(!x.tcp && x.answer.header.tc);
}

#[test]
fn zone_transfer() {
    let s = server();
    let q = Message::query(
        9,
        Name::parse("example.test").unwrap(),
        rtype::AXFR,
        1,
        false,
    );
    let mut records = 0;
    let (_, _, n) = client::transfer(&q.encode().unwrap(), &opts(s.addr), &mut |m, _| {
        records += m.answers.len();
    })
    .unwrap();
    assert_eq!(n, 2);
    assert_eq!(records, 12);
}

#[test]
fn signed_update() {
    let mut data = sample();
    let key = Key::from_spec("hmac-sha256:upd.example.test:c2VjcmV0c2VjcmV0").unwrap();
    data.update_key = Some(key.clone());
    let s = Server::start("127.0.0.1:0".parse().unwrap(), data).unwrap();
    let mut u = Session::new(Vec::new());
    u.timeout = Duration::from_millis(500);
    let mut out = String::new();
    u.line(
        &format!("server {} {}", s.addr.ip(), s.addr.port()),
        &mut out,
    );
    u.line("zone example.test", &mut out);
    u.line("update add new.example.test 300 A 192.0.2.99", &mut out);
    u.line("send", &mut out);
    assert_eq!(out, "update failed: NOTAUTH\n");
    out.clear();
    u.failed = false;
    u.key = Some(key);
    u.line("update add new.example.test 300 A 192.0.2.99", &mut out);
    u.line("send", &mut out);
    assert_eq!(out, "", "{out}");
    assert!(!u.failed);
    let x = ask(&s, "new.example.test", rtype::A, false).unwrap();
    assert_eq!(x.answer.answers[0].data, Rdata::A([192, 0, 2, 99].into()));
    u.line("prereq nxdomain new.example.test", &mut out);
    u.line("update delete new.example.test", &mut out);
    u.line("send", &mut out);
    assert_eq!(out, "update failed: YXDOMAIN\n");
}
