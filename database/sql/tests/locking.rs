// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `LOCK TABLE` and `SKIP LOCKED DATA` on changes, between two jobs: what
//! the primary did with two connections (`LOCK TABLE ... IN EXCLUSIVE MODE`
//! keeps the other job out across statements until `COMMIT`; `IN SHARE
//! MODE` lets it read and not change).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use blockdev::{BlockDev, MemBlockDev};
use db::cmt::LckLvl;
use db::odp::SharedLocks;
use qsname::Name;
use sql::embed::{Desc, Embedded, Op, Reply, Request, Session};
use sql::{Naming, RunOpts, SqlContext, runsqlstm};
use store::obj::ops::{self, NameContext};
use store::obj::{CreateParams, JobHandle, ObjectId, types};
use store::{FormatParams, Store, StoreConfig};

const NOW: u64 = 1_767_225_600;
/// `SQL0913`: in use by another job.
const IN_USE: i32 = -913;

struct Fixture {
    store: Rc<RefCell<Store>>,
    qsys: ObjectId,
    names: NameContext,
    locks: SharedLocks,
}

fn fixture() -> Fixture {
    let d = Arc::new(MemBlockDev::with_seed(32768, 43));
    let params = FormatParams {
        asp_number: 1,
        asp_uuid: [4; 16],
        unit_uuids: vec![[5; 16]],
        unit_serials: Vec::new(),
        wal_pages: 256,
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
    let f = Fixture {
        store: Rc::new(RefCell::new(store)),
        qsys,
        names: NameContext {
            curlib: Some(lib),
            libl: vec![lib],
        },
        locks: db::odp::new_shared(),
    };
    let mut ctx = SqlContext::new(f.qsys, JobHandle(9), f.names.clone());
    ctx.now = Some(NOW);
    let opts = RunOpts {
        naming: Naming::Sql,
        ..RunOpts::default()
    };
    let text = "CREATE SCHEMA LKQ;
        CREATE TABLE LKQ.T (ID INT NOT NULL, V INT);
        INSERT INTO LKQ.T VALUES (1, 10), (2, 20), (3, 30);
        CREATE VIEW LKQ.V AS SELECT ID FROM LKQ.T;";
    let r = runsqlstm(&mut f.store.borrow_mut(), &mut ctx, text, &opts).unwrap();
    assert_eq!(r.errors, 0, "{}", r.listing);
    f
}

fn job(f: &Fixture, n: u64) -> Session {
    let mut ctx = SqlContext::with_locks(f.qsys, JobHandle(n), f.names.clone(), f.locks.clone());
    ctx.now = Some(NOW);
    ctx.yield_every = Duration::ZERO;
    Session::with_ctx(Box::new(Rc::clone(&f.store)), ctx)
}

fn run(s: &mut Session, commit: Option<LckLvl>, op: Op, text: &str) -> Reply {
    s.run(&Request {
        scope: "1:A".into(),
        desc: Desc {
            op,
            text: text.into(),
            sql_naming: true,
            commit,
            ..Desc::default()
        },
        inputs: Vec::new(),
    })
}

fn code(s: &mut Session, commit: Option<LckLvl>, text: &str) -> i32 {
    run(s, commit, Op::Exec, text).sqlca.sqlcode
}

fn count(s: &mut Session, commit: Option<LckLvl>, text: &str) -> i32 {
    let r = run(s, commit, Op::Exec, text);
    assert!(r.sqlca.sqlcode >= 0, "{text}: {}", r.sqlca.line());
    r.sqlca.sqlerrd[2]
}

const CHG: Option<LckLvl> = Some(LckLvl::Chg);

#[test]
fn lock_table_keeps_others_out_until_the_unit_of_work_ends() {
    let f = fixture();
    let mut a = job(&f, 1);
    let mut b = job(&f, 2);
    assert_eq!(code(&mut a, CHG, "LOCK TABLE LKQ.T IN EXCLUSIVE MODE"), 0);
    assert_eq!(code(&mut b, CHG, "UPDATE LKQ.T SET V = 0"), IN_USE);
    assert_eq!(code(&mut b, CHG, "LOCK TABLE LKQ.T IN SHARE MODE"), IN_USE);
    // Another statement of its own does not end the unit of work.
    assert_eq!(
        code(&mut a, CHG, "UPDATE LKQ.T SET V = V + 1 WHERE ID = 1"),
        0
    );
    assert_eq!(code(&mut b, CHG, "LOCK TABLE LKQ.T IN SHARE MODE"), IN_USE);
    assert_eq!(code(&mut a, CHG, "COMMIT"), 0);
    // Shared: both may hold it, and neither changes the table.
    assert_eq!(code(&mut b, CHG, "LOCK TABLE LKQ.T IN SHARE MODE"), 0);
    assert_eq!(code(&mut a, CHG, "LOCK TABLE LKQ.T IN SHARE MODE"), 0);
    assert_eq!(
        code(&mut a, CHG, "LOCK TABLE LKQ.T IN EXCLUSIVE MODE ALLOW READ"),
        IN_USE
    );
    assert_eq!(code(&mut b, CHG, "COMMIT"), 0);
    assert_eq!(code(&mut a, CHG, "COMMIT"), 0);
    // Allow read: another job's exclusive or shared lock waits.
    assert_eq!(
        code(&mut a, CHG, "LOCK TABLE LKQ.T IN EXCLUSIVE MODE ALLOW READ"),
        0
    );
    assert_eq!(code(&mut b, CHG, "LOCK TABLE LKQ.T IN SHARE MODE"), IN_USE);
    assert_eq!(code(&mut a, CHG, "ROLLBACK"), 0);
    assert_eq!(code(&mut b, CHG, "LOCK TABLE LKQ.T IN EXCLUSIVE MODE"), 0);
    assert_eq!(code(&mut b, CHG, "COMMIT HOLD"), 0);
    assert_eq!(code(&mut a, CHG, "LOCK TABLE LKQ.T IN SHARE MODE"), IN_USE);
    assert_eq!(code(&mut b, CHG, "COMMIT"), 0);
    // Not a table.
    assert_eq!(code(&mut a, CHG, "LOCK TABLE LKQ.V IN SHARE MODE"), -156);
    assert_eq!(
        code(&mut a, CHG, "LOCK TABLE QSYS2.SYSTABLES IN SHARE MODE"),
        -156
    );
    assert_eq!(
        code(&mut a, CHG, "LOCK TABLE LKQ.NOSUCH IN SHARE MODE"),
        -204
    );
    assert_eq!(
        code(&mut a, CHG, "LOCK TABLE LKQ.T IN SHARE MODE ALLOW READ"),
        -104
    );
}

#[test]
fn skip_locked_data_leaves_rows_another_job_holds() {
    let f = fixture();
    let mut a = job(&f, 1);
    let mut b = job(&f, 2);
    // Job A holds row 2 locked in its unit of work.
    assert_eq!(
        count(&mut a, CHG, "UPDATE LKQ.T SET V = 21 WHERE ID = 2"),
        1
    );
    assert_eq!(code(&mut b, CHG, "UPDATE LKQ.T SET V = 0"), IN_USE);
    assert_eq!(
        count(&mut b, CHG, "UPDATE LKQ.T SET V = 0 SKIP LOCKED DATA"),
        2
    );
    assert_eq!(code(&mut b, CHG, "DELETE FROM LKQ.T WHERE ID = 2"), IN_USE);
    let r = run(
        &mut b,
        CHG,
        Op::Exec,
        "DELETE FROM LKQ.T WHERE ID = 2 SKIP LOCKED DATA",
    );
    assert_eq!(r.sqlca.sqlcode, 100);
    assert_eq!(code(&mut b, CHG, "COMMIT"), 0);
    assert_eq!(code(&mut a, CHG, "COMMIT"), 0);
    assert_eq!(
        count(
            &mut a,
            CHG,
            "DELETE FROM LKQ.T WHERE V = 0 SKIP LOCKED DATA"
        ),
        2
    );
    assert_eq!(code(&mut a, CHG, "COMMIT"), 0);
}
