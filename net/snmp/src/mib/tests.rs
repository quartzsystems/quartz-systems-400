// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The tree over a small module and a remote subtree.

use std::sync::Mutex;

use super::host::{MemHost, Snapshot};
use super::*;
use crate::oid::Oid;
use crate::value::{Value, VarBind};

const G: &[u32] = &[1, 3, 6, 1, 9, 1];
const E: &[u32] = &[1, 3, 6, 1, 9, 2, 1];

static OBJS: &[Obj] = &[
    Obj::ro("tDescr", G, 1, Syntax::OctetString),
    Obj::rw("tContact", G, 2, Syntax::OctetString, Write::Text(8)),
    Obj::rw("tSerial", G, 3, Syntax::Integer, Write::TestAndIncr),
    Obj::absent("tGone", G, 4, Syntax::Integer),
    Obj::ro("tLive", G, 5, Syntax::Counter32),
    Obj::index("tIndex", E, 1, Syntax::Integer),
    Obj::ro("tName", E, 2, Syntax::OctetString),
    Obj::ro("tCount", E, 3, Syntax::Counter64),
];

struct T;

impl Module for T {
    fn name(&self) -> &'static str {
        "TEST-MIB"
    }
    fn objects(&self) -> &'static [Obj] {
        OBJS
    }
    fn fill(&self, _: &Snapshot, out: &mut Instances) {
        out.scalar(G, 1, Value::text("descr"));
        out.scalar(G, 2, Value::text("me"));
        out.scalar(G, 3, Value::Integer(5));
        out.live(G, 5, 1);
        for i in [3u32, 1, 2] {
            let idx = [i];
            let mut r = out.row(E, &idx);
            r.col(2, Value::text("row"));
            if i != 2 {
                r.col(3, Value::Counter64(u64::from(i)));
            }
        }
    }
    fn live(&self, key: u32) -> Value {
        Value::Counter32(key * 100)
    }
}

struct Far;

impl Remote for Far {
    fn get(&self, oid: &Oid) -> Result<Value, RemoteError> {
        Ok(if oid.arcs() == [1, 3, 6, 1, 9, 3, 1, 0] {
            Value::Integer(9)
        } else {
            Value::NoSuchObject
        })
    }
    fn next(&self, oid: &Oid) -> Result<Option<VarBind>, RemoteError> {
        let only = Oid::from_slice(&[1, 3, 6, 1, 9, 3, 1, 0]);
        Ok((*oid < only).then(|| VarBind::new(only, Value::Integer(9))))
    }
}

fn tree() -> Tree {
    let mut t = Tree::new();
    t.add(Box::new(T)).unwrap();
    t.add_remote(Oid::from_slice(&[1, 3, 6, 1, 9, 3]), Box::new(Far))
        .unwrap();
    t.refresh(&MemHost::default());
    t
}

fn o(s: &str) -> Oid {
    s.parse().unwrap()
}

#[test]
fn get_answers_and_exceptions() {
    let t = tree();
    assert_eq!(t.get(&o("1.3.6.1.9.1.1.0")), Ok(Value::text("descr")));
    assert_eq!(t.get(&o("1.3.6.1.9.1.1.1")), Ok(Value::NoSuchInstance));
    assert_eq!(t.get(&o("1.3.6.1.9.1.4.0")), Ok(Value::NoSuchObject));
    assert_eq!(t.get(&o("1.3.6.1.9.1.9.0")), Ok(Value::NoSuchObject));
    assert_eq!(t.get(&o("1.3.6.1.9.2.1.1.1")), Ok(Value::NoSuchObject));
    assert_eq!(t.get(&o("1.3.6.1.9.2.1.3.2")), Ok(Value::NoSuchInstance));
    assert_eq!(t.get(&o("1.3.6.1.9.1.5.0")), Ok(Value::Counter32(100)));
    assert_eq!(t.get(&o("1.3.6.1.9.3.1.0")), Ok(Value::Integer(9)));
}

#[test]
fn next_walks_in_order_across_columns_and_remotes() {
    let t = tree();
    let mut at = o("1.3.6.1");
    let mut seen = Vec::new();
    loop {
        let vb = t.next(&at).unwrap();
        if vb.value == Value::EndOfMibView {
            assert_eq!(vb.oid, at);
            break;
        }
        assert!(vb.oid > at);
        seen.push(vb.oid.to_string());
        at = vb.oid;
    }
    assert_eq!(
        seen,
        [
            "1.3.6.1.9.1.1.0",
            "1.3.6.1.9.1.2.0",
            "1.3.6.1.9.1.3.0",
            "1.3.6.1.9.1.5.0",
            "1.3.6.1.9.2.1.2.1",
            "1.3.6.1.9.2.1.2.2",
            "1.3.6.1.9.2.1.2.3",
            "1.3.6.1.9.2.1.3.1",
            "1.3.6.1.9.2.1.3.3",
            "1.3.6.1.9.3.1.0",
        ]
    );
    let v1 = t
        .next_where(&o("1.3.6.1.9.2.1.2.3"), |vb| {
            !matches!(vb.value, Value::Counter64(_))
        })
        .unwrap();
    assert_eq!(v1.oid, o("1.3.6.1.9.3.1.0"));
}

#[derive(Default)]
struct Sink {
    seen: Mutex<Vec<(String, Value)>>,
    fail: bool,
}

impl SetSink for Sink {
    fn commit(&mut self, changes: &[Change<'_>]) -> Result<(), SetError> {
        if self.fail {
            return Err(SetError {
                status: ErrorStatus::CommitFailed,
                index: 0,
            });
        }
        let mut s = self.seen.lock().unwrap();
        for c in changes {
            s.push((c.name.to_string(), c.value.clone()));
        }
        Ok(())
    }
}

#[test]
fn set_checks_then_commits() {
    let mut t = tree();
    let vb = |s: &str, v| VarBind::new(o(s), v);
    let err = |binds: &[VarBind]| t.set_check(binds).unwrap_err();
    let status = |e: SetError| (e.status, e.index);
    assert_eq!(
        status(err(&[vb("1.3.6.1.9.1.1.0", Value::text("x"))])),
        (ErrorStatus::NotWritable, 0)
    );
    assert_eq!(
        status(err(&[
            vb("1.3.6.1.9.1.2.0", Value::text("ok")),
            vb("1.3.6.1.9.1.2.0", Value::Integer(1))
        ])),
        (ErrorStatus::WrongType, 1)
    );
    assert_eq!(
        status(err(&[vb("1.3.6.1.9.1.2.0", Value::text("too long text"))])),
        (ErrorStatus::WrongLength, 0)
    );
    assert_eq!(
        status(err(&[vb("1.3.6.1.9.1.2.0", Value::text("a\u{7}"))])),
        (ErrorStatus::WrongValue, 0)
    );
    assert_eq!(
        status(err(&[vb("1.3.6.1.9.1.2.1", Value::text("a"))])),
        (ErrorStatus::NoCreation, 0)
    );
    assert_eq!(
        status(err(&[vb("1.3.6.1.9.1.3.0", Value::Integer(4))])),
        (ErrorStatus::InconsistentValue, 0)
    );
    assert_eq!(
        status(err(&[vb("1.3.6.1.9.3.1.0", Value::Integer(4))])),
        (ErrorStatus::NotWritable, 0)
    );
    assert_eq!(
        status(err(&[vb("1.3.6.1.9.2.1.1.1", Value::Integer(4))])),
        (ErrorStatus::NotWritable, 0)
    );
    assert_eq!(
        status(err(&[vb("1.3.6.1.9.1.4.0", Value::Integer(4))])),
        (ErrorStatus::NotWritable, 0)
    );

    let mut bad = Sink {
        fail: true,
        ..Sink::default()
    };
    let ok = [
        vb("1.3.6.1.9.1.2.0", Value::text("you")),
        vb("1.3.6.1.9.1.3.0", Value::Integer(5)),
    ];
    assert_eq!(
        t.set(&ok, &mut bad).unwrap_err().status,
        ErrorStatus::CommitFailed
    );
    assert_eq!(t.get(&o("1.3.6.1.9.1.2.0")), Ok(Value::text("me")));
    let mut good = Sink::default();
    t.set(&ok, &mut good).unwrap();
    assert_eq!(t.get(&o("1.3.6.1.9.1.2.0")), Ok(Value::text("you")));
    assert_eq!(good.seen.lock().unwrap()[0].0, "tContact");
}

#[test]
fn overlaps_are_refused() {
    let mut t = tree();
    assert!(matches!(t.add(Box::new(T)), Err(TreeError::Duplicate(_))));
    assert!(matches!(
        t.add_remote(o("1.3.6.1.9.3.1"), Box::new(Far)),
        Err(TreeError::Overlap(_))
    ));
    assert!(matches!(
        t.add_remote(o("1.3.6.1.9.1"), Box::new(Far)),
        Err(TreeError::Overlap(_))
    ));
    assert!(t.remove_remote(&o("1.3.6.1.9.3")));
    assert_eq!(t.get(&o("1.3.6.1.9.3.1.0")), Ok(Value::NoSuchObject));
}
