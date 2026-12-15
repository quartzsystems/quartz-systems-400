// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The `QTOCNETSTS` neighbour lists called from an IR program as OS
//! linkage procedures: the generic header, the input and header
//! sections, the entries, a format or line not known, the refused
//! `QtocRmvARPTblE`.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::rc::Rc;

use mi::MemUserSpaces;
use mi::exec::Program;
use sysapi::MemProvider;
use sysapi::netsts::Neighbor;

fn hex(b: &[u8]) -> String {
    b.iter().fold(String::new(), |mut s, c| {
        let _ = write!(s, "{c:02X}");
        s
    })
}

fn chars_static(name: &str, s: &str, n: usize) -> String {
    let mut b = ccsid::to_ebcdic(s).unwrap();
    b.resize(n, 0x40);
    format!("static ${name}: bytes({n}) inz(x\"{}\")\n", hex(&b))
}

fn bin4(b: &[u8], off: usize) -> i32 {
    i32::from_be_bytes(b[off..off + 4].try_into().unwrap())
}

fn chars(b: &[u8], off: usize, n: usize) -> String {
    ccsid::decode_trimmed(&b[off..off + n])
}

fn neighbor(addr: &str, line: &str, nud: u16) -> Neighbor {
    Neighbor {
        addr: addr.parse().ok(),
        lladdr: vec![0x52, 0x55, 0x0a, 0x00, 0x02, 0x02],
        line: line.into(),
        nud,
        router: false,
        changed: ("12/15/26".into(), "09:00:00".into()),
        age: Some(4),
        ucast: 3,
        mcast: 3,
        delay: 5,
    }
}

/// Run `proc` (one call of `api` with format `fmt` and line `line`)
/// over a provider holding `cache`.
fn call(api: &str, fmt: &str, line: &str, cache: Option<Vec<Neighbor>>) -> Program {
    let text = format!(
        "
module T
extern sysapi QUSCRTUS($n: char(20), $a: char(10), $s: i32, $i: char(1), $au: char(10), $t: char(50), $r: char(10), $err: char(16))
extern proc {api}(byval $us: ptr, byval $f: ptr, byval $l: ptr, byval $e: ptr) -> i32
static $us: char(20) inz(\"NBRLIST   QGPL \")
static $attr: char(10) inz(\"USRSPC\")
static $size: i32 inz(16)
static $init: char(1) inz(x\"00\")
static $auth: char(10) inz(\"*ALL\")
static $text: char(50)
static $no: char(10) inz(\"*NO\")
static $err: char(16) inz(x\"00000010000000000000000000000000\")
static $err2: char(16) inz(x\"00000010000000000000000000000000\")
{}{}proc T() entry {{
L0:
  sysapi QUSCRTUS($us, $attr, $size, $init, $auth, $text, $no, $err)
  %u = addr $us
  %f = addr $fmt
  %l = addr $line
  %e = addr $err2
  %r = callb {api}(%u, %f, %l, %e)
  ret
}}
",
        chars_static("fmt", fmt, 8),
        chars_static("line", line, 10),
    );
    let mut p = Program::from_text(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    p.job()
        .usrspcs
        .set_source(Box::new(MemUserSpaces::default()));
    let mut mem = MemProvider::default();
    mem.neighbors = cache;
    sysapi::install(p.job(), Rc::new(RefCell::new(mem)));
    p.call_entry().unwrap_or_else(|e| panic!("{e}"));
    p
}

fn error_of(p: &Program) -> String {
    let e = p.static_bytes("err2").unwrap();
    if bin4(&e, 4) == 0 {
        String::new()
    } else {
        chars(&e, 8, 7)
    }
}

fn space(p: &mut Program) -> Vec<u8> {
    p.job()
        .usrspcs
        .mapped("NBRLIST", "QGPL")
        .expect("the list space")
        .to_vec()
}

fn cache() -> Vec<Neighbor> {
    vec![
        neighbor("10.0.2.2", "ETHLINE", 0x02),
        neighbor("fe80::2", "ETHLINE", 0x04),
        neighbor("ff02::1", "ETHLINE", 0x40),
        neighbor("10.1.1.1", "ETHLINE2", 0x02),
    ]
}

#[test]
fn the_arp_table_of_a_line() {
    let mut p = call("QtocLstPhyIfcARPTbl", "ARPT0100", "ETHLINE", Some(cache()));
    assert_eq!(error_of(&p), "");
    let us = space(&mut p);
    assert_eq!(chars(&us, 72, 8), "ARPT0100");
    assert_eq!(chars(&us, 80, 10), "QtocLstPhy");
    let input = usize::try_from(bin4(&us, 108)).unwrap();
    assert_eq!(chars(&us, input + 28, 10), "ETHLINE");
    let head = usize::try_from(bin4(&us, 116)).unwrap();
    assert_eq!(chars(&us, head, 10), "NBRLIST");
    assert_eq!(chars(&us, head + 10, 10), "QGPL");
    assert_eq!(chars(&us, head + 20, 10), "ETHLINE");
    let (n, size) = (bin4(&us, 132), bin4(&us, 136));
    assert_eq!((n, size), (1, 92), "the IPv4 entry of the line only");
    let off = usize::try_from(bin4(&us, 124)).unwrap();
    assert_eq!(chars(&us, off, 15), "10.0.2.2");
    assert_eq!(chars(&us, off + 58, 17), "52:55:0A:00:02:02");
}

#[test]
fn the_neighbour_table_of_every_line() {
    let mut p = call("QtocLstNeighborTbl", "NNCT0100", "*ALL", Some(cache()));
    assert_eq!(error_of(&p), "");
    let us = space(&mut p);
    let (n, size) = (bin4(&us, 132), bin4(&us, 136));
    assert_eq!((n, size), (1, 168), "the multicast entry is not listed");
    let off = usize::try_from(bin4(&us, 124)).unwrap();
    assert_eq!(chars(&us, off, 45), "fe80::2");
    assert_eq!(bin4(&us, off + 108), 3, "stale");
}

#[test]
fn refusals() {
    let p = call("QtocLstNeighborTbl", "NNCT0200", "*ALL", Some(cache()));
    assert_eq!(error_of(&p), "CPF3C21");
    let p = call("QtocLstPhyIfcARPTbl", "ARPT0100", "NOLINE", Some(cache()));
    assert_eq!(error_of(&p), "TCP9509");
    let p = call("QtocLstPhyIfcARPTbl", "ARPT0100", "*ALL", None);
    assert_eq!(error_of(&p), "TCP2640");
    let p = call("QtocRmvARPTblE", "ARPT0100", "ETHLINE", Some(cache()));
    assert_eq!(error_of(&p), "CPF9898");
}
