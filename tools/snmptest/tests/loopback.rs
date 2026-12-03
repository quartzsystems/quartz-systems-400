// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The client, the command line and every suite against the fake agent of
//! `common` on loopback.

mod common;

use std::net::UdpSocket;
use std::time::Duration;

use snmptest::client::send::{self, Notice};
use snmptest::client::{How, Session, walk};
use snmptest::notify::Receiver;
use snmptest::usm::{User, user};
use snmptest::wire::{Oid, PduKind, Value, Version, mib};
use snmptest::{Outcome, cli};

fn run(args: &str) -> (i32, String) {
    let v: Vec<String> = args.split_whitespace().map(str::to_string).collect();
    let mut out = Vec::new();
    let code = cli::run(&v, &|_| None, &mut out);
    (code, String::from_utf8(out).unwrap())
}

/// A handful of the matrix: every authentication and every privacy
/// protocol at least once, and one user without either.
fn some_users() -> Vec<User> {
    let want = [
        "STNOAUTH",
        "STMD5",
        "STMD5DES",
        "STSHA",
        "STSHA224AES",
        "STSHA256AES192",
        "STSHA512AES256",
        "STSHA384DES",
    ];
    user::matrix()
        .into_iter()
        .filter(|u| want.contains(&u.name.as_str()))
        .collect()
}

fn free_port() -> u16 {
    UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[test]
fn every_suite_passes_against_the_fake() {
    let users = some_users();
    let trap_port = free_port();
    let fake = common::Fake::start(&users, Some(([127, 0, 0, 1], trap_port).into()));
    let specs: Vec<String> = users.iter().map(User::spec).collect();
    let dir = std::env::temp_dir().join(format!("snmptest-loopback-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rec = dir.join("structure.txt");
    let (code, out) = run(&format!(
        "record --target {} --out {}",
        fake.addr,
        rec.display()
    ));
    assert_eq!(code, 0, "{out}");
    let (code, out) = run(&format!(
        "run --target {} --timeout 1 --write-community private --users {} -u STSHA \
         --trap-port {trap_port} --trap-wait 5 --expect-traps coldStart,linkDown,authenticationFailure,inform \
         --record {}",
        fake.addr,
        specs.join(","),
        rec.display()
    ));
    println!("{out}");
    let fails: Vec<&str> = out.lines().filter(|l| l.starts_with("fail ")).collect();
    assert!(fails.is_empty(), "{out}");
    assert_eq!(code, 0, "{out}");
    for name in [
        "system-group",
        "too-big",
        "malformed",
        "v3-time-window",
        "v3-users",
        "set-two-at-once",
        "trap-inform",
        "structure",
    ] {
        assert!(out.contains(&format!("ok {name}\n")), "{name}:\n{out}");
    }
    assert!(
        out.contains("skip trap-warmStart: not in --expect-traps"),
        "{out}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn structure_finds_a_missing_object() {
    let fake = common::Fake::start(&[], None);
    let dir = std::env::temp_dir().join(format!("snmptest-structure-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rec = dir.join("rec.txt");
    std::fs::write(&rec, "# hand made\nscalar 1.3.6.1.2.1.1.1 OCTET-STRING\nscalar 1.3.6.1.2.1.1.42 INTEGER\nscalar 1.3.6.1.2.1.1.7 Gauge32\n").unwrap();
    let (code, out) = run(&format!(
        "run --target {} --suite structure --root 1.3.6.1.2.1.1 --record {}",
        fake.addr,
        rec.display()
    ));
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("missing 1.3.6.1.2.1.1.42"), "{out}");
    assert!(
        out.contains("1.3.6.1.2.1.1.7 is INTEGER, recorded Gauge32"),
        "{out}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn single_requests_from_the_command_line() {
    let fake = common::Fake::start(&some_users(), None);
    let a = fake.addr;
    let (code, out) = run(&format!("get --target {a} sysDescr.0 sysName.0"));
    assert_eq!(code, 0);
    assert!(
        out.contains("1.3.6.1.2.1.1.5.0 = STRING: \"fake\""),
        "{out}"
    );
    let (code, out) = run(&format!("get --target {a} -v 1 1.3.6.1.2.1.31.1.1.1.6.1"));
    assert_eq!(code, 1);
    assert!(out.contains("error: noSuchName at 1"), "{out}");
    let (_, out) = run(&format!("getnext --target {a} sysDescr"));
    assert!(out.starts_with("1.3.6.1.2.1.1.1.0 = "), "{out}");
    let (_, out) = run(&format!("getbulk --target {a} -N 1 -M 2 sysUpTime ifDescr"));
    assert_eq!(out.lines().count(), 3, "{out}");
    let (_, out) = run(&format!("walk --target {a} system"));
    let (_, bulk) = run(&format!("bulkwalk --target {a} system"));
    assert_eq!(out.lines().count(), 10, "{out}");
    assert_eq!(
        out.lines().map(|l| l.split(' ').next()).collect::<Vec<_>>(),
        bulk.lines()
            .map(|l| l.split(' ').next())
            .collect::<Vec<_>>()
    );
    let (code, out) = run(&format!("set --target {a} -c private sysLocation.0 s here"));
    assert_eq!(code, 0, "{out}");
    let (_, out) = run(&format!(
        "get --target {a} -v 3 --users STSHA256AES192:sha256:auth-stsha256aes192:aes192:priv-stsha256aes192 sysLocation.0"
    ));
    assert!(out.contains("STRING: \"here\""), "{out}");
    let (code, out) = run(&format!("set --target {a} sysContact.0 s x"));
    assert_eq!(code, 1);
    assert!(out.contains("noAccess"), "{out}");
    let (code, out) = run(&format!("get --target {a} --bogus"));
    assert_eq!(code, cli::USAGE_EXIT, "{out}");
    let (code, out) = run("users");
    assert_eq!(code, 0);
    assert!(out.contains("ADDUSRSNMP USRNAME(STSHA512AES256) AUTPCL(*HMACSHA512) AUTPWD('auth-stsha512aes256') PVYPCL(*CFBAES256) PVYPWD('priv-stsha512aes256')"), "{out}");
    let (code, out) = run("--list");
    assert_eq!(code, 0);
    assert!(out.contains("v3-wrong-digest v3"), "{out}");
}

#[test]
fn walks_and_reports() {
    let users = some_users();
    let fake = common::Fake::start(&users, None);
    let mut s =
        Session::community(fake.addr, Version::V2c, "public", Duration::from_secs(1)).unwrap();
    let w = walk(&mut s, &Oid::new(&[1, 3, 6, 1]), How::Bulk(7)).unwrap();
    assert!(w.hit_end);
    let n = walk(&mut s, &Oid::new(&[1, 3, 6, 1]), How::Next).unwrap();
    let names =
        |w: &snmptest::client::Walk| w.rows.iter().map(|(o, _)| o.clone()).collect::<Vec<_>>();
    assert_eq!(names(&w), names(&n));
    assert!(w.requests < n.requests);
    // v3 with every protocol pair in the set.
    for u in &users {
        let mut s = Session::v3(fake.addr, u.clone(), Duration::from_secs(1)).unwrap();
        let v = s.get_one(&Oid::new(mib::SYS_DESCR)).unwrap();
        assert_eq!(v.type_name(), "OCTET-STRING", "{}", u.name);
    }
}

#[test]
fn receiver_takes_traps_and_acknowledges_informs() {
    let users = some_users();
    let mut r = Receiver::bind(([127, 0, 0, 1], 0).into(), users.clone()).unwrap();
    let to = r.local_addr().unwrap();
    let n = Notice {
        trap_oid: Oid::new(mib::SNMP_TRAPS).child(&[4]),
        uptime: 1234,
        varbinds: vec![(
            Oid::new(&[1, 3, 6, 1, 2, 1, 2, 2, 1, 1, 1]),
            Value::Integer(1),
        )],
    };
    // v1, v2c and v3 traps.
    for v in [Version::V1, Version::V2c] {
        let mut s = Session::community(to, v, "public", Duration::from_secs(1)).unwrap();
        send::trap(&mut s, &n, b"\x80\x00\x7e\xd9\x04sender").unwrap();
        let got = r.recv(Duration::from_secs(2)).unwrap().unwrap();
        assert_eq!(got.generic_name(), Some("linkUp"));
        assert_eq!(got.version, v);
    }
    let u = users.iter().find(|u| u.name == "STSHA512AES256").unwrap();
    let mut s3 = Session::v3(to, u.clone(), Duration::from_secs(1)).unwrap();
    send::trap(&mut s3, &n, b"\x80\x00\x7e\xd9\x04sender").unwrap();
    let got = r.recv(Duration::from_secs(2)).unwrap().unwrap();
    assert_eq!(
        (got.version, got.principal.as_str()),
        (Version::V3, "STSHA512AES256")
    );
    // Informs need the receiver to answer, so it runs on its own thread.
    let t = std::thread::spawn(move || {
        let mut got = Vec::new();
        while let Ok(Some(x)) = r.recv(Duration::from_secs(3)) {
            got.push(x);
        }
        got
    });
    let mut s = Session::community(to, Version::V2c, "public", Duration::from_secs(1)).unwrap();
    let p = send::inform(&mut s, &n).unwrap();
    assert_eq!(p.kind, PduKind::Response);
    let mut s3 = Session::v3(to, u.clone(), Duration::from_secs(1)).unwrap();
    let p = send::inform(&mut s3, &n).unwrap();
    assert_eq!(p.varbinds.len(), 3);
    let got = t.join().unwrap();
    assert_eq!(got.len(), 2);
    assert!(got.iter().all(|g| g.acked && g.kind == PduKind::Inform));
}

#[test]
fn reports_and_timeouts() {
    let fake = common::Fake::start(&some_users(), None);
    let mut s =
        Session::community(fake.addr, Version::V2c, "wrong", Duration::from_millis(300)).unwrap();
    s.retries = 0;
    assert!(s.get(&[Oid::new(mib::SYS_DESCR)]).unwrap_err().is_timeout());
    let out = snmptest::scenarios::run(
        &snmptest::scenarios::Ctx::new(
            snmptest::target::Target::from_args(
                &["run", "--target", &fake.addr.to_string(), "--suite", "v3"].map(str::to_string),
                &|_| None,
            )
            .unwrap(),
        )
        .unwrap(),
    );
    // No users: the scenarios that need one skip; the rest pass.
    assert!(
        matches!(out.get("v3-discovery"), Some(Outcome::Ok(_))),
        "{out}"
    );
    assert!(
        matches!(out.get("v3-unknown-user"), Some(Outcome::Ok(_))),
        "{out}"
    );
    assert!(
        matches!(out.get("v3-wrong-digest"), Some(Outcome::Skip(_))),
        "{out}"
    );
}
