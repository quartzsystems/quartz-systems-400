// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The logical files over a physical file whose record format changes
//! (`CHGPF SRCFILE`, SQL's `ALTER TABLE`). Each is kept, as IBM keeps
//! them: its formats are re-derived over the new format by field name,
//! and once the members were rebuilt its members name the new ones and
//! their paths are built again. One that uses a field the change drops,
//! or changes past what its own field can take, cannot follow.
//!
//! How a logical format follows (the primary's behaviour,
//! `tools/conformance/sql/oracle/probes/alter/`):
//! - one that shares the physical format (an SQL index; a DDS format of
//!   the physical format's name and fields) takes the new format whole,
//!   added fields too; it uses only its key and select/omit fields;
//! - an SQL view's fields take their columns' new types;
//! - a DDS format with fields of its own keeps them as they are.

use dds::{DataType, FieldDef, FieldSource, RecordFormat};
use qsname::Name;
use store::obj::ObjectId;
use store::txn::Txn;

use crate::error::{DbError, Result};
use crate::file::{self, FileDesc, Maint};
use crate::format::FormatDef;
use crate::lf::LogicalDef;
use crate::member::{self, Core, Member};
use crate::sqlinf::{self, Kind};

/// A dependent logical file with its formats over the new format.
#[derive(Clone, Debug)]
pub struct Plan {
    /// The logical file.
    pub file: ObjectId,
    /// Its formats, in order, over the new physical format.
    pub formats: Vec<FormatDef>,
}

/// A dependent logical file that cannot follow the change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Uses {
    /// The logical file.
    pub file: ObjectId,
    /// The physical file's field it uses.
    pub field: Name,
    /// The change drops the field (else changes it).
    pub dropped: bool,
}

/// How a logical format takes the physical format's fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// The physical format itself.
    Shared,
    /// An SQL view: its columns follow theirs.
    View,
    /// DDS fields of its own.
    Own,
}

/// Every dependent logical file of `pf` re-derived over `new`, and those
/// that cannot be.
pub fn plan(
    txn: &mut Txn<'_>,
    pf: &FileDesc,
    old: &FormatDef,
    new: &FormatDef,
) -> Result<(Vec<Plan>, Vec<Uses>)> {
    let mut files: Vec<ObjectId> = pf.dependents.iter().map(|d| d.lf_file).collect();
    files.sort();
    files.dedup();
    let mut plans = Vec::with_capacity(files.len());
    let mut uses = Vec::new();
    for lf in files {
        let desc = file::describe(txn, lf)?;
        let kind = sqlinf::load(txn, lf)?.map(|i| i.kind);
        let mut formats = Vec::with_capacity(desc.formats.len());
        let mut broken = None;
        for fd in &desc.formats {
            match rederive(fd, pf.id, kind, old, new)? {
                Ok(f) => formats.push(f),
                Err((field, dropped)) => {
                    broken = Some(Uses {
                        file: lf,
                        field,
                        dropped,
                    });
                    break;
                }
            }
        }
        match broken {
            Some(u) => uses.push(u),
            None => plans.push(Plan { file: lf, formats }),
        }
    }
    Ok((plans, uses))
}

/// The dependents of file `file` that format `new` would leave behind:
/// what `ALTER TABLE` drops with `CASCADE` and refuses with `RESTRICT`.
pub fn dependents_using(txn: &mut Txn<'_>, file: ObjectId, new: &FormatDef) -> Result<Vec<Uses>> {
    let desc = file::describe(txn, file)?;
    let old = desc.formats.first().ok_or_else(|| DbError::Corrupt {
        what: format!("file {} has no record format", desc.name()),
    })?;
    Ok(plan(txn, &desc, old, new)?.1)
}

/// The refusal for the first dependent that cannot follow.
pub fn refusal(txn: &mut Txn<'_>, pf: &FileDesc, u: &Uses) -> DbError {
    let dependent = store::obj::ops::read_header(txn, u.file)
        .map_or_else(|_| u.file.to_string(), |(_, h)| h.name.to_string());
    DbError::DependentUses {
        file: pf.name().to_string(),
        dependent,
        field: u.field.to_string(),
        what: if u.dropped { "drops" } else { "changes" },
    }
}

/// A broken format: the physical field and whether it was dropped.
type Broken = (Name, bool);

fn rederive(
    fd: &FormatDef,
    pf: ObjectId,
    kind: Option<Kind>,
    old: &FormatDef,
    new: &FormatDef,
) -> Result<std::result::Result<FormatDef, Broken>> {
    let Some(log) = fd.logical.as_ref() else {
        return Ok(Ok(fd.clone()));
    };
    let mine: Vec<usize> = log
        .based_on
        .iter()
        .enumerate()
        .filter(|(_, b)| b.0 == pf)
        .map(|(i, _)| i)
        .collect();
    if mine.is_empty() {
        return Ok(Ok(fd.clone()));
    }
    let single = log.based_on.len() == 1 && !log.join;
    let shape = match kind {
        _ if !single => Shape::Own,
        Some(Kind::Index) => Shape::Shared,
        Some(Kind::View) => Shape::View,
        _ if shares(fd, log, old) => Shape::Shared,
        _ => Shape::Own,
    };
    let mut log = log.clone();
    for &i in &mine {
        log.based_on[i].1 = new.format.name;
    }
    let made = match shape {
        Shape::Shared => shared(fd, &mut log, new),
        Shape::View | Shape::Own => own(fd, &log, &mine, old, new, shape == Shape::View),
    };
    let rf = match made {
        Ok(rf) => rf,
        Err(b) => return Ok(Err(b)),
    };
    // A join's fields of the changed file must still be there.
    for j in &log.joins {
        for (a, b) in &j.fields {
            for (file, name) in [(j.from, a), (j.to, b)] {
                if mine.contains(&usize::from(file)) && new.format.field(name).is_none() {
                    return Ok(Err((*name, true)));
                }
            }
        }
    }
    let mut out = FormatDef::new(rf, fd.unique, fd.dup_order)?;
    out.logical = Some(log);
    Ok(Ok(out))
}

/// Whether a DDS format is the physical format itself: its name and its
/// fields, each the physical field of its name.
fn shares(fd: &FormatDef, log: &LogicalDef, old: &FormatDef) -> bool {
    fd.format.name == old.format.name
        && fd.format.fields.len() == old.format.fields.len()
        && fd
            .format
            .fields
            .iter()
            .zip(&old.format.fields)
            .zip(&log.sources)
            .all(|((l, p), s)| {
                l.name == p.name
                    && matches!(s, FieldSource::Base { file: 0, field } if *field == p.name)
            })
}

/// The physical format, under the logical format's name, keys and
/// select/omit rules.
fn shared(
    fd: &FormatDef,
    log: &mut LogicalDef,
    new: &FormatDef,
) -> std::result::Result<RecordFormat, Broken> {
    let mut rf = new.format.clone();
    rf.name = fd.format.name;
    rf.text.clone_from(&fd.format.text);
    rf.from.clone_from(&fd.format.from);
    rf.keys = fd
        .format
        .keys
        .iter()
        .map(|k| {
            let (i, _) = new.format.field(&k.name).ok_or((k.name, true))?;
            Ok(dds::KeyField {
                field: i,
                ..k.clone()
            })
        })
        .collect::<std::result::Result<_, Broken>>()?;
    for g in &log.select_omit {
        for c in &g.conditions {
            if new.format.field(&c.field).is_none() {
                return Err((c.field, true));
            }
        }
    }
    log.sources = rf
        .fields
        .iter()
        .map(|f| FieldSource::Base {
            file: 0,
            field: f.name,
        })
        .collect();
    Ok(rf)
}

/// The logical format's own fields over the new physical fields: an SQL
/// view's take their columns' new types, a DDS format's stay.
fn own(
    fd: &FormatDef,
    log: &LogicalDef,
    mine: &[usize],
    old: &FormatDef,
    new: &FormatDef,
    view: bool,
) -> std::result::Result<RecordFormat, Broken> {
    let mut rf = fd.format.clone();
    let field = |name: &Name| new.format.field(name).map(|(_, f)| f).ok_or((*name, true));
    let changed = |name: &Name| -> bool {
        match (old.format.field(name), new.format.field(name)) {
            (Some((_, a)), Some((_, b))) => !same_type(a, b),
            _ => false,
        }
    };
    for (f, s) in rf.fields.iter_mut().zip(&log.sources) {
        match s {
            FieldSource::Base { file, field: name } if mine.contains(file) => {
                let p = field(name)?;
                if view {
                    let mut g = p.clone();
                    g.name = f.name;
                    g.alias.clone_from(&f.alias);
                    g.text.clone_from(&f.text);
                    g.colhdg.clone_from(&f.colhdg);
                    g.usage = f.usage;
                    g.line = f.line;
                    *f = g;
                } else {
                    if changed(name) && class(p.data_type) != class(f.data_type) {
                        return Err((*name, false));
                    }
                    // Null capability is the physical field's.
                    f.allow_null = p.allow_null;
                }
            }
            FieldSource::Concat { file, fields } if mine.contains(file) => {
                for n in fields {
                    field(n)?;
                    if changed(n) {
                        return Err((*n, false));
                    }
                }
            }
            FieldSource::Substring {
                file,
                field: name,
                start,
                length,
            } if mine.contains(file) => {
                let p = field(name)?;
                if changed(name) && (!p.data_type.is_character() || start + length - 1 > p.length) {
                    return Err((*name, false));
                }
            }
            _ => {}
        }
    }
    rf.lay_out();
    Ok(rf)
}

/// Whether two fields hold the same values the same way.
fn same_type(a: &FieldDef, b: &FieldDef) -> bool {
    a.data_type == b.data_type
        && a.length == b.length
        && a.decimals == b.decimals
        && a.varlen.is_some() == b.varlen.is_some()
        && a.allow_null == b.allow_null
        && a.ccsid == b.ccsid
        && a.int_range == b.int_range
}

/// A type's family: what a logical field can convert from.
fn class(t: DataType) -> u8 {
    if t.is_numeric() || t == DataType::DecFloat {
        0
    } else if t.is_character() {
        1
    } else if t.is_datetime() {
        2
    } else {
        3 + t.letter() as u8
    }
}

/// The plans applied once the physical members were rebuilt (`map`: each
/// old member and the one that replaced it): each logical file takes its
/// formats, its members name the new based-on members, and their paths
/// are built again (a `MAINT(*REBLD)` path when it is next opened).
pub fn apply(
    txn: &mut Txn<'_>,
    pf: ObjectId,
    plans: &[Plan],
    map: &[(ObjectId, ObjectId)],
) -> Result<()> {
    for p in plans {
        file::replace_formats(txn, p.file, &p.formats)?;
        let desc = file::describe(txn, p.file)?;
        for e in &desc.members {
            let core = Core::load(txn, e.object)?;
            let bases: Vec<ObjectId> = core
                .base_members(txn)?
                .into_iter()
                .map(|b| map.iter().find(|(o, _)| *o == b).map_or(b, |(_, n)| *n))
                .collect();
            member::relink(txn, e.object, &desc.formats, &bases)?;
        }
    }
    file::remap_dependents(txn, pf, map)?;
    for p in plans {
        let desc = file::describe(txn, p.file)?;
        if desc.attr.maint == Maint::Rebld {
            continue;
        }
        for e in &desc.members {
            let mut m = Member::open(txn, &desc, e)?;
            m.ensure_path(txn, &mut |_, _| {})?;
        }
    }
    Ok(())
}
