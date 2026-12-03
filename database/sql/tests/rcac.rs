// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Row and column access control: permissions and masks, activation,
//! what queries and changes see, the catalog. pub400 refuses these to
//! an account without the security administrator's usage, so the rules
//! are IBM's documented ones (QS/400's reading, `docs/SQL.md`).

#![allow(clippy::too_many_lines)]

use std::sync::Arc;

use blockdev::{BlockDev, MemBlockDev};
use qsname::Name;
use sql::{Naming, Outcome, SqlContext, prepare};
use store::obj::ops::{self, NameContext};
use store::obj::{CreateParams, JobHandle, ObjectId, types};
use store::{FormatParams, Store, StoreConfig};

fn open_new() -> (Store, ObjectId, ObjectId) {
    let d = Arc::new(MemBlockDev::with_seed(16384, 13));
    let params = FormatParams {
        asp_number: 1,
        asp_uuid: [4; 16],
        unit_uuids: vec![[5; 16]],
        unit_serials: Vec::new(),
        wal_pages: 128,
        now: 1_767_225_600,
    };
    let mut store = Store::format(
        vec![Box::new(d) as Box<dyn BlockDev>],
        &params,
        StoreConfig::default(),
    )
    .unwrap();
    let (qsys, lib) = {
        let mut t = store.begin().unwrap();
        let qsys = ops::bootstrap(&mut t, 1_767_225_600, "QS400").unwrap();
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
                now: 1_767_225_600,
                by_system: false,
            },
        )
        .unwrap();
        t.commit().unwrap();
        (qsys, lib)
    };
    (store, qsys, lib)
}

struct Db {
    store: Store,
    ctx: SqlContext,
}

impl Db {
    fn new() -> Self {
        let (store, qsys, lib) = open_new();
        let mut ctx = SqlContext::new(
            qsys,
            JobHandle(1),
            NameContext {
                curlib: Some(lib),
                libl: vec![lib],
            },
        );
        ctx.now = Some(1_767_225_600);
        Self { store, ctx }
    }

    /// Run through the SQLCA path.
    fn run(&mut self, text: &str) -> (sql::Sqlca, Option<Outcome>) {
        let p = prepare(text, Naming::Sys).unwrap_or_else(|e| panic!("{text}: {e}"));
        let mut t = self.store.begin().unwrap();
        let r = p.run(&mut t, &mut self.ctx, &[]);
        if r.0.is_error() {
            t.abort();
        } else {
            t.commit().unwrap();
        }
        r
    }

    fn ok(&mut self, text: &str) -> Outcome {
        let (ca, o) = self.run(text);
        assert!(!ca.is_error(), "{text}: {}", ca.line());
        o.unwrap()
    }

    fn rows(&mut self, text: &str) -> Vec<Vec<String>> {
        match self.ok(text) {
            Outcome::Rows(rs) => rs
                .rows
                .iter()
                .map(|r| {
                    r.iter()
                        .map(|v| {
                            if v.is_null() {
                                "-".into()
                            } else {
                                v.to_string().trim_end().to_string()
                            }
                        })
                        .collect()
                })
                .collect(),
            o => panic!("{text}: {o:?}"),
        }
    }

    fn code(&mut self, text: &str) -> i32 {
        match prepare(text, Naming::Sys) {
            Err(e) => sql::Sqlca::from_error(&e).sqlcode,
            Ok(_) => self.run(text).0.sqlcode,
        }
    }
}

#[test]
fn permissions_and_masks() {
    let mut db = Db::new();
    db.ok("CREATE SCHEMA rsch");
    db.ok("CREATE TABLE rsch/emp (id INT NOT NULL, name VARCHAR(10), sal DEC(7, 2))");
    db.ok("INSERT INTO rsch/emp VALUES (1, 'A', 100), (2, 'B', 200)");
    db.ok("CREATE PERMISSION rsch/p1 ON rsch/emp FOR ROWS WHERE id = 1 ENFORCED FOR ALL ACCESS ENABLE");
    db.ok("CREATE MASK rsch/m1 ON rsch/emp AS e FOR COLUMN sal RETURN CASE WHEN e.id = 2 THEN e.sal ELSE 0 END ENABLE");
    assert_eq!(
        db.code(
            "CREATE PERMISSION rsch/p1 ON rsch/emp FOR ROWS WHERE 1 = 1 ENFORCED FOR ALL ACCESS"
        ),
        -601
    );
    assert_eq!(
        db.code("CREATE MASK rsch/m2 ON rsch/emp FOR COLUMN nope RETURN 0"),
        -205
    );
    // Not active yet: every row, as stored.
    assert_eq!(
        db.rows("SELECT id, sal FROM rsch/emp ORDER BY id"),
        [["1", "100.00"], ["2", "200.00"]]
    );
    db.ok("ALTER TABLE rsch/emp ACTIVATE ROW ACCESS CONTROL ACTIVATE COLUMN ACCESS CONTROL");
    assert_eq!(db.rows("SELECT id, sal FROM rsch/emp"), [["1", "0.00"]]);
    // Predicates see the stored values.
    assert_eq!(db.rows("SELECT id FROM rsch/emp WHERE sal = 100"), [["1"]]);
    assert_eq!(
        db.rows("SELECT TABLE_NAME, CONTROL FROM QSYS2.SYSTABLES WHERE TABLE_SCHEMA = 'RSCH' AND TABLE_NAME = 'EMP'"),
        [["EMP", "B"]]
    );
    assert_eq!(
        db.rows("SELECT RCAC_NAME, CONTROL_TYPE, IMPLICIT, ENABLE, COLUMN_NAME FROM QSYS2.SYSCONTROLS ORDER BY 1"),
        [
            ["M1", "M", "N", "Y", "SAL"],
            ["P1", "R", "N", "Y", ""],
            ["QIBM_DEFAULT_EMP_RSCH", "R", "Y", "Y", ""]
        ]
    );
    // Changes: only the rows permitted, and rows must stay permitted.
    assert_eq!(db.code("INSERT INTO rsch/emp VALUES (3, 'C', 300)"), -20471);
    db.ok("UPDATE rsch/emp SET sal = sal + 1");
    db.ok("ALTER PERMISSION rsch/p1 DISABLE");
    assert!(db.rows("SELECT id FROM rsch/emp").is_empty());
    db.ok("ALTER PERMISSION rsch/p1 ENABLE");
    db.ok("DROP MASK rsch/m1");
    assert_eq!(db.rows("SELECT sal FROM rsch/emp"), [["101.00"]]);
    db.ok("ALTER TABLE rsch/emp DEACTIVATE ROW ACCESS CONTROL");
    assert_eq!(
        db.rows("SELECT sal FROM rsch/emp ORDER BY id"),
        [["101.00"], ["200.00"]]
    );
    db.ok("DROP PERMISSION rsch/p1");
    assert_eq!(db.code("DROP PERMISSION rsch/p1"), -204);
    assert_eq!(
        db.rows("VALUES VERIFY_GROUP_FOR_USER(SESSION_USER, 'QPGMR')"),
        [["0"]]
    );
    assert_eq!(
        db.rows("VALUES VERIFY_GROUP_FOR_USER(SESSION_USER, SESSION_USER, 'X')"),
        [["1"]]
    );
}

#[test]
fn rules_call_built_in_functions() {
    let mut db = Db::new();
    db.ok("CREATE SCHEMA rsch");
    db.ok("CREATE TABLE rsch/emp (id INT NOT NULL, name VARCHAR(10))");
    db.ok("CREATE FUNCTION rsch/f (x INT) RETURNS INT LANGUAGE SQL SECURED RETURN x");
    assert_eq!(
        db.code("CREATE PERMISSION rsch/p1 ON rsch/emp FOR ROWS WHERE rsch/f(id) = 1 ENFORCED FOR ALL ACCESS"),
        -84
    );
    db.ok(
        "CREATE PERMISSION rsch/p1 ON rsch/emp FOR ROWS WHERE ABS(id) = 1 ENFORCED FOR ALL ACCESS",
    );
}
