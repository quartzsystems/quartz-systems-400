// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A service asks its host with the store given back, even when the
//! statement taking turns has changed something: the host reads the
//! system through the same store (`QSYS2.NETSTAT_*` failed with SQL0443).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use blockdev::{BlockDev, MemBlockDev};
use qsname::Name;
use sql::SqlContext;
use sql::exec::catalog::services::host;
use store::obj::ops::{self, NameContext};
use store::obj::{CreateParams, JobHandle, ObjectId, types};
use store::txn::Txn;
use store::{FormatParams, Store, StoreConfig};

const NOW: u64 = 1_767_225_600;

/// A host that answers only when the store is free, as the service's.
struct Host(Rc<RefCell<Store>>);

impl host::SystemHost for Host {
    fn netstat(&self) -> Option<Result<host::Netstat, String>> {
        self.0
            .try_borrow_mut()
            .ok()
            .map(|_| Ok(host::Netstat::default()))
    }

    /// `FAIL` fails, as a command ending in an escape.
    fn command(&self, cmd: &str) -> Option<Result<(), (String, String)>> {
        self.0.try_borrow_mut().ok().map(|_| {
            if cmd.starts_with("FAIL") {
                Err(("CPF9898".into(), "it failed".into()))
            } else {
                Ok(())
            }
        })
    }
}

fn library(qsys: ObjectId, name: &str) -> CreateParams {
    CreateParams {
        library: qsys,
        name: Name::parse(name).unwrap(),
        type_code: types::LIB,
        attribute: String::new(),
        text: String::new(),
        owner: "QSECOFR".into(),
        system: "QS400".into(),
        now: NOW,
        by_system: false,
    }
}

fn store() -> (Rc<RefCell<Store>>, ObjectId) {
    let d = Arc::new(MemBlockDev::with_seed(32768, 41));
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
    ops::create(&mut t, &library(qsys, "QSYS2")).unwrap();
    t.commit().unwrap();
    (Rc::new(RefCell::new(store)), qsys)
}

fn netstat_info(txn: &mut Txn<'_>, ctx: &mut SqlContext) -> Result<usize, String> {
    let p = sql::prepare("SELECT * FROM QSYS2.NETSTAT_INFO", sql::Naming::Sql)
        .map_err(|e| e.to_string())?;
    let (ca, o) = p.run(txn, ctx, &[]);
    if ca.is_error() {
        return Err(ca.line());
    }
    match o {
        Some(sql::Outcome::Rows(rs)) => Ok(rs.rows.len()),
        o => Err(format!("{o:?}")),
    }
}

#[test]
fn a_statement_with_changes_gives_the_store_to_its_host() {
    let (cell, qsys) = store();
    let mut ctx = SqlContext::new(qsys, JobHandle(9), NameContext::default());
    ctx.now = Some(NOW);
    ctx.host = Some(Rc::new(Host(Rc::clone(&cell))));
    // It takes turns.
    ctx.yielder = Some(Rc::new(|| false));
    let mut txn = Txn::lent(Box::new(|| cell.borrow_mut())).unwrap();
    ops::create(&mut txn, &library(qsys, "CHANGED")).unwrap();
    assert!(!txn.is_clean());
    assert_eq!(netstat_info(&mut txn, &mut ctx), Ok(0));
    txn.commit().unwrap();
    // What it wrote stays.
    let mut t = cell.borrow_mut();
    let mut t = t.begin().unwrap();
    assert!(ops::find_library(&mut t, qsys, Name::parse("CHANGED").unwrap()).is_ok());
}

/// The scalar `QCMDEXC` reaches its host as the procedure does, with the
/// statement's transaction given back: 1 when the command ran, -1 when
/// it failed (it failed with SQL0443 either way).
#[test]
fn scalar_qcmdexc_gives_the_store_to_its_host() {
    let (cell, qsys) = store();
    let mut ctx = SqlContext::new(qsys, JobHandle(9), NameContext::default());
    ctx.now = Some(NOW);
    ctx.host = Some(Rc::new(Host(Rc::clone(&cell))));
    for (cmd, want) in [("DSPLIB QGPL", "1"), ("FAIL", "-1")] {
        let text = format!("SELECT QSYS2.QCMDEXC('{cmd}') FROM SYSIBM.SYSDUMMY1");
        let p = sql::prepare(&text, sql::Naming::Sql).unwrap();
        let mut txn = Txn::lent(Box::new(|| cell.borrow_mut())).unwrap();
        let (ca, o) = p.run(&mut txn, &mut ctx, &[]);
        assert!(!ca.is_error(), "{cmd}: {}", ca.line());
        let Some(sql::Outcome::Rows(rs)) = o else {
            panic!("{cmd}: {o:?}");
        };
        assert_eq!(rs.rows[0][0].to_string().trim(), want, "{cmd}");
        txn.commit().unwrap();
    }
}
