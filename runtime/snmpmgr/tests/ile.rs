// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! An IR program calling `QTOMEAPI` as an ILE program does: `snmpGet`
//! with a community, then `snmpDiscover_v3`, `snmpGet_v3` (whose control
//! block pointer travels on the stack after a pad) and
//! `snmpFreeAuthCB_v3`; and `QTOSSAPI`'s `connectSNMP` and `mkDPIayt`,
//! refused.

mod common;

use std::fmt::Write as _;

use common::{Fixture, agent};
use mi::FatPtr;
use mi::exec::Program;

fn hex(b: &[u8]) -> String {
    b.iter().fold(String::new(), |mut s, c| {
        let _ = write!(s, "{c:02X}");
        s
    })
}

fn lit(name: &str, t: &str) -> String {
    let mut b = ccsid::to_ebcdic(t).unwrap();
    b.push(0);
    format!("static ${name}: bytes({}) inz(x\"{}\")\n", b.len(), hex(&b))
}

fn program(host: &str) -> String {
    let mut statics = String::new();
    statics += &lit("host", host);
    // The community goes as it is: ASCII, as the agent has it.
    let _ = writeln!(
        statics,
        "static $comm: bytes(6) inz(x\"{}\")",
        hex(b"public")
    );
    statics += &lit("user", "reader");
    statics += &lit("oid", "1.3.6.1.2.1.1.4.0");
    statics += &lit("queue", "QSNMPSA");
    format!(
        "
module SNMPT
extern proc snmpGet(byval $p: ptr, byval $h: ptr, byval $t: i32, byval $c: ptr, byval $l: i32) -> i32
extern proc snmpDiscover_v3(byval $h: ptr, byval $t: i32, byval $cb: ptr) -> i32
extern proc snmpGet_v3(byval $p: ptr, byval $h: ptr, byval $t: i32, byval $u: ptr, byval $cb: ptr) -> i32
extern proc snmpFreeAuthCB_v3(byval $cb: ptr) -> i32
extern proc connectSNMP(byval $q: ptr, byval $l: ptr, byval $t: i32) -> i32
extern proc mkDPIayt() -> ptr
{statics}
static $pdu: struct {{ kind: i32, es: i32, ei: i32, pad: i32, vb: ptr }}
static $vb: struct {{ next: ptr, oid: ptr, asn: i32, len: i32, pad: bytes(8), val: ptr }}
static $val: bytes(64)
static $val3: bytes(64)
static $cb: ptr
static $ayt: ptr
static $get: i32 inz(99)
static $disc: i32 inz(99)
static $get3: i32 inz(99)
static $freed: i32 inz(99)
static $conn: i32 inz(99)
proc SNMPT() entry {{
L0:
  store $pdu.kind, -1610612736
  %vb = addr $vb
  store $pdu.vb, %vb
  %o = addr $oid
  store $vb.oid, %o
  store $vb.len, 64
  %v = addr $val
  store $vb.val, %v
  %p = addr $pdu
  %h = addr $host
  %c = addr $comm
  %rc = callb snmpGet(%p, %h, 5, %c, 6)
  store $get, %rc
  %cb = addr $cb
  %rd = callb snmpDiscover_v3(%h, 5, %cb)
  store $disc, %rd
  store $vb.len, 64
  %v3 = addr $val3
  store $vb.val, %v3
  %u = addr $user
  %r3 = callb snmpGet_v3(%p, %h, 5, %u, %cb)
  store $get3, %r3
  %rf = callb snmpFreeAuthCB_v3(%cb)
  store $freed, %rf
  %q = addr $queue
  %rn = callb connectSNMP(%q, %q, 5)
  store $conn, %rn
  %a = callb mkDPIayt()
  store $ayt, %a
  ret
}}
"
    )
}

fn bin4(p: &Program, name: &str) -> i32 {
    let b = p.static_bytes(name).unwrap();
    i32::from_be_bytes(b[..4].try_into().unwrap())
}

#[test]
fn an_ile_program_gets_through_the_bound_procedures() {
    Fixture::new().set();
    let (_agent, a) = agent();
    let mut p = Program::from_text(&program(&a.to_string())).unwrap_or_else(|e| panic!("{e}"));
    snmpmgr::install(p.job());
    p.call_entry().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(bin4(&p, "get"), 0);
    assert_eq!(&p.static_bytes("val").unwrap()[..11], b"Operations\0");
    assert_eq!(bin4(&p, "disc"), 0);
    assert_eq!(bin4(&p, "get3"), 0);
    assert_eq!(&p.static_bytes("val3").unwrap()[..11], b"Operations\0");
    let vb = p.static_bytes("vb").unwrap();
    assert_eq!(vb[32], snmpmgr::consts::asn::OCTET_STRING);
    assert_eq!(i32::from_be_bytes(vb[36..40].try_into().unwrap()), 10);
    assert_eq!(bin4(&p, "freed"), 0);
    let cb: [u8; 16] = p.static_bytes("cb").unwrap()[..16].try_into().unwrap();
    assert!(FatPtr::from_bytes(&cb).is_null(), "freed blocks are nulled");
    assert_eq!(bin4(&p, "conn"), snmpmgr::consts::SNMPSA_RC_NOAGENT);
    let ayt: [u8; 16] = p.static_bytes("ayt").unwrap()[..16].try_into().unwrap();
    assert!(FatPtr::from_bytes(&ayt).is_null());
    snmpmgr::uninstall(p.job());
}
