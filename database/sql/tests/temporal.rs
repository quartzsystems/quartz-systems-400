// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! System-period temporal tables: the system-time columns and period,
//! versioning, the history rows changes write, `FOR SYSTEM_TIME` and
//! `CURRENT TEMPORAL SYSTEM_TIME`, as pub400 answers them
//! (tools/conformance/sql/oracle/probes/temporal/).

#![allow(clippy::too_many_lines)]

use std::sync::Arc;

use blockdev::{BlockDev, MemBlockDev};
use db::cmt::LckLvl;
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

fn under_commit(db: &mut Db) {
    let mut t = db.store.begin().unwrap();
    db.ctx
        .session
        .strcmtctl(&mut t, LckLvl::Chg, None, 1_767_225_600)
        .unwrap();
    t.commit().unwrap();
}

const TABLE: &str = "CREATE TABLE tsch/t (id INT NOT NULL, v VARCHAR(10), \
    sb TIMESTAMP(12) NOT NULL GENERATED ALWAYS AS ROW BEGIN, \
    se TIMESTAMP(12) NOT NULL GENERATED ALWAYS AS ROW END, \
    ts TIMESTAMP(12) GENERATED ALWAYS AS TRANSACTION START ID, \
    PERIOD FOR SYSTEM_TIME (sb, se))";

fn versioned(db: &mut Db) {
    db.ok("CREATE SCHEMA tsch");
    db.ok(TABLE);
    db.ok("CREATE TABLE tsch/t_h LIKE tsch/t");
    db.ok("ALTER TABLE tsch/t ADD VERSIONING USE HISTORY TABLE tsch/t_h");
}

#[test]
fn definitions_as_pub400() {
    let mut db = Db::new();
    db.ok("CREATE SCHEMA tsch");
    for (text, code) in [
        (
            "CREATE TABLE tsch/a (sb TIMESTAMP NOT NULL GENERATED ALWAYS AS ROW BEGIN)",
            -683,
        ),
        (
            "CREATE TABLE tsch/a (sb TIMESTAMP(12) GENERATED ALWAYS AS ROW BEGIN)",
            -593,
        ),
        (
            "CREATE TABLE tsch/a (a TIMESTAMP(12) NOT NULL GENERATED ALWAYS AS ROW BEGIN, \
             b TIMESTAMP(12) NOT NULL GENERATED ALWAYS AS ROW BEGIN)",
            -372,
        ),
        (
            "CREATE TABLE tsch/a (id INT, PERIOD FOR SYSTEM_TIME (sb, se))",
            -205,
        ),
        (
            "CREATE TABLE tsch/a (sb TIMESTAMP(12) NOT NULL GENERATED ALWAYS AS ROW BEGIN, \
             se TIMESTAMP(12) NOT NULL GENERATED ALWAYS AS ROW END, PERIOD SYSTEM_TIME (se, sb))",
            -20491,
        ),
    ] {
        assert_eq!(db.code(text), code, "{text}");
    }
    // The type may be left out.
    db.ok(
        "CREATE TABLE tsch/b (id INT, sb NOT NULL GENERATED ALWAYS AS ROW BEGIN, \
         se NOT NULL GENERATED ALWAYS AS ROW END, PERIOD SYSTEM_TIME (sb, se))",
    );
    db.ok(TABLE);
    // Versioning needs a transaction start ID column (reason 2).
    db.ok("CREATE TABLE tsch/b_h LIKE tsch/b");
    assert_eq!(
        db.code("ALTER TABLE tsch/b ADD VERSIONING USE HISTORY TABLE tsch/b_h"),
        -20490
    );
    assert_eq!(
        db.code("ALTER TABLE tsch/t ADD VERSIONING USE HISTORY TABLE tsch/nope"),
        -204
    );
    db.ok("CREATE TABLE tsch/h7 (id INT NOT NULL)");
    assert_eq!(
        db.code("ALTER TABLE tsch/t ADD VERSIONING USE HISTORY TABLE tsch/h7"),
        -20523
    );
    assert_eq!(
        db.code("ALTER TABLE tsch/t ADD VERSIONING USE HISTORY TABLE tsch/t"),
        -20523
    );
    assert_eq!(
        db.code("ALTER TABLE tsch/t ADD VERSIONING USE HISTORY TABLE tsch/b_h ADD COLUMN q INT"),
        -104
    );
    // Not versioned yet: no period queries, no DROP VERSIONING.
    assert_eq!(
        db.code("SELECT * FROM tsch/t FOR SYSTEM_TIME AS OF CURRENT TIMESTAMP"),
        -20524
    );
    assert_eq!(db.code("ALTER TABLE tsch/t DROP VERSIONING"), -20525);
    db.ok("CREATE TABLE tsch/t_h LIKE tsch/t");
    db.ok("ALTER TABLE tsch/t ADD VERSIONING USE HISTORY TABLE tsch/t_h ON DELETE ADD EXTRA ROW");
    assert_eq!(
        db.code("ALTER TABLE tsch/t ADD VERSIONING USE HISTORY TABLE tsch/t_h"),
        -20490
    );
    assert_eq!(db.code("ALTER TABLE tsch/t_h ADD COLUMN q INT"), -20525);
    assert_eq!(db.code("ALTER TABLE tsch/t_h ADD PRIMARY KEY (id)"), -20525);
    assert_eq!(
        db.code("ALTER TABLE tsch/t DROP PERIOD SYSTEM_TIME"),
        -20525
    );
    assert_eq!(db.code("ALTER TABLE tsch/t DROP COLUMN v"), -196);
    assert_eq!(db.code("DROP TABLE tsch/t_h"), -156);
    assert_eq!(db.code("TRUNCATE tsch/t"), -20525);
    // A column added to the table is added to its history table.
    db.ok("ALTER TABLE tsch/t ADD COLUMN w INT");
    db.ok("INSERT INTO tsch/t (id, v, w) VALUES (1, 'a', 5)");
    db.ok("UPDATE tsch/t SET v = 'b'");
    assert_eq!(db.rows("SELECT id, v, w FROM tsch/t_h"), [["1", "a", "5"]]);
    db.ok("ALTER TABLE tsch/t DROP VERSIONING");
    assert_eq!(db.code("ALTER TABLE tsch/t DROP VERSIONING"), -20525);
    assert_eq!(
        db.code("SELECT * FROM tsch/t FOR SYSTEM_TIME AS OF CURRENT TIMESTAMP"),
        -20524
    );
    db.ok("DROP TABLE tsch/t_h");
    db.ok("DROP TABLE tsch/t");
}

#[test]
fn changes_keep_history() {
    let mut db = Db::new();
    versioned(&mut db);
    // The history table is journaled to the schema's journal as made.
    db.ok("INSERT INTO tsch/t (id, v) VALUES (1, 'a'), (2, 'x')");
    assert_eq!(
        db.rows(
            "SELECT id, v, CHAR(se), CASE WHEN ts IS NULL THEN 'null' END FROM tsch/t ORDER BY id"
        ),
        [
            ["1", "a", "9999-12-30 00:00:00.000000000000", "null"],
            ["2", "x", "9999-12-30 00:00:00.000000000000", "null"]
        ]
    );
    assert_eq!(
        db.code("INSERT INTO tsch/t (id, v, sb) VALUES (3, 'c', CURRENT TIMESTAMP)"),
        -798
    );
    assert_eq!(db.code("UPDATE tsch/t SET sb = CURRENT TIMESTAMP"), -798);
    assert_eq!(db.code("INSERT INTO tsch/t_h (id, v, sb, se) VALUES (9, 'x', CURRENT TIMESTAMP, CURRENT TIMESTAMP)"), -150);
    assert_eq!(db.code("UPDATE tsch/t_h SET v = 'z'"), -150);
    let before = db.rows("SELECT CHAR(MAX(sb)) FROM tsch/t")[0][0].clone();
    db.ok("UPDATE tsch/t SET v = 'b' WHERE id = 1");
    db.ok("DELETE FROM tsch/t WHERE id = 2");
    let after = db.rows("SELECT CHAR(sb) FROM tsch/t WHERE id = 1")[0][0].clone();
    assert!(after > before);
    // The old rows, ended when they changed.
    assert_eq!(
        db.rows("SELECT id, v, CASE WHEN se > sb THEN 'ok' END FROM tsch/t_h ORDER BY id"),
        [["1", "a", "ok"], ["2", "x", "ok"]]
    );
    assert_eq!(
        db.rows(&format!(
            "SELECT id, v FROM tsch/t FOR SYSTEM_TIME AS OF '{before}' ORDER BY id"
        )),
        [["1", "a"], ["2", "x"]]
    );
    assert_eq!(
        db.rows(&format!(
            "SELECT id, v FROM tsch/t FOR SYSTEM_TIME AS OF '{after}' ORDER BY id"
        )),
        [["1", "b"], ["2", "x"]]
    );
    let last = db.rows("SELECT CHAR(MAX(se)) FROM tsch/t_h")[0][0].clone();
    assert_eq!(
        db.rows(&format!(
            "SELECT id, v FROM tsch/t FOR SYSTEM_TIME AS OF '{last}' ORDER BY id"
        )),
        [["1", "b"]]
    );
    assert_eq!(
        db.rows("SELECT id, v FROM tsch/t FOR SYSTEM_TIME FROM '2025-01-01' TO '9999-12-31' ORDER BY id, v"),
        [["1", "a"], ["1", "b"], ["2", "x"]]
    );
    assert_eq!(
        db.rows(
            "SELECT x.v FROM tsch/t FOR SYSTEM_TIME BETWEEN '2025-01-01' AND '2025-06-01' AS x"
        ),
        Vec::<Vec<String>>::new()
    );
    assert!(
        db.rows("SELECT id FROM tsch/t FOR SYSTEM_TIME FROM '2027-01-01' TO '2026-01-01'")
            .is_empty()
    );
    assert_eq!(
        db.code("SELECT id FROM tsch/t FOR SYSTEM_TIME AS OF 5"),
        -20524
    );
    assert_eq!(
        db.code("SELECT id FROM tsch/t FOR SYSTEM_TIME AS OF id"),
        -20524
    );
    assert_eq!(
        db.code("SELECT id FROM tsch/t FOR SYSTEM_TIME AS OF NULL"),
        -206
    );
    assert_eq!(
        db.code("SELECT id FROM tsch/t_h FOR SYSTEM_TIME AS OF CURRENT TIMESTAMP"),
        -20524
    );
    // The register: queries read as of it, changes are refused.
    db.ok(&format!("SET CURRENT TEMPORAL SYSTEM_TIME = '{before}'"));
    assert_eq!(
        db.rows("SELECT id, v FROM tsch/t ORDER BY id"),
        [["1", "a"], ["2", "x"]]
    );
    assert_eq!(
        db.code("INSERT INTO tsch/t (id, v) VALUES (3, 'd')"),
        -20535
    );
    assert_eq!(
        db.code("SELECT id FROM tsch/t FOR SYSTEM_TIME AS OF CURRENT TIMESTAMP"),
        -20524
    );
    db.ok("SET CURRENT TEMPORAL SYSTEM_TIME = NULL");
    assert_eq!(db.rows("VALUES CURRENT TEMPORAL SYSTEM_TIME"), [["-"]]);
    db.ok("SET CURRENT TEMPORAL SYSTEM_TIME = '2020-01-01'");
    assert_eq!(
        db.rows("VALUES CHAR(CURRENT TEMPORAL SYSTEM_TIME)"),
        [["2020-01-01 00:00:00.000000000000"]]
    );
    assert_eq!(db.code("SET CURRENT TEMPORAL SYSTEM_TIME = 5"), -20524);
    db.ok("SET CURRENT TEMPORAL SYSTEM_TIME = NULL");
    // History rows are deleted as any rows; the table goes with its history.
    db.ok("DELETE FROM tsch/t_h WHERE id = 2");
    db.ok("DROP TABLE tsch/t");
    assert_eq!(db.code("SELECT * FROM tsch/t_h"), -204);
}

#[test]
fn commit_cycles_share_a_time() {
    let mut db = Db::new();
    versioned(&mut db);
    under_commit(&mut db);
    db.ok("INSERT INTO tsch/t (id, v) VALUES (1, 'a'), (2, 'b')");
    // Rows the cycle wrote make no history rows.
    db.ok("UPDATE tsch/t SET v = 'c' WHERE id = 1");
    assert_eq!(db.rows("SELECT COUNT(DISTINCT sb) FROM tsch/t"), [["1"]]);
    assert_eq!(db.rows("SELECT COUNT(*) FROM tsch/t_h"), [["0"]]);
    db.ok("COMMIT");
    db.ok("UPDATE tsch/t SET v = 'd'");
    assert_eq!(db.rows("SELECT COUNT(*) FROM tsch/t_h"), [["2"]]);
    db.ok("ROLLBACK");
    assert_eq!(db.rows("SELECT COUNT(*) FROM tsch/t_h"), [["0"]]);
    assert_eq!(db.rows("SELECT v FROM tsch/t ORDER BY id"), [["c"], ["b"]]);
    db.ok("COMMIT");
}

#[test]
fn changes_need_journals() {
    let mut db = Db::new();
    // QSTEST has no journal: the tables are not journaled.
    db.ok(&TABLE.replace("tsch/t", "qstest/t"));
    db.ok("CREATE TABLE qstest/t_h LIKE qstest/t");
    db.ok("ALTER TABLE qstest/t ADD VERSIONING USE HISTORY TABLE qstest/t_h");
    db.ok("INSERT INTO qstest/t (id) VALUES (1)");
    let (ca, _) = db.run("UPDATE qstest/t SET sb = CURRENT TIMESTAMP");
    assert_eq!(ca.sqlcode, -7008);
    assert!(ca.line().contains("T_H"), "{}", ca.line());
    assert_eq!(db.code("DELETE FROM qstest/t"), -7008);
}

#[test]
fn catalog_and_extra_rows() {
    let mut db = Db::new();
    db.ok("CREATE SCHEMA tsch");
    db.ok("CREATE TABLE tsch/t (id INT NOT NULL, v VARCHAR(10))");
    db.ok("INSERT INTO tsch/t VALUES (1, 'a')");
    // Columns added in one statement with the period; rows there take
    // the start and end of time.
    db.ok(
        "ALTER TABLE tsch/t ADD COLUMN sb TIMESTAMP(12) NOT NULL GENERATED ALWAYS AS ROW BEGIN \
         ADD COLUMN se TIMESTAMP(12) NOT NULL GENERATED ALWAYS AS ROW END \
         ADD COLUMN ts TIMESTAMP(12) GENERATED ALWAYS AS TRANSACTION START ID \
         ADD PERIOD FOR SYSTEM_TIME (sb, se)",
    );
    assert_eq!(
        db.rows("SELECT CHAR(sb), CHAR(se), ts FROM tsch/t"),
        [[
            "0001-01-01 00:00:00.000000000000",
            "9999-12-30 00:00:00.000000000000",
            "-"
        ]]
    );
    assert_eq!(
        db.rows("SELECT COLUMN_NAME, HAS_DEFAULT FROM QSYS2.SYSCOLUMNS WHERE TABLE_SCHEMA = 'TSCH' AND TABLE_NAME = 'T' ORDER BY ORDINAL_POSITION"),
        [["ID", "N"], ["V", "Y"], ["SB", "Q"], ["SE", "R"], ["TS", "X"]]
    );
    db.ok("CREATE TABLE tsch/t_h LIKE tsch/t");
    assert_eq!(
        db.rows("SELECT TABLE_NAME, TEMPORAL_TYPE FROM QSYS2.SYSTABLES WHERE TABLE_SCHEMA = 'TSCH' AND TABLE_TYPE = 'T' ORDER BY 1"),
        [["T", "N"], ["T_H", "N"]]
    );
    db.ok("ALTER TABLE tsch/t ADD VERSIONING USE HISTORY TABLE tsch/t_h ON DELETE ADD EXTRA ROW");
    assert_eq!(
        db.rows("SELECT TABLE_NAME, TEMPORAL_TYPE FROM QSYS2.SYSTABLES WHERE TABLE_SCHEMA = 'TSCH' AND TABLE_TYPE = 'T' ORDER BY 1"),
        [["T", "S"], ["T_H", "H"]]
    );
    assert_eq!(
        db.rows("SELECT PERIOD_NAME, TABLE_NAME, BEGIN_COLUMN_NAME, END_COLUMN_NAME, HISTORY_TABLE_NAME, ON_DELETE_ADD_EXTRA_ROW, VERSIONING_STATUS FROM QSYS2.SYSPERIODS WHERE TABLE_SCHEMA = 'TSCH'"),
        [["SYSTEM_TIME", "T", "SB", "SE", "T_H", "YES", "E"]]
    );
    assert_eq!(
        db.rows("SELECT HISTORY_TABLE_NAME, VERSIONING_STATUS, TABLE_NAME FROM QSYS2.SYSHISTORYTABLES WHERE TABLE_SCHEMA = 'TSCH'"),
        [["T_H", "E", "T"]]
    );
    // A delete with ON DELETE ADD EXTRA ROW writes the old row and an
    // empty-period row, which no period query shows.
    db.ok("DELETE FROM tsch/t");
    assert_eq!(
        db.rows("SELECT COUNT(*), SUM(CASE WHEN sb = se THEN 1 ELSE 0 END) FROM tsch/t_h"),
        [["2", "1"]]
    );
    assert_eq!(
        db.rows("SELECT id FROM tsch/t FOR SYSTEM_TIME FROM '0001-01-01' TO '9999-12-30'"),
        [["1"]]
    );
}

#[test]
fn views_over_a_period() {
    let mut db = Db::new();
    versioned(&mut db);
    // A view may name a period; it is read-only, as pub400's.
    db.ok("CREATE VIEW tsch/tv AS SELECT id FROM tsch/t FOR SYSTEM_TIME AS OF '2020-01-01'");
    assert_eq!(db.code("UPDATE tsch/tv SET id = 1"), -150);
    db.ok("CREATE VIEW tsch/tw AS SELECT id FROM tsch/t FOR SYSTEM_TIME AS OF '9000-01-01'");
    assert!(db.rows("SELECT id FROM tsch/tw").is_empty());
    db.ok("INSERT INTO tsch/t (id, v) VALUES (7, 'a')");
    assert_eq!(db.rows("SELECT id FROM tsch/tw"), [["7"]]);
    assert!(db.rows("SELECT id FROM tsch/tv").is_empty());
}
