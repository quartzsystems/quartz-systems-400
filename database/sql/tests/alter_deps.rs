// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `ALTER TABLE` of a table with indexes, views and logical files over
//! it: they follow the new format (`tools/conformance/sql/oracle/probes/alter/`),
//! `DROP COLUMN` drops what uses the column (`CASCADE`) or refuses
//! (`RESTRICT`), and the primary key keys the table's path.

#![allow(clippy::too_many_lines)]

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
        let d = Arc::new(MemBlockDev::with_seed(16384, 11));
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
        let mut t = store.begin().unwrap();
        let qsys = ops::bootstrap(&mut t, 1_767_225_600, "QS400").unwrap();
        let lib = ops::create(
            &mut t,
            &CreateParams {
                library: qsys,
                name: Name::parse("QSTEST").unwrap(),
                type_code: types::LIB,
                attribute: String::new(),
                text: String::new(),
                owner: "QSECOFR".into(),
                system: "QS400".into(),
                now: 1_767_225_600,
                by_system: false,
            },
        )
        .unwrap();
        t.commit().unwrap();
        let mut ctx = SqlContext::new(
            qsys,
            JobHandle(1),
            NameContext {
                curlib: Some(lib),
                libl: vec![lib],
            },
        );
        ctx.now = Some(1_767_225_600);
        ctx.user = "QSECOFR".into();
        let mut db = Self { store, ctx };
        // A schema, so its tables are journaled (cascades need it).
        db.ok("CREATE SCHEMA IT");
        db
    }

    fn run(&mut self, text: &str) -> Result<Outcome, SqlError> {
        let p = prepare(text, Naming::Sql)?;
        let mut t = self.store.begin().unwrap();
        let r = p.execute(&mut t, &mut self.ctx, &[]);
        match &r {
            Ok(_) => t.commit().unwrap(),
            Err(_) => t.abort(),
        }
        r
    }

    fn ok(&mut self, text: &str) -> Outcome {
        self.run(text)
            .unwrap_or_else(|e| panic!("{text}: {e} ({})", e.sqlcode()))
    }

    fn rows(&mut self, text: &str) -> Vec<String> {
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
                        .collect::<Vec<_>>()
                        .join("|")
                })
                .collect(),
            o => panic!("{text}: {o:?}"),
        }
    }

    fn code(&mut self, text: &str) -> (i32, String) {
        match self.run(text) {
            Err(e) => (e.sqlcode(), e.sqlstate().to_string()),
            Ok(o) => panic!("{text} succeeded: {o:?}"),
        }
    }
}

fn c(code: i32, state: &str) -> (i32, String) {
    (code, state.to_string())
}

impl Db {
    /// The keys of the table's own record format, by field name.
    fn keys(&mut self, table: &str) -> Vec<String> {
        let mut t = self.store.begin().unwrap();
        let qsys = self.ctx.qsys;
        let lib = ops::find_library(&mut t, qsys, Name::parse("IT").unwrap()).unwrap();
        let l = store::obj::library::Library::load(&mut t, lib.id).unwrap();
        let id = l
            .lookup(&mut t, types::FILE, Name::parse(table).unwrap())
            .unwrap()
            .unwrap();
        let d = db::file::describe(&mut t, id).unwrap();
        let m = db::Member::open_by(&mut t, id, qsname::MemberSpec::First).unwrap();
        assert_eq!(
            usize::from(m.attr().key_len),
            usize::from(d.formats[0].key_len)
        );
        t.abort();
        d.formats[0]
            .format
            .keys
            .iter()
            .map(|k| k.name.to_string())
            .collect()
    }

    /// The tables and views in `IT` starting with `prefix`, then the indexes.
    fn files(&mut self, prefix: &str) -> Vec<String> {
        let mut out = self.rows(&format!(
            "SELECT TABLE_NAME, TABLE_TYPE FROM QSYS2.SYSTABLES WHERE TABLE_SCHEMA = 'IT' AND TABLE_NAME LIKE '{prefix}%' ORDER BY 1"
        ));
        out.extend(self.rows(&format!(
            "SELECT INDEX_NAME, 'I' FROM QSYS2.SYSINDEXES WHERE INDEX_SCHEMA = 'IT' AND INDEX_NAME LIKE '{prefix}%' ORDER BY 1"
        )));
        out
    }

    fn columns(&mut self, prefix: &str) -> Vec<String> {
        self.rows(&format!(
            "SELECT TABLE_NAME, COLUMN_NAME, LENGTH, NUMERIC_SCALE FROM QSYS2.SYSCOLUMNS WHERE TABLE_SCHEMA = 'IT' AND TABLE_NAME LIKE '{prefix}%' ORDER BY TABLE_NAME, ORDINAL_POSITION"
        ))
    }
}

#[test]
fn dependents_follow_the_table() {
    let mut db = Db::new();
    db.ok("CREATE TABLE IT.ALTD (ID INTEGER NOT NULL, NAME CHAR(10), AMT DECIMAL(7, 2), CODE CHAR(2))");
    db.ok("INSERT INTO IT.ALTD VALUES (1, 'ONE', 1.5, 'A'), (2, 'TWO', 2.5, 'B'), (3, 'THREE', 3.5, 'A')");
    db.ok("CREATE UNIQUE INDEX IT.ALTDX1 ON IT.ALTD (ID)");
    db.ok("CREATE INDEX IT.ALTDX2 ON IT.ALTD (CODE, NAME)");
    db.ok("CREATE INDEX IT.ALTDX3 ON IT.ALTD (NAME) WHERE CODE = 'A'");
    db.ok("CREATE VIEW IT.ALTDV1 AS SELECT ID, NAME FROM IT.ALTD WHERE CODE = 'A'");
    db.ok("CREATE VIEW IT.ALTDV2 AS SELECT * FROM IT.ALTD");
    db.ok("CREATE TABLE IT.ALTDO (ID INTEGER, NOTE CHAR(5))");
    db.ok("INSERT INTO IT.ALTDO VALUES (1, 'n1'), (3, 'n3')");
    db.ok("CREATE VIEW IT.ALTDV3 AS SELECT D.ID, D.AMT, O.NOTE FROM IT.ALTD D JOIN IT.ALTDO O ON D.ID = O.ID");
    db.ok("CREATE VIEW IT.ALTDV4 AS SELECT ID, NAME FROM IT.ALTDV2");

    // A column added: the views keep their columns, the rows stay.
    db.ok("ALTER TABLE IT.ALTD ADD COLUMN EXTRA CHAR(3) DEFAULT 'X'");
    assert_eq!(
        db.rows("SELECT * FROM IT.ALTDV2 ORDER BY ID"),
        ["1|ONE|1.50|A", "2|TWO|2.50|B", "3|THREE|3.50|A"]
    );
    assert_eq!(
        db.rows("SELECT ID, EXTRA FROM IT.ALTD WHERE ID = 2"),
        ["2|X"]
    );

    // Types changed: every view's column follows (the primary, probe a1).
    db.ok("ALTER TABLE IT.ALTD ALTER COLUMN NAME SET DATA TYPE CHAR(20)");
    db.ok("ALTER TABLE IT.ALTD ALTER COLUMN AMT SET DATA TYPE DECIMAL(9, 3)");
    assert_eq!(
        db.columns("ALTDV"),
        [
            "ALTDV1|ID|4|0",
            "ALTDV1|NAME|20|-",
            "ALTDV2|ID|4|0",
            "ALTDV2|NAME|20|-",
            "ALTDV2|AMT|9|3",
            "ALTDV2|CODE|2|-",
            "ALTDV3|ID|4|0",
            "ALTDV3|AMT|9|3",
            "ALTDV3|NOTE|5|-",
            "ALTDV4|ID|4|0",
            "ALTDV4|NAME|20|-",
        ]
    );
    db.ok(
        "INSERT INTO IT.ALTD (ID, NAME, AMT, CODE) VALUES (4, 'A NAME LONGER THAN X', 4.125, 'A')",
    );
    // Through every dependent.
    assert_eq!(
        db.rows("SELECT ID, NAME FROM IT.ALTDV1 ORDER BY NAME"),
        ["4|A NAME LONGER THAN X", "1|ONE", "3|THREE"]
    );
    assert_eq!(
        db.rows("SELECT NAME FROM IT.ALTDV4 WHERE ID = 4"),
        ["A NAME LONGER THAN X"]
    );
    assert_eq!(
        db.rows("SELECT ID, AMT, NOTE FROM IT.ALTDV3 ORDER BY ID"),
        ["1|1.500|n1", "3|3.500|n3"]
    );
    assert_eq!(
        db.rows("SELECT ID FROM IT.ALTD WHERE CODE = 'A' AND NAME = 'THREE'"),
        ["3"]
    );
    // The unique index still holds.
    assert_eq!(
        db.code("INSERT INTO IT.ALTD (ID, NAME) VALUES (1, 'DUP')"),
        c(-803, "23505")
    );
    db.ok("ALTER TABLE IT.ALTD ALTER COLUMN ID SET DATA TYPE BIGINT");
    assert_eq!(
        db.code("INSERT INTO IT.ALTD (ID, NAME) VALUES (2, 'DUP')"),
        c(-803, "23505")
    );

    // DROP COLUMN RESTRICT: refused while anything uses the column.
    assert_eq!(
        db.code("ALTER TABLE IT.ALTD DROP COLUMN AMT RESTRICT"),
        c(-478, "42893")
    );
    assert_eq!(
        db.code("ALTER TABLE IT.ALTD DROP COLUMN CODE RESTRICT"),
        c(-478, "42893")
    );
    db.ok("ALTER TABLE IT.ALTD DROP COLUMN EXTRA RESTRICT");
    assert_eq!(
        db.files("ALTD"),
        [
            "ALTD|T", "ALTDO|T", "ALTDV1|V", "ALTDV2|V", "ALTDV3|V", "ALTDV4|V", "ALTDX1|I",
            "ALTDX2|I", "ALTDX3|I",
        ]
    );
    // CASCADE, the default: the index keyed on it, the sparse index and
    // the views that read it go (the view over a view with them); the
    // join view and the unique index stay.
    db.ok("ALTER TABLE IT.ALTD DROP COLUMN CODE");
    assert_eq!(
        db.files("ALTD"),
        ["ALTD|T", "ALTDO|T", "ALTDV3|V", "ALTDX1|I"]
    );
    db.ok("ALTER TABLE IT.ALTD DROP COLUMN AMT CASCADE");
    assert_eq!(db.files("ALTD"), ["ALTD|T", "ALTDO|T", "ALTDX1|I"]);
    assert_eq!(
        db.rows("SELECT * FROM IT.ALTD ORDER BY ID"),
        ["1|ONE", "2|TWO", "3|THREE", "4|A NAME LONGER THAN X"]
    );
    assert_eq!(
        db.code("INSERT INTO IT.ALTD (ID, NAME) VALUES (3, 'DUP')"),
        c(-803, "23505")
    );
    db.ok("DROP TABLE IT.ALTDO");
    db.ok("DROP TABLE IT.ALTD");
}

#[test]
fn a_failed_alter_changes_nothing() {
    let mut db = Db::new();
    db.ok("CREATE TABLE IT.ALTF (ID INTEGER NOT NULL, NAME CHAR(10))");
    db.ok("INSERT INTO IT.ALTF VALUES (1, 'ABC'), (2, 'ABD')");
    db.ok("CREATE UNIQUE INDEX IT.ALTFX ON IT.ALTF (NAME)");
    db.ok("CREATE VIEW IT.ALTFV AS SELECT ID, NAME FROM IT.ALTF");
    // Shorter, the unique index would repeat a key.
    assert_eq!(
        db.run("ALTER TABLE IT.ALTF ALTER COLUMN NAME SET DATA TYPE CHAR(2)")
            .unwrap_err()
            .sqlcode(),
        -603
    );
    assert_eq!(
        db.columns("ALTF"),
        [
            "ALTF|ID|4|0",
            "ALTF|NAME|10|-",
            "ALTFV|ID|4|0",
            "ALTFV|NAME|10|-"
        ]
    );
    assert_eq!(
        db.rows("SELECT NAME FROM IT.ALTFV ORDER BY ID"),
        ["ABC", "ABD"]
    );
    assert_eq!(
        db.code("INSERT INTO IT.ALTF VALUES (3, 'ABC')"),
        c(-803, "23505")
    );
    // RESTRICT refused after a constraint the statement dropped: that too stays.
    db.ok("ALTER TABLE IT.ALTF ADD CONSTRAINT ALTF_ID UNIQUE (ID)");
    assert_eq!(
        db.code("ALTER TABLE IT.ALTF DROP CONSTRAINT ALTF_ID DROP COLUMN NAME RESTRICT"),
        c(-478, "42893")
    );
    assert_eq!(
        db.code("INSERT INTO IT.ALTF VALUES (1, 'XYZ')"),
        c(-803, "23505")
    );
}

#[test]
fn the_primary_key_is_the_path() {
    let mut db = Db::new();
    db.ok(
        "CREATE TABLE IT.ALTK (A INTEGER NOT NULL, B CHAR(5), C INTEGER NOT NULL, PRIMARY KEY (A))",
    );
    db.ok("INSERT INTO IT.ALTK VALUES (2, 'two', 20), (1, 'one', 10)");
    assert_eq!(db.keys("ALTK"), ["A"]);
    // A column before the key dropped: the key follows it.
    db.ok("ALTER TABLE IT.ALTK DROP COLUMN B");
    assert_eq!(db.keys("ALTK"), ["A"]);
    db.ok("ALTER TABLE IT.ALTK DROP PRIMARY KEY");
    assert!(db.keys("ALTK").is_empty());
    assert_eq!(
        db.rows("SELECT A, C FROM IT.ALTK ORDER BY A"),
        ["1|10", "2|20"]
    );
    db.ok("ALTER TABLE IT.ALTK ADD CONSTRAINT ALTK_PK PRIMARY KEY (C)");
    assert_eq!(db.keys("ALTK"), ["C"]);
    assert_eq!(
        db.code("INSERT INTO IT.ALTK VALUES (3, 10)"),
        c(-803, "23505")
    );
    db.ok("ALTER TABLE IT.ALTK DROP CONSTRAINT ALTK_PK");
    // The primary key's constraint dropped by name leaves the path too.
    assert!(db.keys("ALTK").is_empty());
}

#[test]
fn distinct_type_columns() {
    let mut db = Db::new();
    db.ok("CREATE TYPE IT.MONEY AS DECIMAL(9,2)");
    db.ok("CREATE TABLE IT.ALTU (ID INTEGER, D DECIMAL(9,2))");
    db.ok("INSERT INTO IT.ALTU VALUES (1, 1)");
    db.ok("ALTER TABLE IT.ALTU ADD COLUMN AMT IT.MONEY");
    db.ok("UPDATE IT.ALTU SET AMT = IT.MONEY(12.50)");
    assert_eq!(
        db.code("SELECT ID FROM IT.ALTU WHERE AMT > 5"),
        c(-401, "42818")
    );
    assert_eq!(
        db.rows("SELECT ID FROM IT.ALTU WHERE AMT > IT.MONEY(5)"),
        ["1"]
    );
    assert_eq!(db.code("DROP TYPE IT.MONEY"), c(-478, "42893"));
    db.ok("ALTER TABLE IT.ALTU ALTER COLUMN D SET DATA TYPE IT.MONEY");
    assert_eq!(
        db.code("SELECT ID FROM IT.ALTU WHERE D > 5"),
        c(-401, "42818")
    );
    db.ok("ALTER TABLE IT.ALTU DROP COLUMN AMT");
    db.ok("ALTER TABLE IT.ALTU ALTER COLUMN D SET DATA TYPE DECIMAL(9, 2)");
    assert_eq!(db.rows("SELECT ID FROM IT.ALTU WHERE D > 0"), ["1"]);
    db.ok("DROP TYPE IT.MONEY");
}
