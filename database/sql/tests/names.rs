// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SQL0204's values for an object in a schema that does not exist, as
//! pub400 gives them (`tools/conformance/sql/oracle/probes/names/n1.out`):
//! a reference names the object in its schema, a `CREATE` the schema in
//! `QSYS`.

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
        Self { store, ctx }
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
}

/// The SQLCODE and SQL0204's values of a statement that fails.
fn values(db: &mut Db, text: &str) -> (i32, Vec<String>) {
    match db.run(text) {
        Err(e) => (e.sqlcode(), sql::run::values(&e)),
        Ok(o) => panic!("{text} succeeded: {o:?}"),
    }
}

#[test]
fn sql0204_names_what_pub400_names() {
    let mut db = Db::new();
    db.run("SET SCHEMA QSTEST").unwrap();
    let object = [
        ("SELECT * FROM NOSUCHSCH.X", "X"),
        ("DROP TABLE NOSUCHSCH.X", "X"),
        ("INSERT INTO NOSUCHSCH.X VALUES (1)", "X"),
        ("UPDATE NOSUCHSCH.X SET A = 1", "X"),
        ("DELETE FROM NOSUCHSCH.X", "X"),
        ("DROP VIEW NOSUCHSCH.X", "X"),
        ("DROP INDEX NOSUCHSCH.X", "X"),
        ("ALTER TABLE NOSUCHSCH.X ADD COLUMN B INT", "X"),
        ("COMMENT ON TABLE NOSUCHSCH.X IS 'x'", "X"),
        ("LABEL ON TABLE NOSUCHSCH.X IS 'x'", "X"),
        ("DROP PROCEDURE NOSUCHSCH.P", "P"),
        ("DROP FUNCTION NOSUCHSCH.F", "F"),
        ("CALL NOSUCHSCH.P()", "P"),
        ("VALUES NOSUCHSCH.F(1)", "F"),
        ("DROP SEQUENCE NOSUCHSCH.S", "S"),
        ("VALUES NEXT VALUE FOR NOSUCHSCH.S", "S"),
        ("GRANT SELECT ON NOSUCHSCH.X TO PUBLIC", "X"),
    ];
    let mut wrong = Vec::new();
    for (text, name) in object {
        let got = values(&mut db, text);
        if got != (-204, vec![name.to_string(), "NOSUCHSCH".to_string()]) {
            wrong.push(format!("{text}: {got:?}"));
        }
    }
    for text in [
        "CREATE TABLE NOSUCHSCH.X (A INT)",
        "CREATE VIEW NOSUCHSCH.V AS SELECT 1 AS A FROM SYSIBM.SYSDUMMY1",
    ] {
        let got = values(&mut db, text);
        if got != (-204, vec!["NOSUCHSCH".to_string(), "QSYS".to_string()]) {
            wrong.push(format!("{text}: {got:?}"));
        }
    }
    for text in ["SELECT * FROM QSTEST.NOSUCHTAB", "SELECT * FROM NOSUCHTAB"] {
        let got = values(&mut db, text);
        if got != (-204, vec!["NOSUCHTAB".to_string(), "QSTEST".to_string()]) {
            wrong.push(format!("{text}: {got:?}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{}",
        wrong.join(
            "
"
        )
    );
}
