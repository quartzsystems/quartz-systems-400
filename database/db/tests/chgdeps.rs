// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `CHGPF SRCFILE` of a file with logical files over it: they follow
//! the new format, or the change is refused and nothing moves.

#![allow(clippy::too_many_lines)]

mod common;

use common::{customer_def, file_kw, fld, key, lf, name, open_new, rec, record, sel};
use db::chg::chgpf_srcfile;
use db::file::{self, CreateFileOpts};
use db::{DbError, Member};
use dds::{FileRef, MapRefs, PfDefinition};
use qsname::MemberSpec;
use store::obj::{JobHandle, ObjectId};
use store::txn::Txn;

const JOB: JobHandle = JobHandle(1);

fn make_lf(
    t: &mut Txn<'_>,
    lib: ObjectId,
    cust: ObjectId,
    file: &str,
    lines: &[String],
) -> ObjectId {
    let mut refs = MapRefs::default();
    refs.insert_pf("QSTEST", "CUST", &customer_def());
    file::create_lf(
        t,
        lib,
        name(file),
        &lf(lines, &refs),
        &mut |fr: &FileRef| {
            if fr.file == name("CUST") {
                Ok(cust)
            } else {
                Err(DbError::Definition {
                    what: fr.to_string(),
                })
            }
        },
        &CreateFileOpts::default(),
    )
    .unwrap()
}

/// The keys of a logical member's path, as text.
fn keys_of(t: &mut Txn<'_>, lf: ObjectId, len: usize) -> Vec<String> {
    let m = Member::open_by(t, lf, MemberSpec::First).unwrap();
    m.keys(
        t,
        std::ops::Bound::Unbounded,
        std::ops::Bound::Unbounded,
        50,
    )
    .unwrap()
    .iter()
    .map(|k| ccsid::decode_trimmed(&k.key[..len]))
    .collect()
}

/// The customer format with `NAME` changed by `f`.
fn with_name(f: impl Fn(&mut dds::FieldDef)) -> PfDefinition {
    let mut d = customer_def();
    f(&mut d.format.fields[1]);
    d.format.lay_out();
    d
}

#[test]
#[allow(clippy::many_single_char_names)]
fn logical_files_follow() {
    let (_d, mut store, lib) = open_new();
    let mut t = store.begin().unwrap();
    let cust = file::create_pf(
        &mut t,
        lib,
        name("CUST"),
        &customer_def(),
        &CreateFileOpts::default(),
    )
    .unwrap();
    {
        let mut m = Member::open_by(&mut t, cust, MemberSpec::First).unwrap();
        for (n, w) in [(1, "Ann"), (2, "Bea"), (3, "Cy"), (4, "Cal")] {
            m.write_new(&mut t, &record(n, w), &[0]).unwrap();
        }
        m.delete(&mut t, 2).unwrap();
    }
    // Its own fields, a key and select/omit.
    let own = make_lf(
        &mut t,
        lib,
        cust,
        "CUSOWN",
        &[
            rec("OWNREC", "PFILE(CUST)"),
            fld("CUSNO", "", "", "", ""),
            fld("NAME", "", "", "", ""),
            key("NAME", ""),
            sel("CUSNO", "COMP(GT 1)"),
        ],
    );
    // The physical format itself, unique by name.
    let uniq = make_lf(
        &mut t,
        lib,
        cust,
        "CUSUNQ",
        &[
            file_kw("UNIQUE"),
            rec("CUSREC", "PFILE(CUST)"),
            key("NAME", ""),
        ],
    );
    t.commit().unwrap();

    // NAME longer: the shared format follows, the own field stays.
    let mut t = store.begin().unwrap();
    chgpf_srcfile(
        &mut t,
        JOB,
        cust,
        &with_name(|f| {
            f.length = 40;
            f.byte_len = 40;
        }),
    )
    .unwrap();
    let o = file::describe(&mut t, own).unwrap();
    assert_eq!(
        o.formats[0].format.field(&name("NAME")).unwrap().1.length,
        30
    );
    let u = file::describe(&mut t, uniq).unwrap();
    assert_eq!(
        u.formats[0].format.field(&name("NAME")).unwrap().1.length,
        40
    );
    assert_eq!(u.formats[0].format.fields.len(), 5);
    assert_eq!(keys_of(&mut t, own, 30), ["Cal", "Cy"]);
    assert_eq!(keys_of(&mut t, uniq, 40), ["Ann", "Cal", "Cy"]);
    // Records read through the logical files.
    let m = Member::open_by(&mut t, own, MemberSpec::First).unwrap();
    let first = m
        .keys(
            &mut t,
            std::ops::Bound::Unbounded,
            std::ops::Bound::Unbounded,
            1,
        )
        .unwrap();
    let row = m.read_entry(&mut t, &first[0]).unwrap().unwrap();
    assert_eq!(row.record.len(), 34);
    assert_eq!(ccsid::decode_trimmed(&row.record[4..]), "Cal");
    t.commit().unwrap();

    // The unique path still refuses a repeated name.
    let mut t = store.begin().unwrap();
    let mut m = Member::open_by(&mut t, cust, MemberSpec::First).unwrap();
    let rec40 = |n: i64, who: &str| {
        let mut r = record(n, who);
        // NAME is 40 now: ten more blanks after it.
        r.splice(34..34, [0x40u8; 10]);
        r
    };
    let e = m.write_new(&mut t, &rec40(9, "Ann"), &[0]).unwrap_err();
    assert!(matches!(e, DbError::DuplicateKey { .. }), "{e}");
    t.abort();

    // NAME numeric: the own field cannot take it.
    let mut t = store.begin().unwrap();
    let e = chgpf_srcfile(
        &mut t,
        JOB,
        cust,
        &with_name(|f| {
            f.data_type = dds::DataType::Packed;
            f.length = 9;
            f.byte_len = 5;
        }),
    )
    .unwrap_err();
    assert!(
        matches!(e, DbError::DependentUses { ref dependent, what: "changes", .. } if dependent == "CUSOWN"),
        "{e}"
    );
    t.abort();

    // NAME so short two names repeat: the unique path refuses it, and
    // with the transaction undone everything is as it was.
    let mut t = store.begin().unwrap();
    let e = chgpf_srcfile(
        &mut t,
        JOB,
        cust,
        &with_name(|f| {
            f.length = 1;
            f.byte_len = 1;
        }),
    )
    .unwrap_err();
    assert!(matches!(e, DbError::DuplicateKeys { .. }), "{e}");
    t.abort();
    let mut t = store.begin().unwrap();
    let d = file::describe(&mut t, cust).unwrap();
    assert_eq!(d.formats[0].format.fields[1].length, 40);
    assert_eq!(keys_of(&mut t, uniq, 40), ["Ann", "Cal", "Cy"]);
    assert_eq!(keys_of(&mut t, own, 30), ["Cal", "Cy"]);

    // A field nothing uses goes; one the select/omit tests cannot.
    let mut nonote = with_name(|f| {
        f.length = 40;
        f.byte_len = 40;
    });
    nonote.format.fields.pop();
    nonote.format.lay_out();
    chgpf_srcfile(&mut t, JOB, cust, &nonote).unwrap();
    let u = file::describe(&mut t, uniq).unwrap();
    assert_eq!(u.formats[0].format.fields.len(), 4);
    assert_eq!(keys_of(&mut t, uniq, 40), ["Ann", "Cal", "Cy"]);
    let mut nocusno = nonote.clone();
    nocusno.format.fields.remove(0);
    nocusno.format.keys.clear();
    nocusno.format.lay_out();
    let e = chgpf_srcfile(&mut t, JOB, cust, &nocusno).unwrap_err();
    assert!(
        matches!(e, DbError::DependentUses { ref field, what: "drops", .. } if field == "CUSNO"),
        "{e}"
    );
    assert!(t.store().locks().holders(cust).is_empty());
    assert!(t.store().locks().holders(own).is_empty());
    t.commit().unwrap();
}

#[test]
fn keys_change_in_place() {
    let (_d, mut store, lib) = open_new();
    let mut t = store.begin().unwrap();
    let cust = file::create_pf(
        &mut t,
        lib,
        name("CUST"),
        &customer_def(),
        &CreateFileOpts::default(),
    )
    .unwrap();
    let mut m = Member::open_by(&mut t, cust, MemberSpec::First).unwrap();
    for (n, w) in [(1, "Zed"), (2, "Amy")] {
        m.write_new(&mut t, &record(n, w), &[0]).unwrap();
    }
    let before = m.id();
    // Keyed by NAME, the records where they were.
    let mut by_name = customer_def();
    by_name.unique = None;
    by_name.format.keys[0].name = name("NAME");
    by_name.format.keys[0].field = 1;
    chgpf_srcfile(&mut t, JOB, cust, &by_name).unwrap();
    let m = Member::open_by(&mut t, cust, MemberSpec::First).unwrap();
    assert_eq!(m.id(), before);
    assert_eq!(m.attr().key_len, 30);
    let keys: Vec<String> = m
        .keys(
            &mut t,
            std::ops::Bound::Unbounded,
            std::ops::Bound::Unbounded,
            9,
        )
        .unwrap()
        .iter()
        .map(|k| ccsid::decode_trimmed(&k.key))
        .collect();
    assert_eq!(keys, ["Amy", "Zed"]);
    // No keys at all: arrival sequence.
    let mut arrival = by_name.clone();
    arrival.format.keys.clear();
    chgpf_srcfile(&mut t, JOB, cust, &arrival).unwrap();
    let m = Member::open_by(&mut t, cust, MemberSpec::First).unwrap();
    assert_eq!((m.id(), m.attr().key_len), (before, 0));
    assert!(m.path().is_none());
    // Unique again over repeated keys: refused.
    let mut m = Member::open_by(&mut t, cust, MemberSpec::First).unwrap();
    m.write_new(&mut t, &record(1, "Dup"), &[0]).unwrap();
    let e = chgpf_srcfile(&mut t, JOB, cust, &customer_def()).unwrap_err();
    assert!(matches!(e, DbError::DuplicateKeys { .. }), "{e}");
    t.abort();
}
