// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Dynamic compound statements: compiled to `QTEMP/QCMPDnnnnn` and left
//! as a call for the requester, as a `CALL` of an SQL procedure is. The
//! programs' runs are `rpg/qrpgrt/tests/sqlpl.rs`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use blockdev::{BlockDev, MemBlockDev};
use qsname::Name;
use sql::embed::{Desc, Embedded, Op, Reply, Request, Session};
use sql::exec::qtemp::Qtemp;
use sql::exec::routine::{CallStyle, Called};
use sql::{Naming, RunOpts, SqlContext, Value, runsqlstm};
use store::obj::library::Library;
use store::obj::ops::{self, NameContext};
use store::obj::{CreateParams, JobHandle, types};
use store::{FormatParams, Store, StoreConfig};

const NOW: u64 = 1_767_225_600;

struct Env {
    store: Rc<RefCell<Store>>,
    session: Session,
    qtemp: Qtemp,
}

fn store_and_ctx() -> (Store, SqlContext) {
    let d = Arc::new(MemBlockDev::with_seed(16384, 23));
    let params = FormatParams {
        asp_number: 1,
        asp_uuid: [4; 16],
        unit_uuids: vec![[5; 16]],
        unit_serials: Vec::new(),
        wal_pages: 128,
        now: NOW,
    };
    let mut store = Store::format(
        vec![Box::new(d) as Box<dyn BlockDev>],
        &params,
        StoreConfig::default(),
    )
    .unwrap();
    let mut t = store.begin().unwrap();
    let qsys = ops::bootstrap(&mut t, NOW, "QS400").unwrap();
    let lib = ops::create(
        &mut t,
        &CreateParams {
            library: qsys,
            name: Name::parse("QSTEST").unwrap(),
            type_code: types::LIB,
            attribute: String::new(),
            text: "Test library".into(),
            owner: "QSECOFR".into(),
            system: "QS400".into(),
            now: NOW,
            by_system: false,
        },
    )
    .unwrap();
    t.commit().unwrap();
    let names = NameContext {
        curlib: Some(lib),
        libl: vec![lib],
    };
    let mut ctx = SqlContext::new(qsys, JobHandle(1), names);
    ctx.now = Some(NOW);
    ctx.current_schema = Some(Name::parse("QSTEST").unwrap());
    (store, ctx)
}

fn env() -> Env {
    let (store, ctx) = store_and_ctx();
    let qtemp = ctx.qtemp.clone();
    let store = Rc::new(RefCell::new(store));
    let session = Session::with_ctx(Box::new(Rc::clone(&store)), ctx);
    Env {
        store,
        session,
        qtemp,
    }
}

impl Env {
    fn exec(&mut self, text: &str, calls: bool) -> Reply {
        self.session.run(&Request {
            scope: "1:TEST".into(),
            desc: Desc {
                op: Op::Exec,
                sql_naming: true,
                calls,
                text: text.into(),
                ..Desc::default()
            },
            inputs: Vec::new(),
        })
    }

    fn exec_imm(&mut self, text: &str) -> Reply {
        self.session.run(&Request {
            scope: "1:TEST".into(),
            desc: Desc {
                op: Op::ExecImm,
                sql_naming: true,
                calls: true,
                ..Desc::default()
            },
            inputs: vec![Value::Str(text.into())],
        })
    }

    /// The requester says the program returned.
    fn called(&mut self, routine: &str) -> Reply {
        let c = Called {
            routine: routine.into(),
            ..Called::default()
        };
        self.session.run(&Request {
            scope: "1:TEST".into(),
            desc: Desc {
                op: Op::Called,
                ..Desc::default()
            },
            inputs: c.inputs(),
        })
    }

    /// Whether `QTEMP` holds a program of the name.
    fn in_qtemp(&self, name: &str) -> bool {
        let mut st = self.store.borrow_mut();
        let mut t = st.begin().unwrap();
        let Some(lib) = self.qtemp.library(&mut t) else {
            return false;
        };
        let found = Library::load(&mut t, lib)
            .unwrap()
            .lookup(&mut t, types::PGM, Name::parse(name).unwrap())
            .unwrap()
            .is_some();
        t.abort();
        found
    }
}

const BODY: &str = "BEGIN
  DECLARE I INTEGER DEFAULT 0;
  DECLARE CONTINUE HANDLER FOR SQLEXCEPTION SET I = -1;
  L1: LOOP
    SET I = I + 1;
    IF I >= 3 THEN
      LEAVE L1;
    END IF;
  END LOOP;
  INSERT INTO QSTEST.T VALUES (I);
END";

#[test]
fn a_compound_statement_is_a_program_in_qtemp_called() {
    let mut e = env();
    assert!(
        e.exec("CREATE TABLE QSTEST.T (N INTEGER)", false)
            .sqlca
            .sqlcode
            >= 0
    );
    let r = e.exec(BODY, true);
    assert_eq!(r.sqlca.sqlcode, 0, "{:?}", r.sqlca);
    let plan = r.call.expect("a call");
    assert_eq!(
        (
            plan.program.as_str(),
            plan.library.as_str(),
            plan.style,
            plan.parms.len()
        ),
        ("QCMPD00001", "QTEMP", CallStyle::SqlRoutine, 0)
    );
    assert!(e.in_qtemp("QCMPD00001"));
    assert_eq!(e.called(&plan.routine).sqlca.sqlcode, 0);
    // The next one has its own program; the one that returned is gone.
    let r = e.exec_imm("BEGIN NOT ATOMIC DECLARE V INT; SET V = 1; END");
    assert_eq!(r.sqlca.sqlcode, 0, "{:?}", r.sqlca);
    assert_eq!(r.call.expect("a call").program, "QCMPD00002");
    assert!(!e.in_qtemp("QCMPD00001"));
    assert!(e.in_qtemp("QCMPD00002"));
}

#[test]
fn a_compound_statement_is_refused_where_no_call_can_be_made() {
    let mut e = env();
    let r = e.exec("BEGIN DECLARE V INT; SET V = 1; END", false);
    assert_eq!(r.sqlca.sqlcode, -84, "{:?}", r.sqlca);
}

#[test]
fn what_a_compound_statement_may_not_hold_is_refused() {
    let mut e = env();
    // COMMIT in an ATOMIC compound statement: SQL0775.
    let r = e.exec("BEGIN ATOMIC DECLARE V INT; COMMIT; END", true);
    assert_eq!(
        (r.sqlca.sqlcode, r.sqlca.sqlstate.as_str()),
        (-775, "42910"),
        "{:?}",
        r.sqlca
    );
    // An UNDO handler needs ATOMIC: SQL0780.
    let r = e.exec(
        "BEGIN DECLARE UNDO HANDLER FOR SQLEXCEPTION BEGIN END; END",
        true,
    );
    assert_eq!(r.sqlca.sqlcode, -780, "{:?}", r.sqlca);
    // An undeclared variable: SQL0312.
    let r = e.exec("BEGIN SET V = 1; END", true);
    assert_eq!(r.sqlca.sqlcode, -312, "{:?}", r.sqlca);
    // Still not a compound statement.
    let r = e.exec_imm("BEGIN DECLARE SECTION");
    assert_eq!(r.sqlca.sqlcode, -84, "{:?}", r.sqlca);
}

#[test]
fn runsqlstm_keeps_a_compound_statement_whole() {
    let script =
        format!("CREATE TABLE QSTEST.T (N INTEGER);\n{BODY};\nINSERT INTO QSTEST.T VALUES (9);");
    let st = sql::parse_all(&script, Naming::Sql).unwrap();
    assert_eq!(st.len(), 3);
    assert!(matches!(st[1], sql::Statement::Compound(_)));
    let (mut store, mut ctx) = store_and_ctx();
    let plans: Rc<RefCell<Vec<String>>> = Rc::default();
    let seen = Rc::clone(&plans);
    ctx.midcall = Some(Rc::new(move |p| {
        seen.borrow_mut()
            .push(format!("{}/{}", p.library, p.program));
        Some(
            Called {
                routine: p.routine.clone(),
                ..Called::default()
            }
            .inputs(),
        )
    }));
    let opts = RunOpts {
        naming: Naming::Sql,
        ..RunOpts::default()
    };
    let r = runsqlstm(&mut store, &mut ctx, &script, &opts).unwrap();
    assert_eq!((r.statements, r.errors), (3, 0), "{}", r.listing);
    assert_eq!(*plans.borrow(), ["QTEMP/QCMPD00001"]);
}
