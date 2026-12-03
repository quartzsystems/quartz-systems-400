// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SQL procedures end to end: `CREATE PROCEDURE` compiles the body to a
//! `*PGM` in the store; `CALL` from a job runs it, its statements going
//! back to the database through the embedded SQL runtime.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use blockdev::{BlockDev, MemBlockDev};
use ile::{PgmKind, ProgramObject};
use mi::act::ObjectSource;
use qsname::Name;
use sql::embed::{Desc, Op, Reply, Request, Session};
use sql::{Naming, SqlContext, Value};
use store::obj::library::Library;
use store::obj::ops::{self, NameContext};
use store::obj::{CreateParams, JobHandle, ObjectId, types};
use store::{FormatParams, Store, StoreConfig};

const NOW: u64 = 1_767_225_600;

/// Programs from the store.
struct StoreSource {
    store: Rc<RefCell<Store>>,
    lib: ObjectId,
    qtemp: sql::exec::qtemp::Qtemp,
}

impl ObjectSource for StoreSource {
    fn program(
        &mut self,
        name: &str,
        lib: &str,
        kind: PgmKind,
    ) -> Option<(Arc<ProgramObject>, String)> {
        let mut st = self.store.borrow_mut();
        let mut txn = st.begin().ok()?;
        let ty = if kind == PgmKind::Pgm {
            types::PGM
        } else {
            types::SRVPGM
        };
        let in_lib = if lib == "QTEMP" {
            self.qtemp.library(&mut txn)?
        } else {
            self.lib
        };
        let id = Library::load(&mut txn, in_lib)
            .ok()?
            .lookup(&mut txn, ty, Name::parse(name).ok()?)
            .ok()??;
        let p = ile::store::load_program(&mut txn, id).ok()?;
        txn.abort();
        Some((Arc::new(p), lib.into()))
    }
}

struct Env {
    job: Box<mi::Job>,
    store: Rc<RefCell<Store>>,
    qsys: ObjectId,
    lib: ObjectId,
}

fn env() -> Env {
    let d = Arc::new(MemBlockDev::with_seed(65536, 9));
    let params = FormatParams {
        asp_number: 1,
        asp_uuid: [4; 16],
        unit_uuids: vec![[5; 16]],
        unit_serials: Vec::new(),
        wal_pages: 512,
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
    let store = Rc::new(RefCell::new(store));
    let names = NameContext {
        curlib: Some(lib),
        libl: vec![lib],
    };
    let mut ctx = SqlContext::new(qsys, JobHandle(1), names);
    ctx.now = Some(NOW);
    ctx.current_schema = Some(Name::parse("QSTEST").unwrap());
    let qtemp = ctx.qtemp.clone();
    let session = Session::with_ctx(Box::new(Rc::clone(&store)), ctx);
    let mut job = mi::Job::boxed(Box::new(StoreSource {
        store: Rc::clone(&store),
        lib,
        qtemp,
    }));
    qrpgrt::install(&mut job);
    job.sql = Some(Box::new(session));
    Env {
        job,
        store,
        qsys,
        lib,
    }
}

impl Env {
    /// One statement from the job's command line, `*SQL` naming.
    fn run(&mut self, text: &str) -> Reply {
        self.run_with(text, Vec::new()).0
    }

    fn run_with(&mut self, text: &str, inputs: Vec<Value>) -> (Reply, Vec<(usize, Value)>) {
        let req = Request {
            scope: "1:TEST".into(),
            desc: Desc {
                op: Op::Exec,
                sql_naming: true,
                text: text.into(),
                ..Desc::default()
            },
            inputs,
        };
        qrpgrt::sqlcall::run_request(&mut self.job, req)
    }

    fn ok(&mut self, text: &str) -> Reply {
        let r = self.run(text);
        assert!(r.sqlca.sqlcode >= 0, "{text}: {:?}", r.sqlca);
        r
    }

    /// A query's rows.
    fn rows(&mut self, text: &str) -> Vec<Vec<Value>> {
        let req = Request {
            scope: "1:TEST".into(),
            desc: Desc {
                op: Op::Open,
                name: "Q".into(),
                sql_naming: true,
                text: text.into(),
                ..Desc::default()
            },
            inputs: Vec::new(),
        };
        let s = self.job.sql.as_mut().unwrap();
        let r = s.run(&req);
        assert!(!r.sqlca.is_error(), "{text}: {:?}", r.sqlca);
        let mut out = Vec::new();
        loop {
            let f = s.run(&Request {
                scope: "1:TEST".into(),
                desc: Desc {
                    op: Op::Fetch,
                    name: "Q".into(),
                    sql_naming: true,
                    ..Desc::default()
                },
                inputs: Vec::new(),
            });
            if f.sqlca.sqlcode != 0 {
                break;
            }
            out.extend(f.rows);
        }
        s.run(&Request {
            scope: "1:TEST".into(),
            desc: Desc {
                op: Op::Close,
                name: "Q".into(),
                sql_naming: true,
                ..Desc::default()
            },
            inputs: Vec::new(),
        });
        out
    }
}

fn text(v: &Value) -> String {
    v.as_text().trim_end().to_string()
}

#[test]
fn a_procedure_changes_a_table() {
    let mut e = env();
    e.ok("CREATE TABLE QSTEST.T (ID INTEGER NOT NULL, NAME VARCHAR(20), AMT DECIMAL(9, 2))");
    e.ok(
        "CREATE PROCEDURE QSTEST.ADD_ROW (IN P_ID INTEGER, IN P_NAME VARCHAR(20))
         LANGUAGE SQL
         BEGIN
           DECLARE V_AMT DECIMAL(9, 2) DEFAULT 1.50;
           SET V_AMT = V_AMT * P_ID;
           INSERT INTO QSTEST.T VALUES (P_ID, P_NAME, V_AMT);
         END",
    );
    e.ok("CALL QSTEST.ADD_ROW(2, 'two')");
    e.ok("CALL QSTEST.ADD_ROW(3, 'three')");
    let rows = e.rows("SELECT ID, NAME, AMT FROM QSTEST.T ORDER BY ID");
    let got: Vec<String> = rows
        .iter()
        .map(|r| r.iter().map(text).collect::<Vec<_>>().join(","))
        .collect();
    assert_eq!(got, ["2,two,3.00", "3,three,4.50"]);
}

#[test]
fn a_procedure_reads_anothers_result_sets() {
    // tools/conformance/sql/cases/sqlpl/RSLOC, as the primary ran it.
    let mut e = env();
    e.ok("CREATE TABLE QSTEST.RSL_T (K INTEGER, V VARCHAR(10))");
    e.ok("INSERT INTO QSTEST.RSL_T VALUES (1, 'one'), (2, 'two'), (3, 'three')");
    e.ok("CREATE TABLE QSTEST.RSL_R (WHO VARCHAR(10), N INTEGER, T VARCHAR(60))");
    e.ok(
        "CREATE PROCEDURE QSTEST.RSL_P (IN N INTEGER) LANGUAGE SQL DYNAMIC RESULT SETS 2
         BEGIN
           DECLARE C1 CURSOR WITH RETURN FOR SELECT K, V FROM QSTEST.RSL_T ORDER BY K;
           DECLARE C2 CURSOR WITH RETURN FOR SELECT V FROM QSTEST.RSL_T WHERE K > N ORDER BY K DESC;
           OPEN C1;
           OPEN C2;
         END",
    );
    e.ok("CREATE PROCEDURE QSTEST.RSL_USE (IN N INTEGER) LANGUAGE SQL
         BEGIN
           DECLARE L1 RESULT_SET_LOCATOR VARYING;
           DECLARE L2 RESULT_SET_LOCATOR VARYING;
           DECLARE V_K INTEGER;
           DECLARE V_V VARCHAR(10);
           DECLARE V_SUM INTEGER DEFAULT 0;
           DECLARE V_CODES VARCHAR(60) DEFAULT '';
           DECLARE AT_END INTEGER DEFAULT 0;
           DECLARE SQLCODE INTEGER DEFAULT 0;
           DECLARE CONTINUE HANDLER FOR NOT FOUND SET AT_END = 1;
           CALL QSTEST.RSL_P(N);
           SET V_CODES = TRIM(CHAR(SQLCODE));
           ASSOCIATE RESULT SET LOCATOR (L1) WITH PROCEDURE QSTEST.RSL_P;
           SET V_CODES = V_CODES CONCAT ' ' CONCAT TRIM(CHAR(SQLCODE));
           ASSOCIATE RESULT SET LOCATORS (L1, L2) WITH PROCEDURE QSTEST.RSL_P;
           SET V_CODES = V_CODES CONCAT ' ' CONCAT TRIM(CHAR(SQLCODE));
           ALLOCATE C1 CURSOR FOR RESULT SET L1;
           ALLOCATE C2 CURSOR FOR RESULT SET L2;
           FETCH C1 INTO V_K, V_V;
           WHILE AT_END = 0 DO
             SET V_SUM = V_SUM + V_K;
             INSERT INTO QSTEST.RSL_R VALUES ('C1', V_K, V_V);
             FETCH C1 INTO V_K, V_V;
           END WHILE;
           CLOSE C1;
           SET AT_END = 0;
           FETCH C2 INTO V_V;
           WHILE AT_END = 0 DO
             INSERT INTO QSTEST.RSL_R VALUES ('C2', N, V_V);
             FETCH C2 INTO V_V;
           END WHILE;
           CLOSE C2;
           INSERT INTO QSTEST.RSL_R VALUES ('USE', V_SUM, V_CODES);
         END");
    e.ok("CALL QSTEST.RSL_USE(1)");
    e.ok("CALL QSTEST.RSL_USE(2)");
    let got: Vec<String> = e
        .rows("SELECT WHO, N, T FROM QSTEST.RSL_R ORDER BY WHO, N, T")
        .iter()
        .map(|r| r.iter().map(text).collect::<Vec<_>>().join(","))
        .collect();
    assert_eq!(
        got,
        [
            "C1,1,one",
            "C1,1,one",
            "C1,2,two",
            "C1,2,two",
            "C1,3,three",
            "C1,3,three",
            "C2,1,three",
            "C2,1,two",
            "C2,2,three",
            "USE,6,466 494 0",
            "USE,6,466 494 0",
        ]
    );
}

#[test]
fn control_flow_and_out_parameters() {
    let mut e = env();
    e.ok(
        "CREATE PROCEDURE QSTEST.FACT (IN N INTEGER, OUT F BIGINT, OUT MSG VARCHAR(30))
         LANGUAGE SQL
         BEGIN
           DECLARE I INTEGER DEFAULT 1;
           SET F = 1;
           WHILE I <= N DO
             SET F = F * I;
             SET I = I + 1;
           END WHILE;
           IF F > 100 THEN
             SET MSG = 'big';
           ELSEIF F > 5 THEN
             SET MSG = 'medium';
           ELSE
             SET MSG = 'small';
           END IF;
         END",
    );
    let (r, outs) = e.run_with("CALL QSTEST.FACT(5, ?, ?)", vec![Value::Null, Value::Null]);
    assert_eq!(r.sqlca.sqlcode, 0, "{:?}", r.sqlca);
    let outs: Vec<String> = outs.iter().map(|(_, v)| text(v)).collect();
    assert_eq!(outs, ["120", "big"]);
    let (_, outs) = e.run_with("CALL QSTEST.FACT(3, ?, ?)", vec![Value::Null, Value::Null]);
    assert_eq!(
        outs.iter().map(|(_, v)| text(v)).collect::<Vec<_>>(),
        ["6", "medium"]
    );
}

#[test]
fn handlers_and_signals() {
    let mut e = env();
    e.ok("CREATE TABLE QSTEST.K (ID INTEGER NOT NULL PRIMARY KEY)");
    e.ok(
        "CREATE PROCEDURE QSTEST.ADDK (IN P INTEGER, OUT DUPS INTEGER)
         LANGUAGE SQL
         BEGIN
           DECLARE CONTINUE HANDLER FOR SQLSTATE '23505' SET DUPS = DUPS + 1;
           SET DUPS = 0;
           INSERT INTO QSTEST.K VALUES (P);
           INSERT INTO QSTEST.K VALUES (P);
           INSERT INTO QSTEST.K VALUES (P);
         END",
    );
    let (r, outs) = e.run_with("CALL QSTEST.ADDK(7, ?)", vec![Value::Null]);
    assert_eq!(r.sqlca.sqlcode, 0, "{:?}", r.sqlca);
    assert_eq!(text(&outs[0].1), "2");
    e.ok("CREATE PROCEDURE QSTEST.FAILS (IN P INTEGER)
         LANGUAGE SQL
         BEGIN
           IF P < 0 THEN
             SIGNAL SQLSTATE '75001' SET MESSAGE_TEXT = 'negative';
           END IF;
         END");
    e.ok("CALL QSTEST.FAILS(1)");
    let r = e.run("CALL QSTEST.FAILS(-1)");
    assert_eq!(
        (r.sqlca.sqlcode, r.sqlca.sqlstate.as_str()),
        (-438, "75001"),
        "{:?}",
        r.sqlca
    );
    assert_eq!(r.sqlca.sqlerrmc, "negative");
    // An exception no handler takes ends the procedure with it.
    let r = e.run("CALL QSTEST.ADDK(1, 2)");
    assert_eq!(r.sqlca.sqlcode, -469, "{:?}", r.sqlca);
}

#[test]
fn result_sets_go_to_the_caller() {
    let mut e = env();
    e.ok("CREATE TABLE QSTEST.R (ID INTEGER NOT NULL, NAME VARCHAR(10))");
    e.ok("INSERT INTO QSTEST.R VALUES (1, 'a'), (2, 'b'), (3, 'c')");
    e.ok(
        "CREATE PROCEDURE QSTEST.LIST (IN P_MIN INTEGER)
         LANGUAGE SQL DYNAMIC RESULT SETS 1
         BEGIN
           DECLARE C1 CURSOR WITH RETURN FOR SELECT ID, NAME FROM QSTEST.R WHERE ID >= P_MIN ORDER BY ID;
           OPEN C1;
         END",
    );
    let r = e.run("CALL QSTEST.LIST(2)");
    assert_eq!(r.sqlca.sqlcode, 466, "{:?}", r.sqlca);
    assert_eq!(text(&r.rows[0][0]), "RS#1");
    let s = e.job.sql.as_mut().unwrap();
    let mut got = Vec::new();
    loop {
        let f = s.run(&Request {
            scope: "1:TEST".into(),
            desc: Desc {
                op: Op::Fetch,
                name: "RS#1".into(),
                sql_naming: true,
                ..Desc::default()
            },
            inputs: Vec::new(),
        });
        if f.sqlca.sqlcode != 0 {
            break;
        }
        got.push(text(&f.rows[0][1]));
    }
    assert_eq!(got, ["b", "c"]);
}

#[test]
fn loops_cursors_and_catalogs() {
    let mut e = env();
    e.ok("CREATE TABLE QSTEST.S (N INTEGER NOT NULL)");
    e.ok("INSERT INTO QSTEST.S VALUES (1), (2), (3), (4)");
    e.ok(
        "CREATE PROCEDURE QSTEST.SUMS (OUT TOTAL INTEGER, OUT EVENS INTEGER, OUT FETCHED INTEGER)
         LANGUAGE SQL
         BEGIN
           DECLARE V INTEGER;
           DECLARE AT_END INTEGER DEFAULT 0;
           DECLARE C CURSOR FOR SELECT N FROM QSTEST.S ORDER BY N;
           DECLARE CONTINUE HANDLER FOR NOT FOUND SET AT_END = 1;
           SET (TOTAL, EVENS, FETCHED) = (0, 0, 0);
           FOR R AS SELECT N AS X FROM QSTEST.S DO
             SET TOTAL = TOTAL + X;
           END FOR;
           OPEN C;
           L1: LOOP
             FETCH C INTO V;
             IF AT_END = 1 THEN
               LEAVE L1;
             END IF;
             SET FETCHED = FETCHED + 1;
             CASE MOD(V, 2)
               WHEN 0 THEN SET EVENS = EVENS + 1;
               ELSE ITERATE L1;
             END CASE;
           END LOOP L1;
           CLOSE C;
         END",
    );
    let (r, outs) = e.run_with(
        "CALL QSTEST.SUMS(?, ?, ?)",
        vec![Value::Null, Value::Null, Value::Null],
    );
    assert_eq!(r.sqlca.sqlcode, 0, "{:?}", r.sqlca);
    assert_eq!(
        outs.iter().map(|(_, v)| text(v)).collect::<Vec<_>>(),
        ["10", "2", "4"]
    );
    let rows = e.rows("SELECT ROUTINE_NAME, ROUTINE_TYPE, EXTERNAL_NAME, OUT_PARMS FROM QSYS2.SYSROUTINES WHERE ROUTINE_SCHEMA = 'QSTEST'");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(text(&rows[0][2]), "QSTEST/SUMS");
    e.ok("DROP PROCEDURE QSTEST.SUMS");
    let r = e.run("CALL QSTEST.SUMS(?, ?, ?)");
    assert_eq!(r.sqlca.sqlcode, -204, "{:?}", r.sqlca);
    let _ = Naming::Sql;
}

#[test]
fn sqlstate_and_sqlcode_variables() {
    let mut e = env();
    e.ok("CREATE TABLE QSTEST.X (ID INTEGER NOT NULL PRIMARY KEY)");
    e.ok("CREATE TABLE QSTEST.XL (STEP INTEGER NOT NULL, ST CHAR(5), CODE INTEGER)");
    e.ok("CREATE PROCEDURE QSTEST.STATES ()
         LANGUAGE SQL
         BEGIN
           DECLARE SQLSTATE CHAR(5) DEFAULT '00000';
           DECLARE SQLCODE INTEGER DEFAULT 0;
           DECLARE V_ST CHAR(5);
           DECLARE V_CODE INTEGER;
           DECLARE V INTEGER;
           DECLARE CONTINUE HANDLER FOR SQLEXCEPTION, SQLWARNING, NOT FOUND
             SET (V_ST, V_CODE) = (SQLSTATE, SQLCODE);
           INSERT INTO QSTEST.X VALUES (1);
           INSERT INTO QSTEST.XL VALUES (1, SQLSTATE, SQLCODE);
           INSERT INTO QSTEST.X VALUES (1);
           INSERT INTO QSTEST.XL VALUES (2, V_ST, V_CODE);
           SELECT ID INTO V FROM QSTEST.X WHERE ID = 99;
           INSERT INTO QSTEST.XL VALUES (3, V_ST, V_CODE);
         END");
    e.ok("CALL QSTEST.STATES");
    let rows = e.rows("SELECT STEP, ST, CODE FROM QSTEST.XL ORDER BY STEP");
    let got: Vec<String> = rows
        .iter()
        .map(|r| r.iter().map(text).collect::<Vec<_>>().join(","))
        .collect();
    assert_eq!(got, ["1,00000,0", "2,23505,-803", "3,02000,100"]);
}

impl Env {
    /// A program made from IR text in QSTEST.
    fn program(&mut self, name: &str, text: &str) {
        self.object(name, text, PgmKind::Pgm);
    }

    /// A program or service program made from IR text in QSTEST.
    fn object(&mut self, name: &str, text: &str, kind: PgmKind) {
        let module = qir::parse(text).unwrap();
        qir::verify(&module).unwrap();
        let object = ile::ModuleObject::compile(module, ile::CreateData::default(), NOW).unwrap();
        let mut st = self.store.borrow_mut();
        let mut txn = st.begin().unwrap();
        let c = ile::store::Ctx {
            qsys: self.qsys,
            names: NameContext {
                curlib: Some(self.lib),
                libl: vec![self.lib],
            },
            now: NOW,
            owner: "QSECOFR".into(),
            system: "QS400".into(),
        };
        let n = Name::parse(name).unwrap();
        let m = ile::store::crtmod(&mut txn, &c, self.lib, n, &object, "").unwrap();
        let spec = ile::store::ObjSpec {
            lib: qsname::LibSpec::Name(Name::parse("QSTEST").unwrap()),
            name: n,
        };
        ile::store::crtpgm(
            &mut txn,
            &c,
            self.lib,
            &[spec],
            &[],
            ile::BindOptions::new(name, kind),
            "",
        )
        .unwrap();
        store::obj::ops::delete(&mut txn, JobHandle(0), m).unwrap();
        txn.commit().unwrap();
    }
}

#[test]
fn external_procedures_get_their_parameters() {
    let mut e = env();
    e.program(
        "EXTP",
        "module EXTP lang(QIR) ccsid(37) actgrp(*CALLER)
proc EXTP($a: i32, $b: packed(7,2), $c: char(4)) entry {
L0:
  %v = load $a
  %w = mul %v, 2
  store $a, %w
  dec.add $b, $b, 1 prec(8,2)
  mov $c, \"done\"
  ret
}
",
    );
    e.ok("CREATE PROCEDURE QSTEST.EXTP (INOUT A INTEGER, INOUT B DECIMAL(7, 2), OUT C CHAR(4)) LANGUAGE RPGLE EXTERNAL NAME QSTEST.EXTP PARAMETER STYLE GENERAL");
    let (r, outs) = e.run_with(
        "CALL QSTEST.EXTP(?, ?, ?)",
        vec![
            Value::int(21),
            Value::Num(qdecimal::Decimal::parse("1.50").unwrap()),
            Value::Null,
        ],
    );
    assert_eq!(r.sqlca.sqlcode, 0, "{:?}", r.sqlca);
    assert_eq!(
        outs.iter().map(|(_, v)| text(v)).collect::<Vec<_>>(),
        ["42", "2.50", "done"]
    );
    // No procedure of that name: the program itself, its arguments by
    // their own types.
    e.ok("DROP PROCEDURE QSTEST.EXTP");
    let rows = e.rows("SELECT COUNT(*) FROM QSYS2.SYSROUTINES WHERE ROUTINE_NAME = 'EXTP'");
    assert_eq!(text(&rows[0][0]), "0");
    let r = e.run("CALL QSTEST.EXTP(1, 12345.67, 'abcd')");
    assert_eq!(r.sqlca.sqlcode, 0, "{:?}", r.sqlca);
    let r =
        e.run("CREATE PROCEDURE QSTEST.NOPE (IN A INTEGER) LANGUAGE C EXTERNAL NAME QSTEST.NOPE");
    assert_eq!(r.sqlca.sqlcode, -84, "{:?}", r.sqlca);
}

#[test]
fn a_service_program_procedure_takes_its_parameters() {
    let mut e = env();
    // Eight by-reference parameters: past the six of a procedure pointer.
    e.object(
        "SRV8",
        "module SRV8 lang(QIR) ccsid(37) actgrp(*CALLER) nomain
proc SUM8($a: i32, $b: i32, $c: i32, $d: i32, $e: i32, $f: i32, $g: i32, $h: i32) export {
L0:
  %a = load $a
  %b = load $b
  %c = load $c
  %d = load $d
  %e = load $e
  %f = load $f
  %g = load $g
  %h = load $h
  %s1 = add %a, %b
  %s2 = add %s1, %c
  %s3 = add %s2, %d
  %s4 = add %s3, %e
  %s5 = add %s4, %f
  %s6 = add %s5, %g
  %s7 = add %s6, %h
  store $a, %s7
  ret
}
",
        PgmKind::SrvPgm,
    );
    e.ok("CREATE PROCEDURE QSTEST.SUM8 (INOUT A INTEGER, IN B INTEGER, IN C INTEGER, IN D INTEGER, IN E INTEGER, IN F INTEGER, IN G INTEGER, IN H INTEGER) LANGUAGE RPGLE EXTERNAL NAME 'QSTEST/SRV8(SUM8)' PARAMETER STYLE GENERAL");
    let (r, outs) = e.run_with(
        "CALL QSTEST.SUM8(?, 2, 3, 4, 5, 6, 7, 8)",
        vec![Value::int(1)],
    );
    assert_eq!(r.sqlca.sqlcode, 0, "{:?}", r.sqlca);
    assert_eq!(
        outs.iter().map(|(_, v)| text(v)).collect::<Vec<_>>(),
        ["36"]
    );
    e.ok("CREATE PROCEDURE QSTEST.NOSUCH (INOUT A INTEGER) LANGUAGE RPGLE EXTERNAL NAME 'QSTEST/SRV8(NOSUCH)' PARAMETER STYLE GENERAL");
    let (r, _) = e.run_with("CALL QSTEST.NOSUCH(?)", vec![Value::int(1)]);
    assert_eq!(r.sqlca.sqlcode, -204, "{:?}", r.sqlca);
}

#[test]
fn a_compound_statement_runs_on_its_own() {
    let mut e = env();
    e.ok("CREATE TABLE QSTEST.C (N INTEGER NOT NULL PRIMARY KEY, NOTE VARCHAR(10))");
    let r = e.run(
        "BEGIN
           DECLARE I INTEGER DEFAULT 0;
           DECLARE DUPS INTEGER DEFAULT 0;
           DECLARE CONTINUE HANDLER FOR SQLSTATE '23505' SET DUPS = DUPS + 1;
           L1: LOOP
             SET I = I + 1;
             IF MOD(I, 2) = 0 THEN
               INSERT INTO QSTEST.C VALUES (I, 'even');
             ELSE
               INSERT INTO QSTEST.C VALUES (I, 'odd');
             END IF;
             IF I >= 4 THEN
               LEAVE L1;
             END IF;
           END LOOP;
           INSERT INTO QSTEST.C VALUES (1, 'again');
           INSERT INTO QSTEST.C VALUES (100 + DUPS, 'dups');
         END",
    );
    assert_eq!(r.sqlca.sqlcode, 0, "{:?}", r.sqlca);
    // The same through EXECUTE IMMEDIATE.
    let req = Request {
        scope: "1:TEST".into(),
        desc: Desc {
            op: Op::ExecImm,
            sql_naming: true,
            ..Desc::default()
        },
        inputs: vec![Value::Str(
            "BEGIN DECLARE V VARCHAR(10) DEFAULT 'imm'; INSERT INTO QSTEST.C VALUES (200, V); END"
                .into(),
        )],
    };
    let (r, _) = qrpgrt::sqlcall::run_request(&mut e.job, req);
    assert_eq!(r.sqlca.sqlcode, 0, "{:?}", r.sqlca);
    let rows = e.rows("SELECT N, NOTE FROM QSTEST.C ORDER BY N");
    let got: Vec<String> = rows
        .iter()
        .map(|r| r.iter().map(text).collect::<Vec<_>>().join(","))
        .collect();
    assert_eq!(
        got,
        ["1,odd", "2,even", "3,odd", "4,even", "101,dups", "200,imm"]
    );
    // An exception no handler takes ends it with that error.
    let r = e.run("BEGIN INSERT INTO QSTEST.C VALUES (1, 'x'); END");
    assert_eq!(r.sqlca.sqlcode, -803, "{:?}", r.sqlca);
}

#[test]
fn an_atomic_compound_statement_is_undone_on_an_error() {
    let mut e = env();
    e.ok("CREATE SCHEMA CMPSCH");
    e.ok("CREATE TABLE CMPSCH.A (N INTEGER NOT NULL PRIMARY KEY)");
    let r = e.run(
        "BEGIN ATOMIC
           INSERT INTO CMPSCH.A VALUES (1);
           INSERT INTO CMPSCH.A VALUES (1);
         END",
    );
    assert_eq!(r.sqlca.sqlcode, -803, "{:?}", r.sqlca);
    assert!(e.rows("SELECT N FROM CMPSCH.A").is_empty());
    // NOT ATOMIC keeps what was done before the error.
    let r = e.run(
        "BEGIN NOT ATOMIC
           INSERT INTO CMPSCH.A VALUES (2);
           INSERT INTO CMPSCH.A VALUES (2);
         END",
    );
    assert_eq!(r.sqlca.sqlcode, -803, "{:?}", r.sqlca);
    let rows = e.rows("SELECT N FROM CMPSCH.A");
    assert_eq!(rows.iter().map(|r| text(&r[0])).collect::<Vec<_>>(), ["2"]);
}

#[test]
fn a_compound_statement_without_atomic_keeps_its_changes() {
    // pub400 (tools/conformance/sql/oracle/probes/sqlpl/at1.out): with
    // neither ATOMIC nor NOT ATOMIC the rows inserted before the error stay.
    let mut e = env();
    e.ok("CREATE SCHEMA CMPSCH2");
    e.ok("CREATE TABLE CMPSCH2.A (K INTEGER)");
    let r = e.run(
        "BEGIN INSERT INTO CMPSCH2.A VALUES (1); SIGNAL SQLSTATE '75001' SET MESSAGE_TEXT = 'stop'; END",
    );
    assert_eq!(r.sqlca.sqlcode, -438, "{:?}", r.sqlca);
    let r = e.run("BEGIN DECLARE V INT; INSERT INTO CMPSCH2.A VALUES (2); SET V = 1 / 0; END");
    assert_eq!(r.sqlca.sqlcode, -802, "{:?}", r.sqlca);
    let rows = e.rows("SELECT K FROM CMPSCH2.A ORDER BY K");
    assert_eq!(
        rows.iter().map(|r| text(&r[0])).collect::<Vec<_>>(),
        ["1", "2"]
    );
}
