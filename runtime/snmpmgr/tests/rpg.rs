// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! An ILE RPG program with its own prototypes (IBM ships no RPG copy
//! member for `QTOMEAPI`) compiles with QS/400's compiler and reads the
//! fixture agent's `sysContact` with a community and as a v3 user, and
//! gets the DPI API's refusal.

mod common;

use common::{Fixture, agent};
use rpgfront::{Includes, Member};

struct NoIncludes;

impl Includes for NoIncludes {
    fn member(&mut self, _: &str, _: &str, _: &str) -> Option<Member> {
        None
    }
}

fn program(host: &str) -> String {
    format!(
        "**FREE
ctl-opt dftactgrp(*no);
dcl-pr snmpGet int(10) extproc('snmpGet');
  pdu pointer value;
  host pointer value options(*string);
  timeout uns(10) value;
  community pointer value;
  commlen uns(10) value;
end-pr;
dcl-pr snmpDiscover int(10) extproc('snmpDiscover_v3');
  host pointer value options(*string);
  timeout uns(10) value;
  cb pointer value;
end-pr;
dcl-pr snmpGetV3 int(10) extproc('snmpGet_v3');
  pdu pointer value;
  host pointer value options(*string);
  timeout uns(10) value;
  user pointer value options(*string);
  cb pointer value;
end-pr;
dcl-pr snmpFree int(10) extproc('snmpFreeAuthCB_v3');
  cb pointer value;
end-pr;
dcl-pr connectSNMP int(10) extproc('connectSNMP');
  queue pointer value options(*string);
  library pointer value options(*string);
  timeout int(10) value;
end-pr;
dcl-ds pdu qualified;
  type char(1);
  pad1 char(3);
  errstat int(10);
  errindex int(10);
  pad2 char(4);
  vb pointer;
end-ds;
dcl-ds bind qualified;
  nextbind pointer;
  oid pointer;
  asntype char(1);
  pad1 char(3);
  vallen int(10);
  pad2 char(8);
  val pointer;
end-ds;
dcl-s oid char(18);
dcl-s comm char(6) inz(x'7075626C6963');
dcl-s val char(64);
dcl-s cb pointer;
dcl-ds out qualified;
  rc int(10);
  len int(10);
  txt char(20);
  rc3 int(10);
  txt3 char(20);
  dpi int(10);
end-ds;
oid = '1.3.6.1.2.1.1.4.0' + x'00';
pdu.type = x'A0';
pdu.vb = %addr(bind);
bind.oid = %addr(oid);
bind.vallen = %size(val);
bind.val = %addr(val);
out.rc = snmpGet(%addr(pdu): '{host}': 5: %addr(comm): 6);
out.len = bind.vallen;
out.txt = %subst(val: 1: bind.vallen);
val = *blanks;
bind.vallen = %size(val);
out.rc3 = snmpDiscover('{host}': 5: %addr(cb));
if out.rc3 = 0;
  out.rc3 = snmpGetV3(%addr(pdu): '{host}': 5: 'reader': %addr(cb));
  out.txt3 = %subst(val: 1: bind.vallen);
  snmpFree(%addr(cb));
endif;
out.dpi = connectSNMP('QSNMPSA': 'QSYS': 5);
*inlr = *on;
"
    )
}

#[test]
fn an_rpg_program_calls_the_manager_api() {
    Fixture::new().set();
    let (_agent, a) = agent();
    let src = Member::from_text("QGPL", "QRPGLESRC", "SNMPT", &program(&a.to_string()));
    let opts = rpgc::Options {
        name: "SNMPT".into(),
        ..rpgc::Options::default()
    };
    let c = rpgc::compile(src, &mut NoIncludes, &mut rpgc::NoExtFiles, &opts);
    let severe: Vec<_> = c.diags.iter().filter(|d| d.severity >= 20).collect();
    assert!(c.created, "{severe:#?}");
    assert!(severe.is_empty(), "{severe:#?}");
    let mut p = mi::exec::Program::from_text(&c.qir).unwrap_or_else(|e| panic!("{e}"));
    qrpgrt::install(p.job());
    snmpmgr::install(p.job());
    p.call_entry().unwrap_or_else(|e| panic!("{e}"));
    let out = p.static_bytes("OUT").expect("the OUT data structure");
    let int = |at: usize| i32::from_be_bytes(out[at..at + 4].try_into().unwrap());
    assert_eq!(int(0), 0, "snmpGet");
    assert_eq!(int(4), 10);
    // The value is the agent's bytes: ASCII, as IBM returns it.
    assert_eq!(&out[8..18], b"Operations");
    assert_eq!(int(28), 0, "snmpDiscover_v3 and snmpGet_v3");
    assert_eq!(&out[32..42], b"Operations");
    assert_eq!(int(52), snmpmgr::consts::SNMPSA_RC_NOAGENT);
}
