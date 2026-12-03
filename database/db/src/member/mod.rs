// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Members: `*MBR` objects owned by a file, their record slots, their
//! access paths and the logical members that depend on them. The
//! operations here are the raw record operations; the open data path
//! adds positioning, locks and journaling on top.

pub mod attr;
pub mod join;
pub mod lob;
pub mod rebuild;
pub mod slots;

pub use attr::MbrAttr;
pub use slots::Slot;

use std::ops::Bound;

use qsname::{MemberSpec, Name};
use store::PageNo;
use store::btree::{self, BTree};
use store::obj::header::TREE_ROOT_SLOTS;
use store::obj::ops::{self, CreateParams};
use store::obj::space::Space;
use store::obj::{JobHandle, ObjectId, types, watch};
use store::txn::Txn;

use crate::error::{DbError, Result};
use crate::file::{self, FileDesc, Maint, MemberEntry};
use crate::format::FormatDef;
use crate::lf;
use crate::path::load::Built;
use crate::path::{self, MULTI_FORMAT, Path, PathKey};

/// Bytes a space grows by when `SIZE` gives no increment.
const DEFAULT_GROWTH_BYTES: u64 = 16 * 4064;

/// Free-slot tree: RRNs of deleted slots, no values.
type FreeTree = BTree<u64, ()>;

/// Progress of a rebuild: records done, records in all.
pub type Progress<'a> = &'a mut dyn FnMut(u64, u64);

/// The stored part of a member: header page, attributes, tree roots.
#[derive(Clone, Debug)]
pub struct Core {
    /// The `*MBR` object.
    pub id: ObjectId,
    /// Its header page.
    pub page: PageNo,
    /// The attributes.
    pub attr: MbrAttr,
    /// Header tree roots: slot 0 the access path, slot 1 the free slots.
    pub roots: [Option<PageNo>; TREE_ROOT_SLOTS],
    /// The member's name.
    pub name: Name,
}

impl Core {
    /// Load a member's stored part.
    pub fn load(txn: &mut Txn<'_>, id: ObjectId) -> Result<Self> {
        let (page, h) = ops::read_header(txn, id)?;
        if h.id.type_code != types::MBR {
            return Err(DbError::Corrupt {
                what: format!("{} is not a member", h.name),
            });
        }
        let a = ops::read_attr(txn, page)?;
        Ok(Self {
            id,
            page,
            attr: MbrAttr::decode(&a[..attr::ATTR_LEN])?,
            roots: h.tree_roots,
            name: h.name,
        })
    }

    fn save(&self, txn: &mut Txn<'_>) -> Result<()> {
        ops::write_attr(txn, self.page, 0, &self.attr.encode())?;
        Ok(())
    }

    fn set_root(&mut self, txn: &mut Txn<'_>, slot: usize, root: Option<PageNo>) -> Result<()> {
        if self.roots[slot] != root {
            ops::set_tree_root(txn, self.page, slot, root)?;
            self.roots[slot] = root;
        }
        Ok(())
    }

    /// The based-on members of a logical member, in format order.
    pub fn base_members(&self, txn: &mut Txn<'_>) -> Result<Vec<ObjectId>> {
        let a = ops::read_attr(txn, self.page)?;
        Ok((0..usize::from(self.attr.base_count))
            .map(|i| {
                ObjectId::from_bytes(&a[attr::ATTR_LEN + i * 16..attr::ATTR_LEN + i * 16 + 16])
            })
            .collect())
    }

    /// The access path, when the member has one.
    #[must_use]
    pub fn path(&self) -> Option<Path> {
        (self.attr.key_len > 0).then(|| Path {
            owner: self.id,
            key_len: usize::from(self.attr.key_len),
            multi: self.attr.format == MULTI_FORMAT,
            root: self.roots[attr::PATH_ROOT],
        })
    }

    fn store_path(&mut self, txn: &mut Txn<'_>, p: &Path, entries: u64) -> Result<()> {
        self.set_root(txn, attr::PATH_ROOT, p.root)?;
        self.attr.path_entries = entries;
        self.save(txn)
    }

    /// Bytes of null map per record.
    #[must_use]
    pub fn null_map_len(&self) -> usize {
        usize::from(self.attr.null_map_len)
    }

    /// Bytes of record data per slot.
    #[must_use]
    pub fn record_len(&self) -> usize {
        usize::try_from(self.attr.slot_len).expect("fits") - 1 - self.null_map_len()
    }

    /// The slot at `rrn`: `None` past the end or never written.
    pub fn read_slot(&self, txn: &mut Txn<'_>, rrn: u64) -> Result<Option<Slot>> {
        if rrn == 0 || rrn > self.attr.slots {
            return Ok(None);
        }
        let (space, _) = Space::load(txn, self.id)?;
        let bytes = space.read(
            txn,
            slots::offset(rrn, self.attr.slot_len),
            usize::try_from(self.attr.slot_len).expect("fits"),
        )?;
        let record_len = self.record_len();
        Ok(match bytes[0] {
            slots::STATUS_EMPTY => None,
            status => Some(Slot {
                rrn,
                record: bytes[1..=record_len].to_vec(),
                null_map: bytes[1 + record_len..].to_vec(),
                deleted: status == slots::STATUS_DELETED,
            }),
        })
    }

    /// Mark the path invalid until a rebuild.
    pub fn invalidate(&mut self, txn: &mut Txn<'_>) -> Result<()> {
        if !self.attr.path_invalid {
            self.attr.path_invalid = true;
            self.save(txn)?;
        }
        Ok(())
    }
}

/// A logical member whose path a physical member maintains.
#[derive(Clone, Debug)]
pub struct Dependent {
    /// The logical member.
    pub core: Core,
    /// Its file.
    pub lf: FileDesc,
    /// Formats of the logical file based on this physical member.
    pub formats: Vec<usize>,
}

/// A based-on member of a logical member, with the format it holds.
#[derive(Clone, Debug)]
pub struct Base {
    /// The physical member.
    pub member: ObjectId,
    /// Its record format.
    pub format: FormatDef,
}

/// A member opened with its file: the physical records and access path,
/// or the logical view over its based-on members.
#[derive(Clone, Debug)]
pub struct Member {
    /// The stored part.
    pub core: Core,
    /// The owning file.
    pub file: FileDesc,
    /// Logical member: based-on member per format.
    pub bases: Vec<Base>,
    /// Physical member: logical members depending on it.
    pub dependents: Vec<Dependent>,
    /// Who changes it, for the journal.
    pub jrn: crate::journal::JrnCtx,
    /// Physical member: the file's constraints.
    pub csts: Option<std::sync::Arc<crate::cst::Active>>,
    /// Physical member: the file's enabled triggers.
    pub trgs: Option<std::sync::Arc<crate::trg::Active>>,
    /// Logical member: a based-on file has read triggers.
    pub base_read_triggers: bool,
    /// Physical member: the identity column's full attributes, when SQL
    /// keeps them (`COLUMN` entry).
    pub identity: Option<crate::sqlinf::seq::SeqAttrs>,
    /// Its cache block's end (`SqlColumn.block_end`).
    pub identity_block: Option<i128>,
    /// Physical member: its system-time columns and versioning.
    pub temporal: Option<std::sync::Arc<crate::temporal::Temporal>>,
}

/// What a new physical member takes from its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemberParams {
    /// Index of the format the member holds.
    pub format_index: u16,
    /// Most records, 0 for no limit.
    pub max_records: u64,
    /// `SIZE` increment in records, 0 for the default growth.
    pub increment: u32,
    /// `REUSEDLT(*YES)`.
    pub reuse_deleted: bool,
}

fn new_attr(format: &FormatDef, file: ObjectId, mp: MemberParams) -> MbrAttr {
    let slot_len = format.slot_len();
    let increment_slots = if mp.increment > 0 {
        u64::from(mp.increment)
    } else {
        (DEFAULT_GROWTH_BYTES / u64::from(slot_len)).max(1)
    };
    MbrAttr {
        path_invalid: false,
        reuse_deleted: mp.reuse_deleted,
        slot_len,
        record_count: 0,
        deleted_count: 0,
        slots: 0,
        max_records: mp.max_records,
        increment_slots,
        path_entries: 0,
        key_len: format.key_len,
        format: mp.format_index,
        null_map_len: format.null_map_len,
        base_count: 0,
        file,
        last_save: 0,
        last_restore: 0,
        identity_next: identity_start(format),
        rebuild: ObjectId::NONE,
    }
}

/// Where the format's identity column starts, 0 without one.
fn identity_start(format: &FormatDef) -> i64 {
    format
        .format
        .fields
        .iter()
        .find_map(|f| f.identity.as_ref().map(|i| i.start))
        .unwrap_or(0)
}

fn create_object(
    txn: &mut Txn<'_>,
    file: ObjectId,
    params: &CreateParams,
) -> Result<(ObjectId, PageNo)> {
    let params = CreateParams {
        type_code: types::MBR,
        ..params.clone()
    };
    let id = ops::create_owned(txn, &params, file)?;
    let (page, _) = ops::read_header(txn, id)?;
    Ok((id, page))
}

/// Create a physical member of `file` for `format`, owned by the file.
pub fn create(
    txn: &mut Txn<'_>,
    file: ObjectId,
    format: &FormatDef,
    mp: MemberParams,
    params: &CreateParams,
) -> Result<ObjectId> {
    let (id, page) = create_object(txn, file, params)?;
    let attr = new_attr(format, file, mp);
    ops::write_attr(txn, page, 0, &attr.encode())?;
    Ok(id)
}

/// Create a logical member over `bases`, one per format of the file.
pub fn create_logical(
    txn: &mut Txn<'_>,
    file: ObjectId,
    formats: &[FormatDef],
    bases: &[ObjectId],
    params: &CreateParams,
) -> Result<ObjectId> {
    let (id, page) = create_object(txn, file, params)?;
    let first = formats.first().ok_or_else(|| DbError::Corrupt {
        what: "logical file without formats".into(),
    })?;
    let mut attr = new_attr(
        first,
        file,
        MemberParams {
            format_index: if formats.len() > 1 { MULTI_FORMAT } else { 0 },
            max_records: 0,
            increment: 0,
            reuse_deleted: false,
        },
    );
    attr.key_len = formats.iter().map(|f| f.key_len).max().unwrap_or(0);
    attr.base_count = u16::try_from(bases.len()).expect("few");
    ops::write_attr(txn, page, 0, &attr.encode())?;
    let mut list = Vec::with_capacity(bases.len() * 16);
    for b in bases {
        list.extend_from_slice(&b.to_bytes());
    }
    ops::write_attr(txn, page, attr::ATTR_LEN, &list)?;
    Ok(id)
}

/// The member takes a new record format (`CHGPF SRCFILE`): its slot,
/// key and null map sizes follow. The member must be empty.
pub fn reformat(txn: &mut Txn<'_>, member: ObjectId, format: &FormatDef) -> Result<()> {
    let mut core = Core::load(txn, member)?;
    if core.attr.slots != 0 {
        return Err(DbError::Definition {
            what: format!("member {} holds records; clear it first", core.name),
        });
    }
    core.attr.slot_len = format.slot_len();
    core.attr.key_len = format.key_len;
    core.attr.null_map_len = format.null_map_len;
    core.attr.path_entries = 0;
    core.attr.path_invalid = false;
    // A counter already running keeps counting; a new identity column
    // starts where it says.
    if core.attr.identity_next == 0 {
        core.attr.identity_next = identity_start(format);
    }
    core.save(txn)
}

/// A physical member whose format's keys changed in place (the records
/// stay): the old path freed, the new key size kept, the path left
/// invalid until the caller rebuilds it.
pub fn rekey(txn: &mut Txn<'_>, member: ObjectId, format: &FormatDef) -> Result<()> {
    let mut core = Core::load(txn, member)?;
    core.free_path(txn)?;
    core.attr.key_len = format.key_len;
    core.attr.path_invalid = true;
    core.save(txn)
}

/// A logical member over rebuilt based-on members (`bases`, one per
/// format) and re-derived `formats`: the old path freed, its sizes
/// taken from the formats, the path left invalid until the caller
/// rebuilds it.
pub fn relink(
    txn: &mut Txn<'_>,
    member: ObjectId,
    formats: &[FormatDef],
    bases: &[ObjectId],
) -> Result<()> {
    let mut core = Core::load(txn, member)?;
    core.free_path(txn)?;
    let first = formats.first().ok_or_else(|| DbError::Corrupt {
        what: "logical file without formats".into(),
    })?;
    core.attr.slot_len = first.slot_len();
    core.attr.null_map_len = first.null_map_len;
    core.attr.key_len = formats.iter().map(|f| f.key_len).max().unwrap_or(0);
    core.attr.base_count = u16::try_from(bases.len()).expect("few");
    core.attr.path_invalid = true;
    core.save(txn)?;
    let mut list = Vec::with_capacity(bases.len() * 16);
    for b in bases {
        list.extend_from_slice(&b.to_bytes());
    }
    ops::write_attr(txn, core.page, attr::ATTR_LEN, &list)?;
    Ok(())
}

impl Core {
    /// Free the access path's tree, whatever its key size.
    fn free_path(&mut self, txn: &mut Txn<'_>) -> Result<()> {
        if let Some(mut p) = self.path() {
            p.free(txn)?;
            self.set_root(txn, attr::PATH_ROOT, None)?;
        }
        self.attr.path_entries = 0;
        Ok(())
    }
}

/// Delete a member object with everything it holds.
pub fn destroy(txn: &mut Txn<'_>, job: JobHandle, id: ObjectId) -> Result<()> {
    // An unfinished rebuild's member goes with it.
    rebuild::abandon(txn, job, id)?;
    ops::delete(txn, job, id)?;
    Ok(())
}

/// The format of a based-on file a logical format names.
fn base_format(txn: &mut Txn<'_>, file: ObjectId, name: Name) -> Result<FormatDef> {
    let desc = file::describe(txn, file)?;
    desc.formats
        .iter()
        .find(|f| f.format.name == name)
        .or_else(|| desc.formats.first())
        .cloned()
        .ok_or_else(|| DbError::Corrupt {
            what: format!("based-on file {} has no format {name}", desc.name()),
        })
}

impl Member {
    /// Open a member of `file`. A `MAINT(*DLY)` path found invalid is
    /// rebuilt here.
    pub fn open(txn: &mut Txn<'_>, file: &FileDesc, entry: &MemberEntry) -> Result<Self> {
        let core = Core::load(txn, entry.object)?;
        let mut m = Self {
            core,
            file: file.clone(),
            bases: Vec::new(),
            dependents: Vec::new(),
            jrn: crate::journal::JrnCtx::default(),
            csts: None,
            trgs: None,
            base_read_triggers: false,
            identity: None,
            identity_block: None,
            temporal: None,
        };
        if file.attr.kind == file::FileKind::Logical {
            let members = m.core.base_members(txn)?;
            for (fi, member) in members.into_iter().enumerate() {
                let log = m.logical(fi)?;
                let (base_file, name) =
                    log.based_on
                        .first()
                        .copied()
                        .ok_or_else(|| DbError::Corrupt {
                            what: format!("format {fi} of {} has no based-on file", file.name()),
                        })?;
                let format = base_format(txn, base_file, name)?;
                let bdesc = file::describe(txn, base_file)?;
                if crate::trg::Active::load(txn, &bdesc)?
                    .is_some_and(|a| a.any(crate::trg::Event::Read))
                {
                    m.base_read_triggers = true;
                }
                m.bases.push(Base { member, format });
            }
        } else {
            m.load_dependents(txn)?;
            m.csts = crate::cst::Active::load(txn, file)?;
            m.trgs = crate::trg::Active::load(txn, file)?;
            if !file.header.sql.is_none()
                && let Some(info) = crate::sqlinf::load(txn, file.id)?
            {
                let cols = info
                    .all(crate::sqlinf::tag::COLUMN)
                    .map(crate::sqlinf::seq::SqlColumn::decode)
                    .collect::<Result<Vec<_>>>()?;
                if let Some((a, be)) = cols.into_iter().find_map(|c| match c.kind {
                    crate::sqlinf::seq::ColumnKind::Identity(a) => Some((a, c.block_end)),
                    _ => None,
                }) {
                    m.identity = Some(a);
                    m.identity_block = be;
                }
                let fmt = m.format().clone();
                m.temporal = crate::temporal::Temporal::load(&info, &fmt)?.map(std::sync::Arc::new);
            }
        }
        if m.core.attr.path_invalid && m.file.attr.maint == Maint::Dly {
            m.rebuild_path(txn, &mut |_, _| {})?;
        }
        Ok(m)
    }

    /// Open the member a `MBR` parameter names.
    /// Read the member again after a pause (others may have changed
    /// what it holds); its journal context stays.
    pub fn reopen(&mut self, txn: &mut Txn<'_>) -> Result<()> {
        let entry = MemberEntry {
            name: self.core.name,
            srctype: None,
            object: self.core.id,
        };
        let jrn = self.jrn;
        *self = Self::open(txn, &self.file, &entry)?;
        self.jrn = jrn;
        Ok(())
    }

    /// Open member `spec` of `file`.
    pub fn open_by(txn: &mut Txn<'_>, file: ObjectId, spec: MemberSpec) -> Result<Self> {
        let desc = file::describe(txn, file)?;
        let entry = *desc.member(spec).ok_or_else(|| DbError::MemberNotFound {
            file: desc.name().to_string(),
            member: spec.to_string(),
        })?;
        Self::open(txn, &desc, &entry)
    }

    fn load_dependents(&mut self, txn: &mut Txn<'_>) -> Result<()> {
        let mine: Vec<_> = self
            .file
            .dependents
            .iter()
            .filter(|d| d.base_member == self.core.id)
            .copied()
            .collect();
        for d in mine {
            if self.dependents.iter().any(|x| x.core.id == d.lf_member) {
                continue;
            }
            let lf = file::describe(txn, d.lf_file)?;
            let core = Core::load(txn, d.lf_member)?;
            let formats: Vec<usize> = core
                .base_members(txn)?
                .iter()
                .enumerate()
                .filter(|(_, b)| **b == self.core.id)
                .map(|(fi, _)| fi)
                .collect();
            self.dependents.push(Dependent { core, lf, formats });
        }
        Ok(())
    }

    /// The member's object.
    #[must_use]
    pub fn id(&self) -> ObjectId {
        self.core.id
    }

    /// The attributes.
    #[must_use]
    pub fn attr(&self) -> &MbrAttr {
        &self.core.attr
    }

    /// The member's name.
    #[must_use]
    pub fn name(&self) -> Name {
        self.core.name
    }

    /// Whether this is a logical member.
    #[must_use]
    pub fn is_logical(&self) -> bool {
        self.file.attr.kind == file::FileKind::Logical
    }

    /// Whether the path has more than one format.
    #[must_use]
    pub fn is_multi_format(&self) -> bool {
        self.core.attr.format == MULTI_FORMAT
    }

    /// The format of a single-format member.
    #[must_use]
    pub fn format(&self) -> &FormatDef {
        let i = usize::from(self.core.attr.format);
        &self.file.formats[if self.is_multi_format() { 0 } else { i }]
    }

    /// Format `index` of the file.
    #[must_use]
    pub fn format_at(&self, index: usize) -> &FormatDef {
        &self.file.formats[index]
    }

    /// The based-on member behind format `fi` of a logical member, opened
    /// to be written through; it journals as this member's job does.
    pub fn open_base(&self, txn: &mut Txn<'_>, fi: usize) -> Result<Self> {
        let base = self.bases.get(fi).ok_or_else(|| DbError::Corrupt {
            what: format!("format {fi} has no based-on member"),
        })?;
        let (file, _) =
            self.logical(fi)?
                .based_on
                .first()
                .copied()
                .ok_or_else(|| DbError::Corrupt {
                    what: format!("format {fi} of {} has no based-on file", self.file.name()),
                })?;
        let desc = file::describe(txn, file)?;
        let entry = desc
            .members
            .iter()
            .find(|m| m.object == base.member)
            .copied()
            .ok_or_else(|| DbError::MemberNotFound {
                file: desc.name().to_string(),
                member: "*FIRST".into(),
            })?;
        let mut m = Self::open(txn, &desc, &entry)?;
        m.jrn = self.jrn;
        Ok(m)
    }

    /// What makes format `index` logical.
    pub fn logical(&self, index: usize) -> Result<&lf::LogicalDef> {
        self.file.formats[index]
            .logical
            .as_ref()
            .ok_or_else(|| DbError::Corrupt {
                what: format!("format {index} of {} is not logical", self.file.name()),
            })
    }

    fn physical_only(&self) -> Result<()> {
        if self.is_logical() {
            return Err(DbError::Definition {
                what: format!(
                    "records of logical file {} are written through its based-on file",
                    self.file.name()
                ),
            });
        }
        Ok(())
    }

    fn check(&self, record: &[u8], null_map: &[u8]) -> Result<()> {
        if record.len() != self.core.record_len() {
            return Err(DbError::RecordLength {
                want: self.core.record_len(),
                got: record.len(),
            });
        }
        if null_map.len() != self.core.null_map_len() {
            return Err(DbError::RecordLength {
                want: self.core.null_map_len(),
                got: null_map.len(),
            });
        }
        Ok(())
    }

    fn slot_bytes(&self, status: u8, record: &[u8], null_map: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(usize::try_from(self.core.attr.slot_len).expect("fits"));
        out.push(status);
        out.extend_from_slice(record);
        out.extend_from_slice(null_map);
        out
    }

    /// The next value of the format's identity column, taken; `None`
    /// when the format has no identity column.
    pub fn next_identity(&mut self, txn: &mut Txn<'_>) -> Result<Option<i64>> {
        let Some(id) = self
            .format()
            .format
            .fields
            .iter()
            .find_map(|f| f.identity.clone())
        else {
            return Ok(None);
        };
        let field = self
            .format()
            .format
            .fields
            .iter()
            .find(|f| f.identity.is_some())
            .expect("found above");
        let (lo, hi) = crate::sqlinf::seq::field_range(field);
        let attrs = self.identity.unwrap_or(crate::sqlinf::seq::SeqAttrs {
            start: i128::from(id.start),
            increment: i128::from(id.increment),
            min: if id.increment > 0 { 1 } else { lo },
            max: if id.increment > 0 { hi } else { -1 },
            cycle: id.cycle,
            cache: 20,
            order: false,
            always: id.always,
        });
        let mut v = i128::from(self.core.attr.identity_next);
        // A value a change that failed drew is not given again (IBM keeps
        // it used); a cycling column wraps, so it has no such floor.
        if !attrs.cycle
            && let Some(d) = txn.store().drawn(self.core.id)
            && (attrs.increment > 0 && d > v || attrs.increment < 0 && d < v)
        {
            v = d;
        }
        if !attrs.holds(v) {
            if !attrs.cycle {
                return Err(DbError::IdentityExhausted {
                    file: self.file.name().to_string(),
                });
            }
            v = if attrs.increment > 0 {
                attrs.min
            } else {
                attrs.max
            };
        }
        // Past the range, the next value is kept just outside it.
        if self.identity.is_some() {
            // The block of values IBM would cache, kept for an ALTER.
            let before = self.identity_block;
            let end = *self
                .identity_block
                .get_or_insert_with(|| attrs.block_end(v));
            if v == end {
                self.identity_block = None;
            }
            if self.identity_block != before {
                self.save_identity_block(txn)?;
            }
        }
        let next = attrs.after(v).unwrap_or(if attrs.increment > 0 {
            attrs.max.saturating_add(1)
        } else {
            attrs.min.saturating_sub(1)
        });
        let clamp = |x: i128| i64::try_from(x).unwrap_or(if x > 0 { i64::MAX } else { i64::MIN });
        self.core.attr.identity_next = clamp(next);
        self.core.save(txn)?;
        txn.store().set_drawn(self.core.id, Some(next));
        Ok(Some(clamp(v)))
    }

    fn save_identity_block(&self, txn: &mut Txn<'_>) -> Result<()> {
        let mut cols = crate::sqlinf::seq::columns(txn, self.file.id)?;
        for c in &mut cols {
            if matches!(c.kind, crate::sqlinf::seq::ColumnKind::Identity(_)) {
                c.block_end = self.identity_block;
            }
        }
        crate::sqlinf::seq::store_columns(txn, self.file.id, &cols, self.file.header.changed)
    }

    /// The slot at `rrn` of a physical member.
    pub fn read(&self, txn: &mut Txn<'_>, rrn: u64) -> Result<Option<Slot>> {
        self.physical_only()?;
        self.core.read_slot(txn, rrn)
    }

    /// Active records from `from` on, at most `max`, in RRN order.
    pub fn scan(&self, txn: &mut Txn<'_>, from: u64, max: usize) -> Result<Vec<Slot>> {
        self.physical_only()?;
        let mut out = Vec::new();
        let mut rrn = from.max(1);
        while rrn <= self.core.attr.slots && out.len() < max {
            if let Some(s) = self.core.read_slot(txn, rrn)?
                && !s.deleted
            {
                out.push(s);
            }
            rrn += 1;
        }
        Ok(out)
    }

    /// The RRN a new record takes: a reused slot or the next one.
    fn next_rrn(&mut self, txn: &mut Txn<'_>) -> Result<(u64, bool)> {
        if self.core.attr.reuse_deleted
            && let Some(root) = self.core.roots[attr::FREE_ROOT]
        {
            let mut tree: FreeTree = BTree::open(Some(root), self.core.id);
            let first = tree.entries(txn)?.next().transpose()?;
            if let Some((rrn, ())) = first {
                tree.delete(txn, &rrn)?;
                self.core.set_root(txn, attr::FREE_ROOT, tree.root())?;
                return Ok((rrn, true));
            }
        }
        let rrn = self.core.attr.slots + 1;
        if self.core.attr.max_records > 0 && rrn > self.core.attr.max_records {
            return Err(DbError::MemberFull {
                member: self.core.name.to_string(),
                records: self.core.attr.slots,
            });
        }
        Ok((rrn, false))
    }

    /// The bytes the record space grows to when `need` does not fit: the
    /// `SIZE` increment, or an eighth of the slots once that is more. A
    /// member whose records and key trees grow in turns starts a new
    /// extent at each growth, and an object holds at most
    /// `store::obj::space::MAX_EXTENTS`; growing by a share keeps the
    /// count near the logarithm of the size.
    fn grow_to(&self, need: u64) -> u64 {
        let a = &self.core.attr;
        let step = a.increment_slots.max(a.slots / 8);
        let mut slots = a.slots + step;
        if a.max_records > 0 {
            slots = slots.min(a.max_records);
        }
        (slots * u64::from(a.slot_len)).max(need)
    }

    /// Write a new record; returns its RRN.
    pub fn write_new(&mut self, txn: &mut Txn<'_>, record: &[u8], null_map: &[u8]) -> Result<u64> {
        self.physical_only()?;
        self.check(record, null_map)?;
        self.told_data(txn)?;
        let (rrn, reused) = self.next_rrn(txn)?;
        self.link(txn, rrn, record, null_map)?;
        let slot_len = u64::from(self.core.attr.slot_len);
        let need = rrn * slot_len;
        let (mut space, _) = Space::load(txn, self.core.id)?;
        if space.bytes() < need {
            space = Space::ensure(txn, self.core.id, self.grow_to(need), 0)?;
        }
        space.write(
            txn,
            slots::offset(rrn, self.core.attr.slot_len),
            &self.slot_bytes(slots::STATUS_ACTIVE, record, null_map),
        )?;
        if reused {
            self.core.attr.deleted_count -= 1;
        } else {
            self.core.attr.slots = rrn;
        }
        self.core.attr.record_count += 1;
        self.core.save(txn)?;
        crate::journal::record(txn, self, "PT", rrn, record, null_map)?;
        Ok(rrn)
    }

    /// Put a record at `rrn`: a deleted slot comes back, the slot after the
    /// last is added, a gap is filled with deleted slots. For the journal's
    /// apply and undo.
    pub fn write_at(
        &mut self,
        txn: &mut Txn<'_>,
        rrn: u64,
        record: &[u8],
        null_map: &[u8],
    ) -> Result<()> {
        self.physical_only()?;
        self.check(record, null_map)?;
        if rrn == 0 {
            return Err(DbError::RecordNotFound { rrn });
        }
        self.told_data(txn)?;
        let slot_len = self.core.attr.slot_len;
        if rrn <= self.core.attr.slots {
            match self.core.read_slot(txn, rrn)? {
                Some(s) if !s.deleted => {
                    return Err(DbError::Definition {
                        what: format!("record {rrn} of {} is active", self.core.name),
                    });
                }
                Some(_) => {
                    self.core.attr.deleted_count -= 1;
                    if self.core.attr.reuse_deleted
                        && let Some(root) = self.core.roots[attr::FREE_ROOT]
                    {
                        let mut tree: FreeTree = BTree::open(Some(root), self.core.id);
                        tree.delete(txn, &rrn)?;
                        self.core.set_root(txn, attr::FREE_ROOT, tree.root())?;
                    }
                }
                None => {}
            }
        } else {
            let need = rrn * u64::from(slot_len);
            let (mut space, _) = Space::load(txn, self.core.id)?;
            if space.bytes() < need {
                space = Space::ensure(txn, self.core.id, self.grow_to(need), 0)?;
            }
            for gap in self.core.attr.slots + 1..rrn {
                space.write(txn, slots::offset(gap, slot_len), &[slots::STATUS_DELETED])?;
                self.core.attr.deleted_count += 1;
                if self.core.attr.reuse_deleted {
                    let mut tree: FreeTree =
                        BTree::open(self.core.roots[attr::FREE_ROOT], self.core.id);
                    tree.insert(txn, gap, &())?;
                    self.core.set_root(txn, attr::FREE_ROOT, tree.root())?;
                }
            }
            self.core.attr.slots = rrn;
        }
        self.link(txn, rrn, record, null_map)?;
        let (space, _) = Space::load(txn, self.core.id)?;
        space.write(
            txn,
            slots::offset(rrn, slot_len),
            &self.slot_bytes(slots::STATUS_ACTIVE, record, null_map),
        )?;
        self.core.attr.record_count += 1;
        self.core.save(txn)?;
        crate::journal::record(txn, self, "PT", rrn, record, null_map)
    }

    /// Replace the record at `rrn`, which must be active.
    pub fn update(
        &mut self,
        txn: &mut Txn<'_>,
        rrn: u64,
        record: &[u8],
        null_map: &[u8],
    ) -> Result<()> {
        self.physical_only()?;
        self.check(record, null_map)?;
        let old = self.active(txn, rrn)?;
        self.told_data(txn)?;
        self.unlink(txn, rrn, &old.record, &old.null_map)?;
        self.link(txn, rrn, record, null_map)?;
        let (space, _) = Space::load(txn, self.core.id)?;
        space.write(
            txn,
            slots::offset(rrn, self.core.attr.slot_len),
            &self.slot_bytes(slots::STATUS_ACTIVE, record, null_map),
        )?;
        // Under commitment control the before image is kept whatever `IMAGES` says.
        if self.file.attr.jrn_both_images || self.jrn.commit_cycle != 0 {
            let before = if self.jrn.rollback { "BR" } else { "UB" };
            crate::journal::record(txn, self, before, rrn, &old.record, &old.null_map)?;
        }
        let after = if self.jrn.rollback { "UR" } else { "UP" };
        crate::journal::record(txn, self, after, rrn, record, null_map)
    }

    /// Delete the record at `rrn`, which must be active.
    pub fn delete(&mut self, txn: &mut Txn<'_>, rrn: u64) -> Result<()> {
        self.physical_only()?;
        let old = self.active(txn, rrn)?;
        self.told_data(txn)?;
        self.unlink(txn, rrn, &old.record, &old.null_map)?;
        let (space, _) = Space::load(txn, self.core.id)?;
        space.write(
            txn,
            slots::offset(rrn, self.core.attr.slot_len),
            &[slots::STATUS_DELETED],
        )?;
        self.core.attr.record_count -= 1;
        self.core.attr.deleted_count += 1;
        if self.core.attr.reuse_deleted {
            let mut tree: FreeTree = BTree::open(self.core.roots[attr::FREE_ROOT], self.core.id);
            tree.insert(txn, rrn, &())?;
            self.core.set_root(txn, attr::FREE_ROOT, tree.root())?;
        }
        self.core.save(txn)?;
        let kind = if self.jrn.rollback { "DR" } else { "DL" };
        crate::journal::record(txn, self, kind, rrn, &old.record, &old.null_map)
    }

    /// Its records are about to change: the store's watcher hears it
    /// (`store::obj::watch`; SMB leases and change notify).
    fn told_data(&self, txn: &mut Txn<'_>) -> Result<()> {
        watch::changed(txn, self.jrn.job, self.core.id, watch::Change::Data)?;
        Ok(())
    }

    fn active(&self, txn: &mut Txn<'_>, rrn: u64) -> Result<Slot> {
        match self.core.read_slot(txn, rrn)? {
            None => Err(DbError::RecordNotFound { rrn }),
            Some(s) if s.deleted => Err(DbError::RecordDeleted { rrn }),
            Some(s) => Ok(s),
        }
    }

    /// `CLRPFM`: every record gone, the space and trees released, the
    /// dependent paths emptied.
    pub fn clear(&mut self, txn: &mut Txn<'_>) -> Result<()> {
        self.clear_with(txn, true)
    }

    /// [`Self::clear`] that keeps the LOB tree, for records about to be
    /// written again with their references (`RGZPFM`).
    pub fn clear_keeping_lobs(&mut self, txn: &mut Txn<'_>) -> Result<()> {
        self.clear_with(txn, false)
    }

    fn clear_with(&mut self, txn: &mut Txn<'_>, lobs: bool) -> Result<()> {
        self.physical_only()?;
        self.told_data(txn)?;
        self.refresh_dependents(txn)?;
        Space::truncate(txn, self.core.id, 0)?;
        let slots: &[usize] = if lobs {
            &[
                attr::PATH_ROOT,
                attr::FREE_ROOT,
                crate::cst::CST_ROOT,
                lob::LOB_ROOT,
            ]
        } else {
            &[attr::PATH_ROOT, attr::FREE_ROOT, crate::cst::CST_ROOT]
        };
        for &slot in slots {
            if let Some(root) = self.core.roots[slot] {
                btree::free_tree(txn, root)?;
                self.core.set_root(txn, slot, None)?;
            }
        }
        self.core.attr.record_count = 0;
        self.core.attr.deleted_count = 0;
        self.core.attr.slots = 0;
        self.core.attr.path_entries = 0;
        self.core.save(txn)?;
        for di in 0..self.dependents.len() {
            let mut d = self.dependents[di].clone();
            if let Some(mut p) = d.core.path() {
                if d.formats.len() == d.lf.formats.len() {
                    p.free(txn)?;
                    d.core.store_path(txn, &p, 0)?;
                } else {
                    // Only this member's formats leave the shared path.
                    let mut removed = 0u64;
                    for k in p.all(txn)? {
                        if d.formats.contains(&usize::from(k.format)) && p.remove(txn, &k)? {
                            removed += 1;
                        }
                    }
                    let left = d.core.attr.path_entries.saturating_sub(removed);
                    d.core.store_path(txn, &p, left)?;
                }
            }
            self.dependents[di] = d;
        }
        crate::journal::member_event(txn, self, "MC")
    }

    /// `REUSEDLT`: build the free-slot tree from the deleted slots, or drop it.
    pub fn set_reuse_deleted(&mut self, txn: &mut Txn<'_>, yes: bool) -> Result<()> {
        self.physical_only()?;
        if let Some(root) = self.core.roots[attr::FREE_ROOT] {
            btree::free_tree(txn, root)?;
            self.core.set_root(txn, attr::FREE_ROOT, None)?;
        }
        if yes {
            let mut tree: FreeTree = BTree::open(None, self.core.id);
            for rrn in 1..=self.core.attr.slots {
                if self.core.read_slot(txn, rrn)?.is_some_and(|s| s.deleted) {
                    tree.insert(txn, rrn, &())?;
                }
            }
            self.core.set_root(txn, attr::FREE_ROOT, tree.root())?;
        }
        self.core.attr.reuse_deleted = yes;
        self.core.save(txn)
    }

    /// `SIZE`: the record limit and growth of this member.
    pub fn set_limits(
        &mut self,
        txn: &mut Txn<'_>,
        max_records: u64,
        increment: u32,
    ) -> Result<()> {
        self.core.attr.max_records = max_records;
        if increment > 0 {
            self.core.attr.increment_slots = u64::from(increment);
        }
        self.core.save(txn)
    }

    /// Reload the stored part: another handle may have written records
    /// in this transaction.
    pub fn refresh(&mut self, txn: &mut Txn<'_>) -> Result<()> {
        self.core = Core::load(txn, self.core.id)?;
        Ok(())
    }

    /// Reload what the dependents hold on disk: another handle may have
    /// rebuilt or invalidated a path in this transaction.
    fn refresh_dependents(&mut self, txn: &mut Txn<'_>) -> Result<()> {
        for d in &mut self.dependents {
            d.core = Core::load(txn, d.core.id)?;
            let a = ops::read_attr(txn, d.lf.page)?;
            d.lf.attr = file::FileAttr::decode(&a[..file::attr::ATTR_LEN])?;
        }
        Ok(())
    }

    /// Every path entry a physical record makes, with the path it goes
    /// in: `None` for the member's own, `Some(i)` for dependent `i`.
    fn entries_of(
        &self,
        rrn: u64,
        record: &[u8],
        null_map: &[u8],
    ) -> Result<Vec<(Option<usize>, PathKey, bool)>> {
        let mut out = Vec::new();
        let own = self.format();
        if own.is_keyed() {
            let unique = own.unique.is_some()
                && !(own.unique == Some(dds::NullKeys::Exclude)
                    && path::key_has_null(own, null_map));
            out.push((
                None,
                PathKey {
                    key: path::record_key(own, record, null_map)?,
                    format: 0,
                    rrn,
                },
                unique,
            ));
        }
        for (di, d) in self.dependents.iter().enumerate() {
            for &fi in &d.formats {
                let lf_fmt = &d.lf.formats[fi];
                let log = lf_fmt.logical.as_ref().ok_or_else(|| DbError::Corrupt {
                    what: format!("format {fi} of {} is not logical", d.lf.name()),
                })?;
                let (rec, nulls) = lf::derive(lf_fmt, log, own, record, null_map)?;
                if !d.lf.attr.dynslt && !lf::selected(lf_fmt, log, &rec, &nulls)? {
                    continue;
                }
                let unique = lf_fmt.unique.is_some()
                    && !(lf_fmt.unique == Some(dds::NullKeys::Exclude)
                        && path::key_has_null(lf_fmt, &nulls));
                out.push((
                    Some(di),
                    PathKey {
                        key: path::record_key(lf_fmt, &rec, &nulls)?,
                        format: u16::try_from(fi).expect("few"),
                        rrn,
                    },
                    unique,
                ));
            }
        }
        Ok(out)
    }

    /// Whether a path is maintained now (else it is marked invalid).
    fn target(&mut self, txn: &mut Txn<'_>, which: Option<usize>) -> Result<Option<(Path, Maint)>> {
        let (core, maint) = match which {
            None => (&mut self.core, self.file.attr.maint),
            Some(di) => {
                let d = &mut self.dependents[di];
                (&mut d.core, d.lf.attr.maint)
            }
        };
        let Some(p) = core.path() else {
            return Ok(None);
        };
        if maint != Maint::Immed {
            core.invalidate(txn)?;
            return Ok(None);
        }
        Ok(Some((p, maint)))
    }

    fn store_target(
        &mut self,
        txn: &mut Txn<'_>,
        which: Option<usize>,
        p: &Path,
        delta: i64,
    ) -> Result<()> {
        let core = match which {
            None => &mut self.core,
            Some(di) => &mut self.dependents[di].core,
        };
        let entries = core.attr.path_entries.saturating_add_signed(delta);
        core.store_path(txn, p, entries)
    }

    /// Add a record to every path, after the unique checks.
    fn link(&mut self, txn: &mut Txn<'_>, rrn: u64, record: &[u8], null_map: &[u8]) -> Result<()> {
        self.refresh_dependents(txn)?;
        let entries = self.entries_of(rrn, record, null_map)?;
        let mut planned = Vec::new();
        for (which, key, unique) in entries {
            let Some((p, _)) = self.target(txn, which)? else {
                continue;
            };
            if unique && p.has_key(txn, &key.key)? {
                let (file, member) = match which {
                    None => (self.file.name(), self.core.name),
                    Some(di) => (self.dependents[di].lf.name(), self.dependents[di].core.name),
                };
                return Err(DbError::DuplicateKey {
                    file: file.to_string(),
                    member: member.to_string(),
                    key: hex(&key.key),
                });
            }
            planned.push((which, p, key));
        }
        let csts = self.cst_entries(txn, rrn, record, null_map, true)?;
        for (which, mut p, key) in planned {
            let fresh = p.insert(txn, &key)?;
            self.store_target(txn, which, &p, i64::from(fresh))?;
        }
        if let Some((mut tree, entries)) = csts {
            for k in &entries {
                tree.insert(txn, k)?;
            }
            self.core.set_root(txn, crate::cst::CST_ROOT, tree.root)?;
        }
        Ok(())
    }

    /// The constraint tree and the entries a record makes in it, the
    /// unique ones checked against it when `check`.
    fn cst_entries(
        &self,
        txn: &mut Txn<'_>,
        rrn: u64,
        record: &[u8],
        null_map: &[u8],
        check: bool,
    ) -> Result<Option<(Path, Vec<PathKey>)>> {
        let Some(a) = &self.csts else {
            return Ok(None);
        };
        let tree = a.tree(self.core.id, self.core.roots[crate::cst::CST_ROOT]);
        let mut out = Vec::new();
        for (_, k, unique) in a.entries(rrn, record, null_map)? {
            if check && unique && tree.has_key(txn, &k.key)? {
                return Err(DbError::DuplicateKey {
                    file: self.file.name().to_string(),
                    member: self.core.name.to_string(),
                    key: hex(&k.key),
                });
            }
            out.push(k);
        }
        Ok(Some((tree, out)))
    }

    /// Build the constraint tree from the records (a constraint added, a
    /// file reformatted). A repeated unique key fails with the constraint's
    /// name in `DuplicateKeys`.
    pub fn rebuild_cst_tree(&mut self, txn: &mut Txn<'_>) -> Result<()> {
        if let Some(root) = self.core.roots[crate::cst::CST_ROOT] {
            btree::free_tree(txn, root)?;
            self.core.set_root(txn, crate::cst::CST_ROOT, None)?;
        }
        let Some(a) = self.csts.clone() else {
            return Ok(());
        };
        let mut all = Vec::new();
        for rrn in 1..=self.core.attr.slots {
            let Some(s) = self.core.read_slot(txn, rrn)? else {
                continue;
            };
            if s.deleted {
                continue;
            }
            for (ki, k, unique) in a.entries(rrn, &s.record, &s.null_map)? {
                all.push((k, unique, ki));
            }
        }
        all.sort_by(|x, y| x.0.cmp(&y.0));
        for w in all.windows(2) {
            if w[0].1 && w[1].1 && w[0].0.key == w[1].0.key {
                return Err(DbError::DuplicateKeys {
                    file: self.file.name().to_string(),
                    member: self.core.name.to_string(),
                    key: a.csts[a.keys[w[0].2].index].name.clone(),
                });
            }
        }
        let mut tree = a.tree(self.core.id, None);
        tree.load(txn, all.into_iter().map(|e| e.0).collect())?;
        self.core.set_root(txn, crate::cst::CST_ROOT, tree.root)
    }

    /// The member's constraint tree, when the file has keyed constraints.
    #[must_use]
    pub fn cst_tree(&self) -> Option<Path> {
        self.csts
            .as_ref()
            .map(|a| a.tree(self.core.id, self.core.roots[crate::cst::CST_ROOT]))
    }

    /// Remove a record from every path.
    fn unlink(
        &mut self,
        txn: &mut Txn<'_>,
        rrn: u64,
        record: &[u8],
        null_map: &[u8],
    ) -> Result<()> {
        self.refresh_dependents(txn)?;
        for (which, key, _) in self.entries_of(rrn, record, null_map)? {
            let Some((mut p, _)) = self.target(txn, which)? else {
                continue;
            };
            let had = p.remove(txn, &key)?;
            self.store_target(txn, which, &p, -i64::from(had))?;
        }
        if let Some((mut tree, entries)) = self.cst_entries(txn, rrn, record, null_map, false)? {
            for k in &entries {
                tree.remove(txn, k)?;
            }
            self.core.set_root(txn, crate::cst::CST_ROOT, tree.root)?;
        }
        Ok(())
    }

    /// The member's access path.
    #[must_use]
    pub fn path(&self) -> Option<Path> {
        self.core.path()
    }

    /// The encoded key of a record of this member's format.
    pub fn key_of(&self, record: &[u8], null_map: &[u8]) -> Result<Vec<u8>> {
        path::record_key(self.format(), record, null_map)
    }

    /// Path entries within the bounds, ascending.
    pub fn keys(
        &self,
        txn: &mut Txn<'_>,
        lo: Bound<&[u8]>,
        hi: Bound<&[u8]>,
        max: usize,
    ) -> Result<Vec<PathKey>> {
        let Some(p) = self.usable_path()? else {
            return Ok(Vec::new());
        };
        p.scan(txn, lo, hi, max)
    }

    /// Path entries at or below `hi`, descending.
    pub fn keys_back(
        &self,
        txn: &mut Txn<'_>,
        hi: Bound<&[u8]>,
        max: usize,
    ) -> Result<Vec<PathKey>> {
        let Some(p) = self.usable_path()? else {
            return Ok(Vec::new());
        };
        p.scan_back(txn, hi, max)
    }

    fn usable_path(&self) -> Result<Option<Path>> {
        if self.core.attr.path_invalid {
            return Err(DbError::PathInvalid {
                file: self.file.name().to_string(),
                member: self.core.name.to_string(),
            });
        }
        Ok(self.core.path())
    }

    /// The record a path entry names: the slot of a physical member, or
    /// the logical record derived from the based-on record, `None` when
    /// deleted or omitted. A join format's first logical record.
    pub fn read_entry(&self, txn: &mut Txn<'_>, entry: &PathKey) -> Result<Option<Slot>> {
        Ok(self.read_entries(txn, entry)?.into_iter().next())
    }

    /// Every logical record a path entry names: one, or for a join
    /// format one per combination of matching secondary records; none
    /// when deleted or omitted.
    pub fn read_entries(&self, txn: &mut Txn<'_>, entry: &PathKey) -> Result<Vec<Slot>> {
        if !self.is_logical() {
            return Ok(self
                .core
                .read_slot(txn, entry.rrn)?
                .filter(|s| !s.deleted)
                .into_iter()
                .collect());
        }
        let fi = usize::from(entry.format);
        let base = self.bases.get(fi).ok_or_else(|| DbError::Corrupt {
            what: format!("format {fi} has no based-on member"),
        })?;
        let core = Core::load(txn, base.member)?;
        let Some(slot) = core.read_slot(txn, entry.rrn)? else {
            return Ok(Vec::new());
        };
        if slot.deleted {
            return Ok(Vec::new());
        }
        let lf_fmt = &self.file.formats[fi];
        let log = self.logical(fi)?;
        // Path entries passed static select/omit when they were built; an
        // entry without a key is an arrival-sequence read, and a test on
        // a secondary field can only run now.
        let check =
            self.file.attr.dynslt || entry.key.is_empty() || lf::read_time_select(lf_fmt, log);
        let derived = if log.join && !log.joins.is_empty() {
            let combos = join::expand(txn, log, &base.format, &slot, self.file.attr.jdftval)?;
            let mut out = Vec::with_capacity(combos.len());
            for found in combos {
                let mut bases: Vec<Option<lf::BaseRecord<'_>>> = found
                    .iter()
                    .map(|b| b.as_ref().map(|(f, r, n)| (f, r.as_slice(), n.as_slice())))
                    .collect();
                bases[0] = Some((&base.format, &slot.record, &slot.null_map));
                out.push(lf::derive_join(lf_fmt, log, &bases)?);
            }
            out
        } else {
            vec![lf::derive(
                lf_fmt,
                log,
                &base.format,
                &slot.record,
                &slot.null_map,
            )?]
        };
        let mut out = Vec::with_capacity(derived.len());
        for (record, null_map) in derived {
            if check && !lf::selected(lf_fmt, log, &record, &null_map)? {
                continue;
            }
            out.push(Slot {
                rrn: entry.rrn,
                record,
                null_map,
                deleted: false,
            });
        }
        Ok(out)
    }

    /// Rebuild the path when it is invalid; true when it was.
    pub fn ensure_path(&mut self, txn: &mut Txn<'_>, progress: Progress<'_>) -> Result<bool> {
        if !self.core.attr.path_invalid {
            return Ok(false);
        }
        self.rebuild_path(txn, progress)?;
        Ok(true)
    }

    /// Rebuild the path from the records, by bulk load.
    pub fn rebuild_path(&mut self, txn: &mut Txn<'_>, progress: Progress<'_>) -> Result<()> {
        self.rebuild_path_paused(txn, progress, &mut crate::no_pause)
    }

    /// [`Self::rebuild_path`] that pauses between batches of records
    /// read. The path is marked invalid first, so one committed at a
    /// pause and never finished (a crash) is rebuilt when next opened;
    /// the entries go in at the end in one step. The caller holds the
    /// based-on members against change.
    pub fn rebuild_path_paused(
        &mut self,
        txn: &mut Txn<'_>,
        progress: Progress<'_>,
        pause: crate::Pause<'_>,
    ) -> Result<()> {
        let Some(mut p) = self.core.path() else {
            self.core.attr.path_invalid = false;
            return self.core.save(txn);
        };
        self.core.attr.path_invalid = true;
        p.free(txn)?;
        self.core.store_path(txn, &p, 0)?;
        let mut gather = p.gather();
        if self.is_logical() {
            let total: u64 = {
                let mut t = 0;
                for b in &self.bases {
                    t += Core::load(txn, b.member)?.attr.slots;
                }
                t
            };
            let mut done = 0;
            for (fi, base) in self.bases.iter().enumerate() {
                let lf_fmt = &self.file.formats[fi];
                let log = self.logical(fi)?;
                let mut core = Core::load(txn, base.member)?;
                for rrn in 1..=core.attr.slots {
                    done += 1;
                    progress(done, total);
                    if done.is_multiple_of(crate::PAUSE_EVERY) && pause(txn)? {
                        core = Core::load(txn, base.member)?;
                    }
                    let Some(slot) = core.read_slot(txn, rrn)? else {
                        continue;
                    };
                    if slot.deleted {
                        continue;
                    }
                    let (rec, nulls) =
                        lf::derive(lf_fmt, log, &base.format, &slot.record, &slot.null_map)?;
                    if !self.file.attr.dynslt
                        && !lf::read_time_select(lf_fmt, log)
                        && !lf::selected(lf_fmt, log, &rec, &nulls)?
                    {
                        continue;
                    }
                    let key = PathKey {
                        key: path::record_key(lf_fmt, &rec, &nulls)?,
                        format: u16::try_from(fi).expect("few"),
                        rrn,
                    };
                    gather.push(&key, counts_once(lf_fmt, &nulls));
                }
            }
        } else {
            let fmt = self.format().clone();
            let total = self.core.attr.slots;
            for rrn in 1..=total {
                progress(rrn, total);
                if rrn.is_multiple_of(crate::PAUSE_EVERY) {
                    pause(txn)?;
                }
                let Some(slot) = self.core.read_slot(txn, rrn)? else {
                    continue;
                };
                if slot.deleted {
                    continue;
                }
                let key = PathKey {
                    key: path::record_key(&fmt, &slot.record, &slot.null_map)?,
                    format: 0,
                    rrn,
                };
                gather.push(&key, counts_once(&fmt, &slot.null_map));
            }
        }
        // Loaded in steps, the root published before each pause: a
        // build cut short leaves a tree the next rebuild frees.
        let core = &mut self.core;
        let built = gather.load(
            txn,
            &mut |t, root| core.set_root(t, attr::PATH_ROOT, root),
            pause,
        )?;
        match built {
            Built::Tree { root, entries } => {
                p.root = root;
                self.core.attr.path_invalid = false;
                self.core.store_path(txn, &p, entries)
            }
            Built::Repeated(key) => Err(DbError::DuplicateKeys {
                file: self.file.name().to_string(),
                member: self.core.name.to_string(),
                key: hex(&key),
            }),
        }
    }
}

/// Whether a record's key counts against a `UNIQUE` path: the path is
/// unique and, when null keys are left out, no key part is null.
fn counts_once(fmt: &FormatDef, null_map: &[u8]) -> bool {
    fmt.unique.is_some()
        && !(fmt.unique == Some(dds::NullKeys::Exclude) && path::key_has_null(fmt, null_map))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02X}");
        s
    })
}
