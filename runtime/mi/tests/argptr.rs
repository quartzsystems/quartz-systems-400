// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! By-reference arguments as pointers (`ABI.md` §3): a pointer taken to
//! a parameter lives as long as the storage's owner, and a parameter by
//! reference and a pointer by value are one argument through a
//! procedure pointer.

use mi::{Cond, Program};

fn run(text: &str) -> Program {
    let mut p = Program::from_text(text).unwrap_or_else(|e| panic!("{e}"));
    p.call_entry().unwrap_or_else(|e| panic!("{e}"));
    p
}

fn int(p: &Program, name: &str) -> i64 {
    let b = p.static_bytes(name).unwrap_or_else(|| panic!("no {name}"));
    match b.len() {
        4 => i64::from(i32::from_be_bytes(b[..4].try_into().unwrap())),
        _ => i64::from_be_bytes(b[..8].try_into().unwrap()),
    }
}

#[test]
fn addr_of_a_parameter_lives_as_long_as_its_owner() {
    let mut p = run(r"
module KEEP
static $keep: ptr
static $hp: ptr
based $hb: i32 on $hp
static $got: i32
static $passed: i32
static $sub: i32
static $same: i64
static $gone: i32
type Pair = struct { a: i32, b: i32 }
proc TAKE($v: i32) {
L0:
  %p = addr $v
  store $keep, %p
  ret
}
proc PASS($v: i32) {
L0:
  callb TAKE($v)
  ret
}
proc HALF($r: Pair) {
L0:
  callb TAKE($r.b)
  ret
}
proc INNER() {
  auto $mine: i32 inz(1)
L0:
  callb TAKE($mine)
  ret
}
proc KEEP() entry {
  auto $x: i32 inz(77)
  auto $y: i32 inz(88)
  auto $pr: Pair
L0:
  callb TAKE($x)
  %k = load $keep
  %v = load [%k]:i32
  store $got, %v
  callb PASS($y)
  %k2 = load $keep
  %v2 = load [%k2]:i32
  store $passed, %v2
  store $pr.b, 99
  callb HALF($pr)
  %k3 = load $keep
  %v3 = load [%k3]:i32
  store $sub, %v3
  %h = alloc 8
  store $hp, %h
  callb TAKE($hb)
  %k4 = load $keep
  %d = ptrdiff %k4, %h
  store $same, %d
  callb INNER()
  %k5 = load $keep
  monitor M, MCH3402 -> GONE
  %w = load [%k5]:i32
  store $gone, %w
  endmon M
  ret
GONE:
  store $gone, -1
  ret
}
");
    assert_eq!(int(&p, "got"), 77, "the caller's automatic outlives TAKE");
    assert_eq!(
        int(&p, "passed"),
        88,
        "passed on, the owner stays the caller"
    );
    assert_eq!(int(&p, "sub"), 99, "a subfield of a parameter passed on");
    assert_eq!(int(&p, "same"), 0, "a heap block's pointer is the block's");
    assert_eq!(int(&p, "gone"), -1, "INNER's automatic died with INNER");
    let j = p.job();
    assert_eq!(
        j.handled
            .iter()
            .map(|e| e.cond.unwrap())
            .collect::<Vec<_>>(),
        vec![Cond::Mch3402]
    );
    assert!(!j.pending());
}

#[test]
fn by_reference_and_pointer_by_value_are_one_argument() {
    let mut p = run(r"
module XCHG
proto BYREF($v: i32)
proto BYPTR(byval $p: ptr)
static $sum: i32
static $kept: i32
static $keep: ptr
proc ADDREF($v: i32) {
L0:
  %v = load $v
  %v = add %v, 1
  store $v, %v
  ret
}
proc ADDPTR(byval $p: ptr) {
L0:
  %p = load $p
  %v = load [%p]:i32
  %v = add %v, 10
  store [%p]:i32, %v
  store $keep, %p
  ret
}
proc XCHG() entry {
  auto $x: i32 inz(5)
L0:
  %f = procaddr ADDREF
  %px = addr $x
  callpp %f as BYPTR(%px)
  %g = procaddr ADDPTR
  callpp %g as BYREF($x)
  %x = load $x
  store $sum, %x
  %k = load $keep
  %y = load [%k]:i32
  %y = add %y, 1000
  store $kept, %y
  ret
}
");
    assert_eq!(int(&p, "sum"), 16, "5, 1 through BYPTR, 10 through BYREF");
    assert_eq!(int(&p, "kept"), 1016, "the pointer ADDPTR kept is XCHG's");
    assert!(!p.job().pending());
}

#[test]
fn an_omitted_parameter_s_address_is_null() {
    let p = run(r"
module OMIT
static $null: i32
static $raised: i32
proc OPT($v: i32 *OMIT) {
L0:
  %p = addr $v
  %n = cmp.eq %p, *NULL
  %i = cvt.i32 %n
  store $null, %i
  monitor M, MCH3601 -> BAD
  callb TAKE($v)
  endmon M
  ret
BAD:
  store $raised, 1
  ret
}
proc TAKE($v: i32) {
L0:
  ret
}
proc OMIT() entry {
L0:
  callb OPT(*OMIT)
  ret
}
");
    assert_eq!(int(&p, "null"), 1);
    assert_eq!(int(&p, "raised"), 1, "passing an omitted parameter on");
}
