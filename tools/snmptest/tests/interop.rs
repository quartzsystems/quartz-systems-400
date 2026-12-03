// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! snmptest against Net-SNMP: the suites against `snmpd` started from a
//! temporary configuration, and the receiver against `snmptrap` and
//! `snmpinform`. Ignored (run with `-- --ignored`); each test passes with a
//! note when the Net-SNMP program is not on `PATH`.

use std::fmt::Write as _;
use std::net::UdpSocket;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use snmptest::client::Session;
use snmptest::notify::Receiver;
use snmptest::usm::{AuthProto, PrivProto, User, user};
use snmptest::wire::{Oid, PduKind, Version, mib};
use snmptest::{cli, target::hex};

fn which(prog: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(prog))
        .find(|p| p.is_file())
}

fn free_port() -> u16 {
    UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn net_snmp_auth(a: AuthProto) -> &'static str {
    match a {
        AuthProto::None => "",
        AuthProto::Md5 => "MD5",
        AuthProto::Sha1 => "SHA",
        AuthProto::Sha224 => "SHA-224",
        AuthProto::Sha256 => "SHA-256",
        AuthProto::Sha384 => "SHA-384",
        AuthProto::Sha512 => "SHA-512",
    }
}

fn net_snmp_priv(p: PrivProto) -> &'static str {
    match p {
        PrivProto::None => "",
        PrivProto::Des => "DES",
        PrivProto::Aes128 => "AES",
        PrivProto::Aes192 => "AES-192",
        PrivProto::Aes256 => "AES-256",
    }
}

struct Snmpd {
    child: Child,
    dir: PathBuf,
    port: u16,
}

impl Drop for Snmpd {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn config(port: u16, trap_port: u16, users: &[User]) -> String {
    let mut c = format!(
        "agentAddress udp:127.0.0.1:{port}\n\
         rocommunity public 127.0.0.1\n\
         rwcommunity private 127.0.0.1\n\
         authtrapenable 1\n\
         sysservices 72\n\
         trap2sink 127.0.0.1:{trap_port} public\n\
         informsink 127.0.0.1:{trap_port} public\n"
    );
    for u in users {
        match (u.auth, u.privacy) {
            (AuthProto::None, _) => {
                let _ = write!(c, "createUser {}\nrwuser {} noauth\n", u.name, u.name);
            }
            (a, PrivProto::None) => {
                let _ = write!(
                    c,
                    "createUser {} {} \"{}\"\nrwuser {} auth\n",
                    u.name,
                    net_snmp_auth(a),
                    u.auth_pw,
                    u.name
                );
            }
            (a, p) => {
                let _ = write!(
                    c,
                    "createUser {} {} \"{}\" {} \"{}\"\nrwuser {} priv\n",
                    u.name,
                    net_snmp_auth(a),
                    u.auth_pw,
                    net_snmp_priv(p),
                    u.priv_pw,
                    u.name
                );
            }
        }
    }
    c
}

fn start(snmpd: &Path, trap_port: u16, users: &[User]) -> Snmpd {
    let port = free_port();
    let dir = std::env::temp_dir().join(format!("snmptest-snmpd-{}-{port}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let conf = dir.join("snmpd.conf");
    std::fs::write(&conf, config(port, trap_port, users)).unwrap();
    let child = Command::new(snmpd)
        .args(["-f", "-Lo", "-C", "-c"])
        .arg(&conf)
        .arg("-p")
        .arg(dir.join("snmpd.pid"))
        .env("SNMP_PERSISTENT_DIR", &dir)
        .env("MIBS", "")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let d = Snmpd { child, dir, port };
    let peer = ([127, 0, 0, 1], port).into();
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        let mut s =
            Session::community(peer, Version::V2c, "public", Duration::from_millis(300)).unwrap();
        if s.get_one(&Oid::new(mib::SYS_DESCR)).is_ok() {
            return d;
        }
    }
    panic!("snmpd did not answer on {port}");
}

fn run(args: &str) -> (i32, String) {
    let v: Vec<String> = args.split_whitespace().map(str::to_string).collect();
    let mut out = Vec::new();
    let code = cli::run(&v, &|_| None, &mut out);
    (code, String::from_utf8(out).unwrap())
}

#[test]
#[ignore = "needs Net-SNMP's snmpd on PATH"]
fn suites_against_snmpd() {
    let Some(snmpd) = which("snmpd") else {
        eprintln!("snmpd not on PATH: skipped");
        return;
    };
    let users = user::matrix();
    let trap_port = free_port();
    let d = start(&snmpd, trap_port, &users);
    let specs: Vec<String> = users.iter().map(User::spec).collect();
    // Net-SNMP drops an answer past msgMaxSize ("send response: Too long
    // in its log) where RFC 3412 wants tooBig: too-big is left out.
    let (code, out) = run(&format!(
        "run --target 127.0.0.1:{} --timeout 2 --write-community private --users {} -u STSHA \
         --suite read,errors,v3,set,traps --trap-port {trap_port} --trap-wait 10 \
         --expect-traps authenticationFailure,inform --skip too-big",
        d.port,
        specs.join(",")
    ));
    println!("{out}");
    assert_eq!(code, 0, "{out}");
    // A record of snmpd's walk compares equal with itself.
    let rec = d.dir.join("structure.txt");
    let (code, out) = run(&format!(
        "record --target 127.0.0.1:{} --root 1.3.6.1.2.1.1 --out {}",
        d.port,
        rec.display()
    ));
    assert_eq!(code, 0, "{out}");
    let (code, out) = run(&format!(
        "run --target 127.0.0.1:{} --suite structure --root 1.3.6.1.2.1.1 --record {}",
        d.port,
        rec.display()
    ));
    assert_eq!(code, 0, "{out}");
}

#[test]
#[ignore = "needs Net-SNMP's snmptrap and snmpinform on PATH"]
fn receiver_against_snmptrap() {
    let (Some(trap), Some(inform)) = (which("snmptrap"), which("snmpinform")) else {
        eprintln!("snmptrap or snmpinform not on PATH: skipped");
        return;
    };
    let users = user::matrix();
    let mut r = Receiver::bind(([127, 0, 0, 1], 0).into(), users.clone()).unwrap();
    let to = format!("127.0.0.1:{}", r.local_addr().unwrap().port());
    let send = |prog: &Path, args: Vec<String>| {
        let mut c = Command::new(prog);
        c.env("MIBS", "")
            .args(&args)
            .arg(&to)
            .args(["", "1.3.6.1.6.3.1.1.5.4"]);
        c.stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    };
    let mut children = vec![
        send(
            &trap,
            vec!["-v".into(), "2c".into(), "-c".into(), "public".into()],
        ),
        send(
            &inform,
            vec!["-v".into(), "2c".into(), "-c".into(), "public".into()],
        ),
    ];
    // v1: enterprise, agent, generic 3 (linkUp), specific, uptime.
    let mut v1 = Command::new(&trap);
    v1.env("MIBS", "").args([
        "-v",
        "1",
        "-c",
        "public",
        &to,
        "1.3.6.1.4.1.32473.400",
        "127.0.0.1",
        "3",
        "0",
        "",
    ]);
    children.push(
        v1.stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let sender_engine = b"\x80\x00\x7e\xd9\x04netsnmp".to_vec();
    for u in users
        .iter()
        .filter(|u| u.privacy != PrivProto::None || u.auth == AuthProto::None)
    {
        let mut a = vec!["-v".to_string(), "3".into(), "-u".into(), u.name.clone()];
        match u.level() {
            snmptest::usm::Level::NoAuthNoPriv => a.extend(["-l".into(), "noAuthNoPriv".into()]),
            _ => a.extend([
                "-l".into(),
                "authPriv".into(),
                "-a".into(),
                net_snmp_auth(u.auth).into(),
                "-A".into(),
                u.auth_pw.clone(),
                "-x".into(),
                net_snmp_priv(u.privacy).into(),
                "-X".into(),
                u.priv_pw.clone(),
            ]),
        }
        let mut t = a.clone();
        t.extend(["-e".into(), format!("0x{}", hex(&sender_engine))]);
        children.push(send(&trap, t));
        children.push(send(&inform, a));
    }
    let sent = children.len();
    let mut got = Vec::new();
    let end = Instant::now() + Duration::from_secs(30);
    while got.len() < sent && Instant::now() < end {
        if let Some(n) = r.recv(Duration::from_secs(1)).unwrap() {
            got.push(n);
        }
    }
    for mut c in children {
        let _ = c.kill();
        let _ = c.wait();
    }
    let informs = got
        .iter()
        .filter(|n| n.kind == PduKind::Inform && n.acked)
        .count();
    assert_eq!(got.len(), sent, "dropped: {:?}", r.dropped);
    assert!(
        got.iter().all(|n| n.generic_name() == Some("linkUp")),
        "{got:?}"
    );
    assert!(informs >= 2, "{got:?}");
}
