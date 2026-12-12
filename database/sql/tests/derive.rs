// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Result types worked out before a row is read: `CREATE TABLE AS`, views
//! and `DESCRIBE` give an expression column the type IBM derives (the
//! primary's answers are `tools/conformance/sql/expected/types/DERIVE*`).

use std::sync::Arc;

use blockdev::{BlockDev, MemBlockDev};
use qsname::Name;
use sql::{Naming, Outcome, SqlContext, SqlError, prepare};
use store::obj::ops::{self, NameContext};
use store::obj::{CreateParams, JobHandle, types};
use store::{FormatParams, Store, StoreConfig};

struct Db {
    store: Store,
    ctx: SqlContext,
}

impl Db {
    fn new() -> Self {
        let d = Arc::new(MemBlockDev::with_seed(8192, 11));
        let params = FormatParams {
            asp_number: 1,
            asp_uuid: [4; 16],
            unit_uuids: vec![[5; 16]],
            unit_serials: Vec::new(),
            wal_pages: 1024,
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

    fn run(&mut self, text: &str) -> Result<Outcome, SqlError> {
        let p = prepare(text, Naming::Sys)?;
        let mut t = self.store.begin().unwrap();
        let r = p.execute(&mut t, &mut self.ctx, &[]);
        match &r {
            Ok(_) => t.commit().unwrap(),
            Err(_) => t.abort(),
        }
        r
    }

    fn ok(&mut self, text: &str) {
        self.run(text).unwrap_or_else(|e| panic!("{text}: {e}"));
    }

    fn code(&mut self, text: &str) -> i32 {
        self.run(text).map_or_else(|e| e.sqlcode(), |_| 0)
    }

    /// Each column of a table as `NAME TYPE(len[,scale]) Y|N`.
    fn columns(&mut self, table: &str) -> Vec<String> {
        let q = format!(
            "SELECT COLUMN_NAME, DATA_TYPE, LENGTH, NUMERIC_SCALE, IS_NULLABLE FROM QSYS2.SYSCOLUMNS \
             WHERE TABLE_SCHEMA = 'QSTEST' AND TABLE_NAME = '{table}' ORDER BY ORDINAL_POSITION"
        );
        let Outcome::Rows(rs) = self.run(&q).unwrap() else {
            panic!("rows")
        };
        rs.rows
            .iter()
            .map(|r| {
                let scale = if r[3].is_null() {
                    String::new()
                } else {
                    format!(",{}", r[3])
                };
                format!(
                    "{} {}({}{scale}) {}",
                    r[0].to_string().trim_end(),
                    r[1].to_string().trim_end(),
                    r[2],
                    r[4]
                )
            })
            .collect()
    }

    /// The SQLDA entries a `DESCRIBE` of `text` gives: (SQLTYPE, SQLLEN).
    fn describe(&mut self, text: &str) -> Vec<(i16, i32)> {
        let p = prepare(text, Naming::Sys).unwrap();
        let mut t = self.store.begin().unwrap();
        let got = sql::embed::describe::entries(&mut t, &mut self.ctx, &p.statement, false)
            .into_iter()
            .map(|e| (e.col.sqltype(), e.col.len))
            .collect();
        t.abort();
        got
    }
}

const TABLE: &str = "CREATE TABLE QSTEST/DV_T (I INTEGER NOT NULL, S SMALLINT, B BIGINT, \
    D DECIMAL(7, 2) NOT NULL, D2 DECIMAL(5, 0), N NUMERIC(9, 3), F DOUBLE, R REAL, \
    C CHAR(10) NOT NULL, V VARCHAR(20), DT DATE, TM TIME, TS TIMESTAMP)";

#[test]
fn create_table_as_derives_ibm_types() {
    let mut db = Db::new();
    db.ok(TABLE);
    db.ok(
        "CREATE TABLE QSTEST/DV_A AS (SELECT D + 1 AS A1, D * N AS A2, D / D2 AS A3, \
         C || V AS A4, SUBSTR(C, 2, 3) AS A5, SUBSTR(C, 2) AS A6, LEFT(C, 3) AS A7, \
         REPLACE(V, 'a', 'bb') AS A8, TRANSLATE(C) AS A9, DEC(D) AS A10, CEILING(D) AS A11, \
         ABS(S) AS A12, COALESCE(D2, I) AS A13, CASE WHEN I > 0 THEN 'a' END AS A14, \
         (SELECT MAX(D) FROM QSTEST/DV_T) AS A15 FROM QSTEST/DV_T) WITH NO DATA",
    );
    assert_eq!(
        db.columns("DV_A"),
        [
            "A1 DECIMAL(8,2) N",
            "A2 DECIMAL(16,5) Y",
            "A3 DECIMAL(31,26) Y",
            "A4 VARCHAR(30) Y",
            "A5 CHAR(3) N",
            "A6 CHAR(9) N",
            "A7 VARCHAR(10) N",
            "A8 VARCHAR(40) Y",
            "A9 CHAR(10) N",
            "A10 DECIMAL(15,0) N",
            "A11 DECIMAL(7,0) N",
            "A12 INTEGER(4,0) Y",
            "A13 DECIMAL(11,0) N",
            "A14 VARCHAR(1) Y",
            "A15 DECIMAL(7,2) Y",
        ]
    );
}

#[test]
fn a_query_takes_integer_constants_as_integers() {
    let mut db = Db::new();
    db.ok(TABLE);
    // In a definition `D + 1` counts the constant's digits; a query run
    // and its DESCRIBE take it as an INTEGER (the primary).
    db.ok("CREATE VIEW QSTEST/DV_V AS SELECT D + 1 AS X, D * 2 AS Y FROM QSTEST/DV_T");
    assert_eq!(db.columns("DV_V"), ["X DECIMAL(8,2) N", "Y DECIMAL(8,2) N"]);
    assert_eq!(
        db.describe("SELECT D + 1 FROM QSTEST/DV_T"),
        [(484, 14 * 256 + 2)]
    );
    // Read through the view, its columns keep the view's types.
    assert_eq!(
        db.describe("SELECT X, Y FROM QSTEST/DV_V"),
        [(484, 8 * 256 + 2), (484, 8 * 256 + 2)]
    );
}

#[test]
fn a_view_of_expressions_follows_an_altered_table() {
    let mut db = Db::new();
    db.ok("CREATE TABLE QSTEST/DW_T (I INTEGER NOT NULL, D DECIMAL(7, 2), C CHAR(10))");
    db.ok(
        "CREATE VIEW QSTEST/DW_V AS SELECT D * 2 AS X2, CHAR(D) AS X7, UPPER(C) AS X10, \
         (SELECT MAX(D) FROM QSTEST/DW_T) AS X9 FROM QSTEST/DW_T",
    );
    db.ok("ALTER TABLE QSTEST/DW_T ALTER COLUMN D SET DATA TYPE DECIMAL(9, 3)");
    db.ok("ALTER TABLE QSTEST/DW_T ALTER COLUMN C SET DATA TYPE CHAR(15)");
    assert_eq!(
        db.columns("DW_V"),
        [
            "X2 DECIMAL(10,3) Y",
            "X7 CHAR(11) Y",
            "X10 CHAR(15) Y",
            "X9 DECIMAL(9,3) Y"
        ]
    );
}

#[test]
fn describe_types_expressions_as_a_run_does() {
    let mut db = Db::new();
    db.ok(TABLE);
    assert_eq!(
        db.describe(
            "SELECT D * N, C || V, SUBSTR(C, 2, 3), DT - DT, \
             (SELECT MAX(D) FROM QSTEST/DV_T), CASE WHEN I > 0 THEN 'a' END FROM QSTEST/DV_T"
        ),
        [
            (485, 16 * 256 + 5),
            (449, 30),
            (452, 3),
            (485, 8 * 256),
            (485, 7 * 256 + 2),
            (449, 1)
        ]
    );
    // A union is described by its planned columns.
    assert_eq!(
        db.describe("SELECT I FROM QSTEST/DV_T UNION SELECT S FROM QSTEST/DV_T"),
        [(497, 4)]
    );
}

#[test]
fn unknown_columns_are_refused_before_a_row_is_read() {
    let mut db = Db::new();
    db.ok(TABLE);
    for (text, code) in [
        ("SELECT NO_SUCH FROM QSTEST/DV_T", -206),
        ("SELECT I, NO_SUCH + 1 FROM QSTEST/DV_T", -206),
        ("SELECT X.NO_SUCH FROM QSTEST/DV_T X", -205),
        ("SELECT UPPER(NO_SUCH) FROM QSTEST/DV_T", -206),
        ("SELECT I FROM QSTEST/DV_T WHERE NO_SUCH = 1", -206),
        ("SELECT I FROM QSTEST/DV_T ORDER BY NO_SUCH", -206),
        (
            "CREATE VIEW QSTEST/DV_X AS SELECT NO_SUCH FROM QSTEST/DV_T",
            -206,
        ),
        (
            "CREATE TABLE QSTEST/DV_X AS (SELECT I, NO_SUCH FROM QSTEST/DV_T) WITH NO DATA",
            -206,
        ),
        // Keywords in a function's arguments are no columns.
        (
            "SELECT CHAR(DT, ISO), STRIP(C, B, ' '), EXTRACT(YEAR FROM DT) FROM QSTEST/DV_T",
            0,
        ),
        ("SELECT I AS K FROM QSTEST/DV_T ORDER BY K", 0),
        // A column without a worked-out type is refused, not guessed.
        (
            "CREATE TABLE QSTEST/DV_N AS (SELECT NULL AS X FROM QSTEST/DV_T) WITH NO DATA",
            -84,
        ),
        (
            "CREATE VIEW QSTEST/DV_N AS SELECT NULL AS X FROM QSTEST/DV_T",
            -84,
        ),
    ] {
        assert_eq!(db.code(text), code, "{text}");
    }
}
