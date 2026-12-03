// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `snmpset [options] agent OID TYPE VALUE...`: one Set of every triple,
//! then the agent's answer printed as `snmpget` prints it. Status 0, 1
//! for no answer or a bad triple, 2 for an error status.

use qsh::sys::UtilCtx;

use super::{Tool, setup, values};

const USAGE: &str = "\
usage: snmpset [options] agent OID TYPE VALUE...
  TYPE: i integer, u unsigned, c counter, C counter64, t timeticks,
        a IP address, o OID, s string, x hex string, d decimal string, n null
  options as snmpget's (snmpget -h)
";

/// Run `snmpset`.
pub fn run(cx: &mut UtilCtx<'_>) -> i32 {
    let t = Tool {
        cx,
        name: "snmpset",
        usage: USAGE,
    };
    let (l, s, agent, mut c) = match setup(&t, 161) {
        Ok(x) => x,
        Err(e) => return e,
    };
    if !l.app().is_empty() {
        return t.fail(&format!(
            "-C{}: the application options are not supported by snmpset.",
            l.app()
        ));
    }
    if l.operands.len() < 4 {
        return t.bad_usage("An OID, a type and a value are needed.");
    }
    let binds = match values::triples(&l.operands[1..]) {
        Ok(b) => b,
        Err(e) => return t.fail(&e),
    };
    let asked: Vec<_> = binds.iter().map(|b| b.oid.clone()).collect();
    let pdu = match c.set(binds) {
        Ok(p) => p,
        Err(e) => return t.client_error(&agent, &e),
    };
    if pdu.error_status != 0 {
        return t.packet_error(pdu.error_status, pdu.error_index, &asked);
    }
    for vb in &pdu.varbinds {
        t.say(&s.out.line(vb));
    }
    0
}
