// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Transition tables: the rows a statement changed, as an SQL trigger's
//! `REFERENCING OLD TABLE` and `NEW TABLE` read them. Each is a physical
//! file in the job's `QTEMP` with the subject's format, named from the
//! trigger's program ([`file_name`]), filled before the program is
//! called; the trigger's statements read it by that name (its body is
//! compiled so).

use qsname::{MemberSpec, Name};
use store::obj::library::Library;
use store::obj::{JobHandle, ObjectId, types};
use store::txn::Txn;

use super::buffer;
use super::fire::Call;
use super::model::Event;
use crate::error::Result;
use crate::file::{self, CreateFileOpts};
use crate::format::FormatDef;
use crate::odp::{Odp, OpenOpts, SharedLocks, Usage};

/// A trigger's transition tables: their files' names in `QTEMP`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tables {
    /// `OLD TABLE`.
    pub old: Option<Name>,
    /// `NEW TABLE`.
    pub new: Option<Name>,
}

/// The file in `QTEMP` of the `OLD TABLE` (or `NEW TABLE`, `new`) of the
/// trigger whose program is `program`: `QT`, seven characters of a hash
/// of the program's library and name, and `O` or `N`.
#[must_use]
pub fn file_name(program: (Name, Name), new: bool) -> Name {
    const DIGITS: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    // FNV-1a over both names: stable across releases.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in program.0.as_bytes().iter().chain(program.1.as_bytes()) {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let mut s = String::from("QT");
    for _ in 0..7 {
        s.push(char::from(DIGITS[usize::try_from(h % 36).expect("small")]));
        h /= 36;
    }
    s.push(if new { 'N' } else { 'O' });
    Name::parse(&s).expect("a valid name")
}

/// The format a transition table has: the subject's fields, keyless.
fn table_format(fmt: &FormatDef) -> Result<FormatDef> {
    let mut f = fmt.format.clone();
    f.keys.clear();
    FormatDef::new(f, None, None)
}

/// The file `name` in `qtemp`, made (or made again, when the subject's
/// format changed) with `fmt`'s fields.
///
/// # Errors
///
/// The file could not be made.
pub fn prepare(
    txn: &mut Txn<'_>,
    job: JobHandle,
    qtemp: ObjectId,
    name: Name,
    fmt: &FormatDef,
    now: u64,
) -> Result<ObjectId> {
    let want = table_format(fmt)?;
    if let Some(id) = Library::load(txn, qtemp)?.lookup(txn, types::FILE, name)? {
        let same = file::describe(txn, id).is_ok_and(|d| {
            d.formats
                .first()
                .is_some_and(|f| f.format.fields == want.format.fields)
        });
        if same {
            return Ok(id);
        }
        file::delete_file(txn, job, id)?;
    }
    let opts = CreateFileOpts {
        text: "Transition table".into(),
        now,
        ..CreateFileOpts::default()
    };
    file::create_pf_format(txn, qtemp, name, want, &opts)
}

/// Fill transition table `name` in `qtemp` with `rows` (records and
/// null maps in `fmt`'s layout), what it held before cleared.
///
/// # Errors
///
/// The file could not be made, cleared or written.
#[allow(clippy::too_many_arguments)] // the job, its QTEMP, the table and its rows
pub fn fill(
    txn: &mut Txn<'_>,
    job: JobHandle,
    locks: SharedLocks,
    qtemp: ObjectId,
    name: Name,
    fmt: &FormatDef,
    rows: &[(Vec<u8>, Vec<u8>)],
    now: u64,
) -> Result<()> {
    let id = prepare(txn, job, qtemp, name, fmt, now)?;
    crate::util::clrpfm(txn, job, id, MemberSpec::First)?;
    if rows.is_empty() {
        return Ok(());
    }
    let opts = OpenOpts {
        usage: Usage::OUTPUT,
        keyed: false,
        ..OpenOpts::input(job)
    };
    let mut o = Odp::open(txn, locks, id, opts)?;
    let r = rows
        .iter()
        .try_for_each(|(rec, nulls)| o.write(txn, rec, nulls).map(|_| ()));
    o.close(txn);
    r
}

/// The records of `calls` (one trigger's, of one statement) for `OLD
/// TABLE` (`new` false: an update's or delete's old record) or `NEW TABLE`
/// (an insert's or update's new one), in the subject's format `fmt`.
#[must_use]
pub fn rows_of(fmt: &FormatDef, calls: &[&Call], new: bool) -> Vec<(Vec<u8>, Vec<u8>)> {
    let nulls = usize::from(fmt.null_map_len);
    calls
        .iter()
        .filter(|c| !c.empty)
        .filter(|c| match c.event {
            Event::Insert => new,
            Event::Delete | Event::Read => !new,
            Event::Update => true,
        })
        .filter_map(|c| {
            if new {
                buffer::new_image(fmt, &c.buffer, nulls)
            } else {
                buffer::old_image(fmt, &c.buffer, nulls)
            }
        })
        .collect()
}

/// Fill `tables` from the records of `calls` (one trigger's, of one
/// statement): an update's or delete's old record goes to `OLD TABLE`, an
/// insert's or update's new one to `NEW TABLE`. `fmt` is the subject's.
///
/// # Errors
///
/// A table could not be made, cleared or written.
#[allow(clippy::too_many_arguments)] // the job, its QTEMP, the tables and the calls
pub fn fill_from_calls(
    txn: &mut Txn<'_>,
    job: JobHandle,
    locks: &SharedLocks,
    qtemp: ObjectId,
    tables: &Tables,
    fmt: &FormatDef,
    calls: &[&Call],
    now: u64,
) -> Result<()> {
    for (name, new) in [(tables.old, false), (tables.new, true)] {
        if let Some(n) = name {
            fill(
                txn,
                job,
                locks.clone(),
                qtemp,
                n,
                fmt,
                &rows_of(fmt, calls, new),
                now,
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_stable_and_distinct() {
        let n = |s: &str| Name::parse(s).unwrap();
        let o = file_name((n("QSTEST"), n("TRS3")), false);
        assert_eq!(o, file_name((n("QSTEST"), n("TRS3")), false));
        assert_ne!(o, file_name((n("QSTEST"), n("TRS4")), false));
        let s = o.to_string();
        assert!(
            s.starts_with("QT") && s.ends_with('O') && s.len() == 10,
            "{s}"
        );
        assert!(
            file_name((n("QSTEST"), n("TRS3")), true)
                .to_string()
                .ends_with('N')
        );
    }

    #[test]
    fn rows_follow_the_event() {
        use crate::trg::buffer::{Header, build};
        use crate::trg::model::Time;
        let n = |s: &str| Name::parse(s).unwrap();
        let mut f = dds::RecordFormat::new(n("R"));
        f.fields = vec![dds::FieldDef::new(n("A"), dds::DataType::Char, 1, 0)];
        f.lay_out();
        let fmt = FormatDef::new(f, None, None).unwrap();
        let call = |event, old: Option<&'static [u8]>, new: Option<&'static [u8]>| {
            let h = Header {
                file: n("T"),
                library: n("L"),
                member: n("T"),
                event,
                time: Time::After,
                commit_level: 0,
                ccsid: 37,
                rrn: 1,
            };
            let img = |r: Option<&'static [u8]>| r.map(|r| (r, &[][..]));
            Call {
                trigger: "X".into(),
                program: (n("L"), n("X")),
                time: Time::After,
                event,
                alwrepchg: false,
                file: n("T"),
                library: n("L"),
                buffer: build(&h, &fmt, img(old), img(new)),
                deferred: true,
                order: 1,
                statement: true,
                empty: false,
                subject: ObjectId::NONE,
                tables: None,
            }
        };
        let calls = [
            call(Event::Update, Some(b"a"), Some(b"b")),
            call(Event::Delete, Some(b"c"), None),
            call(Event::Insert, None, Some(b"d")),
        ];
        let all: Vec<&Call> = calls.iter().collect();
        let recs =
            |new| -> Vec<Vec<u8>> { rows_of(&fmt, &all, new).into_iter().map(|r| r.0).collect() };
        assert_eq!(recs(false), [b"a".to_vec(), b"c".to_vec()]);
        assert_eq!(recs(true), [b"b".to_vec(), b"d".to_vec()]);
    }
}
