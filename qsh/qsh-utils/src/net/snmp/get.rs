// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `snmpget [options] agent OID...` and `snmpgetnext [options] agent
//! OID...`: one request for every OID given, a line for each binding
//! answered. Status 0, 1 when the agent does not answer or an OID is
//! wrong, 2 when it answers an error status.

use qsh::sys::UtilCtx;

use super::{Tool, oid, setup};

const GET_USAGE: &str = "\
usage: snmpget [options] agent OID...
  -v 1|2c|3  version (3)          -c community      -u user
  -l noAuthNoPriv|authNoPriv|authPriv  -a MD5|SHA|SHA-224|SHA-256|SHA-384|SHA-512
  -A pass    -x DES|AES|AES-192|AES-256  -X pass   -3m|-3M|-3k|-3K hexkey
  -n context -E context engine ID  -e engine ID
  -t seconds (1)  -r retries (5)  -O n|q|Q|v|t  -h  -V
agent: [udp:|udp6:]host[:port]; OIDs in numbers
";

const NEXT_USAGE: &str = "\
usage: snmpgetnext [options] agent OID...
  options as snmpget's (snmpget -h)
";

/// Run `snmpget`.
pub fn run_get(cx: &mut UtilCtx<'_>) -> i32 {
    run(cx, "snmpget", GET_USAGE, false)
}

/// Run `snmpgetnext`.
pub fn run_next(cx: &mut UtilCtx<'_>) -> i32 {
    run(cx, "snmpgetnext", NEXT_USAGE, true)
}

fn run(cx: &UtilCtx<'_>, name: &'static str, usage: &'static str, next: bool) -> i32 {
    let t = Tool { cx, name, usage };
    let (l, s, agent, mut c) = match setup(&t, 161) {
        Ok(x) => x,
        Err(e) => return e,
    };
    if !l.app().is_empty() {
        return t.fail(&format!(
            "-C{}: the application options are not supported by {name}.",
            l.app()
        ));
    }
    if l.operands.len() < 2 {
        return t.bad_usage("No object identifiers were given.");
    }
    let mut oids = Vec::new();
    for o in &l.operands[1..] {
        match oid(o) {
            Ok(o) => oids.push(o),
            Err(e) => return t.fail(&e),
        }
    }
    let r = if next {
        c.get_next(&oids)
    } else {
        c.get(&oids)
    };
    let pdu = match r {
        Ok(p) => p,
        Err(e) => return t.client_error(&agent, &e),
    };
    if pdu.error_status != 0 {
        return t.packet_error(pdu.error_status, pdu.error_index, &oids);
    }
    for vb in &pdu.varbinds {
        t.say(&s.out.line(vb));
    }
    0
}
