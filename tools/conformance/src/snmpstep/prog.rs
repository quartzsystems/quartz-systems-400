// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Step 215's ILE program over `QTOMEAPI`, as `runtime/snmpmgr/tests/ile.rs`
//! calls it: `snmpGet` with a community, `snmpDiscover_v3`, `snmpGet_v3`
//! as a user, `snmpFreeAuthCB_v3`. It says what it got with `DSPLY`
//! lines: `SNMPC-GET`, `SNMPC-DISC`, `SNMPC-GET3`, `SNMPC-FREE`, each
//! followed by the return code, and `SNMPC-LEN` with the v3 value's
//! length.

/// The prototypes (`QSYSINC/H(QTOMEAPI)`'s).
const PROTOS: &str = "\
extern proc snmpGet(byval $p: ptr, byval $h: ptr, byval $t: i32, byval $c: ptr, byval $l: i32) -> i32
extern proc snmpDiscover_v3(byval $h: ptr, byval $t: i32, byval $cb: ptr) -> i32
extern proc snmpGet_v3(byval $p: ptr, byval $h: ptr, byval $t: i32, byval $u: ptr, byval $cb: ptr) -> i32
extern proc snmpFreeAuthCB_v3(byval $cb: ptr) -> i32
";

/// A byte string as IR hex.
fn hex(b: &[u8]) -> String {
    use std::fmt::Write as _;
    b.iter().fold(String::new(), |mut s, c| {
        let _ = write!(s, "{c:02X}");
        s
    })
}

/// The program `name`: `sysDescr.0` from `host` with the ASCII community
/// `community`, then as the v3 user `user`.
pub(crate) fn client(name: &str, host: &str, community: &str, user: &str) -> String {
    let text = format!(
        "; made by the SNMP steps (conformance::snmpstep::prog)
module {name}
static $host: bytes(*) inz(z\"{host}\")
static $user: bytes(*) inz(z\"{user}\")
static $oid: bytes(*) inz(z\"1.3.6.1.2.1.1.1.0\")
static $comm: bytes({}) inz(x\"{}\")
static $pdu: struct {{ kind: i32, es: i32, ei: i32, pad: i32, vb: ptr }}
static $vb: struct {{ next: ptr, oid: ptr, asn: i32, len: i32, pad: bytes(8), val: ptr }}
static $val: bytes(256)
static $cb: ptr
proc {name}() entry {{
L0:
  store $pdu.kind, -1610612736
  %vb = addr $vb
  store $pdu.vb, %vb
  %o = addr $oid
  store $vb.oid, %o
  store $vb.len, 256
  %v = addr $val
  store $vb.val, %v
  %p = addr $pdu
  %h = addr $host
  %c = addr $comm
  %rc = callb snmpGet(%p, %h, 5, %c, {})
  dsply \"SNMPC-GET\"
  dsply %rc
  %cb = addr $cb
  %rd = callb snmpDiscover_v3(%h, 5, %cb)
  dsply \"SNMPC-DISC\"
  dsply %rd
  store $vb.len, 256
  %u = addr $user
  %r3 = callb snmpGet_v3(%p, %h, 5, %u, %cb)
  dsply \"SNMPC-GET3\"
  dsply %r3
  %n = load $vb.len
  dsply \"SNMPC-LEN\"
  dsply %n
  %rf = callb snmpFreeAuthCB_v3(%cb)
  dsply \"SNMPC-FREE\"
  dsply %rf
  ret
}}
",
        community.len(),
        hex(community.as_bytes()),
        community.len()
    );
    crate::ifsapi::expand(&text, PROTOS)
}

/// The number after the `DSPLY` line `tag` in a call's output.
pub(crate) fn said(out: &str, tag: &str) -> Option<i64> {
    let lines: Vec<&str> = out.lines().map(str::trim).collect();
    let at = lines.iter().position(|l| l.ends_with(tag))?;
    lines[at + 1..].iter().find_map(|l| {
        l.split_whitespace()
            .last()
            .and_then(|w| w.parse::<i64>().ok())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_text() {
        let t = client("SNMPC", "127.0.0.1", "public", "STSHA");
        assert!(t.contains("extern proc snmpGet_v3"));
        assert!(t.contains("x\"7075626C6963\""));
        assert!(!t.contains("z\""), "literals expanded: {t}");
    }
}
