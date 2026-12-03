// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `snmpwalk [options] agent [OID]` (`GetNext`) and `snmpbulkwalk
//! [options] agent [OID]` (`GetBulk`): every object below the OID
//! (`mib-2`, `.1.3.6.1.2.1`, when none is given), one line each. When
//! nothing is below it, the OID itself is asked with a Get. `-C`
//! letters: `p` print the count, `i` ask the OID itself first, `I` no
//! Get when nothing was found, `c` do not check that the answers
//! increase; `snmpbulkwalk` also `n`*N* non-repeaters and `r`*N*
//! repetitions (10).

use qsh::sys::UtilCtx;
use snmp::Oid;
use snmp::client::Client;
use snmp::msg::Version;
use snmp::pdu::ErrorStatus;
use snmp::value::VarBind;

use super::format::{Out, oid as shown};
use super::{Tool, oid, setup};

const WALK_USAGE: &str = "\
usage: snmpwalk [options] agent [OID]
  -Cp count  -Ci the OID itself first  -CI no Get when nothing is found
  -Cc no check that answers increase
  options as snmpget's (snmpget -h)
";

const BULK_USAGE: &str = "\
usage: snmpbulkwalk [options] agent [OID]
  -Cn<N> non-repeaters (0)  -Cr<N> repetitions (10)
  -Cp count  -Ci the OID itself first  -CI no Get when nothing is found
  -Cc no check that answers increase
  options as snmpget's (snmpget -h); version 2c or 3
";

/// The `-C` letters.
#[derive(Debug, Clone, Copy)]
struct App {
    count: bool,
    include: bool,
    no_get: bool,
    no_check: bool,
    non_repeaters: i32,
    repetitions: i32,
}

fn app(s: &str, bulk: bool) -> Result<App, String> {
    let mut a = App {
        count: false,
        include: false,
        no_get: false,
        no_check: false,
        non_repeaters: 0,
        repetitions: 10,
    };
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        i += 1;
        match c {
            b'p' => a.count = true,
            b'i' => a.include = true,
            b'I' => a.no_get = true,
            b'c' => a.no_check = true,
            b'n' | b'r' if bulk => {
                let start = i;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                let n: i32 = s[start..i]
                    .parse()
                    .map_err(|_| format!("-C{}: a number must follow.", char::from(c)))?;
                if c == b'n' {
                    a.non_repeaters = n;
                } else {
                    a.repetitions = n.max(1);
                }
            }
            c => {
                return Err(format!(
                    "-C{}: not an application option here.",
                    char::from(c)
                ));
            }
        }
    }
    Ok(a)
}

/// Run `snmpwalk`.
pub fn run_walk(cx: &mut UtilCtx<'_>) -> i32 {
    run(cx, "snmpwalk", WALK_USAGE, false)
}

/// Run `snmpbulkwalk`.
pub fn run_bulk(cx: &mut UtilCtx<'_>) -> i32 {
    run(cx, "snmpbulkwalk", BULK_USAGE, true)
}

fn run(cx: &UtilCtx<'_>, name: &'static str, usage: &'static str, bulk: bool) -> i32 {
    let t = Tool { cx, name, usage };
    let (l, s, agent, mut c) = match setup(&t, 161) {
        Ok(x) => x,
        Err(e) => return e,
    };
    let a = match app(&l.app(), bulk) {
        Ok(a) => a,
        Err(e) => return t.bad_usage(&e),
    };
    if bulk && s.version() == Version::V1 {
        return t.fail("GetBulk is not in version 1; give -v 2c or -v 3.");
    }
    let root = match l.operands.get(1) {
        Some(o) => match oid(o) {
            Ok(o) => o,
            Err(e) => return t.fail(&e),
        },
        None => Oid::from_slice(&[1, 3, 6, 1, 2, 1]),
    };
    if l.operands.len() > 2 {
        return t.bad_usage("Only one OID can be walked.");
    }
    let mut w = Walk {
        t: &t,
        out: s.out,
        c: &mut c,
        agent: &agent,
        count: 0,
    };
    if a.include {
        match w.get_root(&root) {
            Ok(()) => {}
            Err(e) => return e,
        }
    }
    let v1 = s.version() == Version::V1;
    let mut last = root.clone();
    'walk: loop {
        let asked = std::slice::from_ref(&last);
        let r = if bulk {
            w.c.get_bulk(a.non_repeaters, a.repetitions, asked)
        } else {
            w.c.get_next(asked)
        };
        let pdu = match r {
            Ok(p) => p,
            Err(e) => return t.client_error(&agent, &e),
        };
        if v1 && pdu.status() == Some(ErrorStatus::NoSuchName) {
            break;
        }
        if pdu.error_status != 0 {
            return t.packet_error(pdu.error_status, pdu.error_index, asked);
        }
        if pdu.varbinds.is_empty() {
            break;
        }
        for vb in &pdu.varbinds {
            if vb.value.is_exception() || !vb.oid.starts_with(&root) {
                break 'walk;
            }
            if !a.no_check && vb.oid <= last {
                return t.fail(&format!(
                    "Error: OID not increasing: {} >= {}",
                    shown(&last),
                    shown(&vb.oid)
                ));
            }
            w.print(vb);
            last = vb.oid.clone();
        }
    }
    if w.count == 0
        && !a.no_get
        && !a.include
        && let Err(e) = w.get_root(&root)
    {
        return e;
    }
    if a.count {
        t.say(&format!("Variables found: {}\n", w.count));
    }
    0
}

struct Walk<'w, 'c, 'a> {
    t: &'w Tool<'c, 'a>,
    out: Out,
    c: &'w mut Client,
    agent: &'w str,
    count: usize,
}

impl Walk<'_, '_, '_> {
    fn print(&mut self, vb: &VarBind) {
        self.t.say(&self.out.line(vb));
        self.count += 1;
    }

    /// A Get of the root, printed when it is an object.
    fn get_root(&mut self, root: &Oid) -> Result<(), i32> {
        let pdu = self
            .c
            .get(std::slice::from_ref(root))
            .map_err(|e| self.t.client_error(self.agent, &e))?;
        if pdu.error_status == 0
            && let Some(vb) = pdu.varbinds.first().filter(|v| !v.value.is_exception())
        {
            let vb = vb.clone();
            self.print(&vb);
        }
        Ok(())
    }
}
