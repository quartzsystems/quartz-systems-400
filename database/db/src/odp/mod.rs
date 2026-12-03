// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The open data path: a file opened by a job with the record-level
//! operations RPG performs on it, their positioning rules, record locks
//! and the feedback the INFDS will show. Every operation runs in the
//! transaction the caller passes; the store makes it atomic.

pub mod feedback;
pub mod keyarg;
pub mod lfwrite;
pub mod locks;
pub mod ovrdbf;
pub mod session;
pub mod temporal;
pub mod trigger;

pub use feedback::{IoFeedback, status};
pub use keyarg::KeyArg;
pub use locks::{Holder, RecordLocks, Refused, SharedLocks, new_shared};
pub use ovrdbf::{Override, Position};
pub use session::{OdpRef, Session};

use std::ops::Bound;

use qsname::{MemberSpec, Name};
use store::obj::{JobHandle, LockState, ObjectId};
use store::txn::Txn;

use crate::cmt::{CommitRef, LckLvl};
use crate::error::{DbError, Result};
use crate::file::{self, FileKind, Wait};
use crate::format::FormatDef;
use crate::lf;
use crate::member::{Core, Member};
use crate::path::{self, PathKey};
use crate::record::Value;
use crate::trg::fire::{Resume, Row};
use crate::trg::{Call, Event, Mode};
use temporal::versioned as s_versioned;

/// How the file is used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Usage {
    /// Reads.
    pub input: bool,
    /// Writes.
    pub output: bool,
    /// Updates.
    pub update: bool,
    /// Deletes.
    pub delete: bool,
}

impl Usage {
    /// Input only.
    pub const INPUT: Self = Self {
        input: true,
        output: false,
        update: false,
        delete: false,
    };
    /// Output only.
    pub const OUTPUT: Self = Self {
        input: false,
        output: true,
        update: false,
        delete: false,
    };
    /// Input, update and delete.
    pub const UPDATE: Self = Self {
        input: true,
        output: false,
        update: true,
        delete: true,
    };
    /// Everything.
    pub const ALL: Self = Self {
        input: true,
        output: true,
        update: true,
        delete: true,
    };

    fn changes(self) -> bool {
        self.output || self.update || self.delete
    }
}

/// What an open takes.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct OpenOpts {
    /// `MBR`.
    pub member: MemberSpec,
    /// Usage.
    pub usage: Usage,
    /// Keyed (by access path) or arrival sequence.
    pub keyed: bool,
    /// `COMMIT(*YES)`: kept for commitment control.
    pub commit: bool,
    /// Level identifiers the program was compiled with, per format.
    pub lvlchk: Option<Vec<(Name, String)>>,
    /// The one format of a multi-format file to read.
    pub record_format: Option<Name>,
    /// The job.
    pub job: JobHandle,
    /// `SHARE(*YES)`: the session shares this open data path.
    pub share: bool,
    /// `SEQONLY(*YES n)`: records per block; kept, nothing is blocked yet.
    pub seqonly: Option<u32>,
    /// `INHWRT(*YES)`: writes, updates and deletes succeed without changing anything.
    pub inhwrt: bool,
    /// `WAITRCD` in effect. A locked record answers `01218` at once; the
    /// job waits between tries (the storage service never waits).
    pub wait_rcd: Option<Wait>,
}

impl OpenOpts {
    /// Keyed input of the first member.
    #[must_use]
    pub fn input(job: JobHandle) -> Self {
        Self {
            member: MemberSpec::First,
            usage: Usage::INPUT,
            keyed: true,
            commit: false,
            lvlchk: None,
            record_format: None,
            job,
            share: false,
            seqonly: None,
            inhwrt: false,
            wait_rcd: None,
        }
    }
}

/// A record read or to be written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// Record format name.
    pub format: Name,
    /// Format index in the file.
    pub format_index: u16,
    /// Relative record number (of the based-on member for a logical file).
    pub rrn: u64,
    /// The record bytes.
    pub data: Vec<u8>,
    /// The null map.
    pub null_map: Vec<u8>,
}

/// A record change, for the constraints and (later) trigger programs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowEvent {
    /// `WRITE`.
    Insert,
    /// `UPDATE`.
    Update,
    /// `DELETE`.
    Delete,
}

/// Where the open data path stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pos {
    /// Before the first record.
    Start,
    /// After the last record.
    End,
    /// Before the first entry whose key is at or above the prefix.
    Before(Vec<u8>),
    /// After the last entry whose key starts with the prefix.
    After(Vec<u8>),
    /// At this entry (keyed) or this RRN (arrival).
    At(PathKey),
}

/// Where a read stands among the logical records one path entry of a
/// join format expands to.
#[derive(Debug)]
struct JoinCursor {
    entry: PathKey,
    records: Vec<Record>,
    at: usize,
}

/// An open data path.
#[derive(Debug)]
pub struct Odp {
    /// The file.
    pub file: ObjectId,
    member: Member,
    opts: OpenOpts,
    pos: Pos,
    /// The record read for update, with the member it is locked in.
    locked: Option<(ObjectId, PathKey)>,
    /// Key of the last record read, for `READE` without a key.
    last_key: Option<Vec<u8>>,
    /// The rest of a join entry's records, when it had several.
    join: Option<JoinCursor>,
    /// `OPNQRYF`: the entries read, in order, instead of the path.
    plan: Option<Vec<PathKey>>,
    /// The format whose keys the plan's entries are encoded over.
    plan_fmt: Option<FormatDef>,
    /// The feedback.
    pub fb: IoFeedback,
    locks: SharedLocks,
    /// The path's owner number in the record lock table.
    owner: u64,
    file_lock: LockState,
    open: bool,
    cmt: Option<CommitRef>,
    trg: trigger::TrgState,
    /// A fixed clock for system times, local seconds (`set_clock`).
    clock: Option<u64>,
}

impl Odp {
    /// `WAITRCD` in effect for this path.
    #[must_use]
    pub fn wait_rcd(&self) -> Wait {
        self.opts.wait_rcd.unwrap_or_default()
    }
}

/// Allocate an object for a job, as `ALCOBJ` would; `file` names the
/// error.
pub fn allocate(
    txn: &mut Txn<'_>,
    job: JobHandle,
    id: ObjectId,
    state: LockState,
    file: &str,
) -> Result<()> {
    txn.store()
        .locks_mut()
        .lock(job, id, state)
        .map_err(|held| DbError::FileLocked {
            file: file.to_string(),
            holder: held.job.0,
        })
}

/// A member is about to be opened for change: the store's watcher hears
/// it for each physical member the open can change, before anything is
/// taken, and may have the open wait (`StoreError::Deferred`) for SMB
/// clients to give back what they cache (`docs/NETSERVER.md` section 6).
fn told_opening(
    txn: &mut Txn<'_>,
    job: JobHandle,
    desc: &file::FileDesc,
    entry: &file::MemberEntry,
) -> Result<()> {
    if !store::obj::watch::active(txn) {
        return Ok(());
    }
    let members = if desc.attr.kind == FileKind::Logical {
        crate::member::Core::load(txn, entry.object)?.base_members(txn)?
    } else {
        vec![entry.object]
    };
    for m in members {
        store::obj::watch::changed(txn, job, m, store::obj::watch::Change::Opening)?;
    }
    Ok(())
}

/// Release an allocation taken with [`allocate`].
pub fn deallocate(txn: &mut Txn<'_>, job: JobHandle, id: ObjectId, state: LockState) {
    txn.store().locks_mut().unlock(job, id, state);
}

impl Odp {
    /// Open a file: allocate it and the member, check levels, position
    /// at the start.
    pub fn open(
        txn: &mut Txn<'_>,
        locks: SharedLocks,
        file: ObjectId,
        opts: OpenOpts,
    ) -> Result<Self> {
        crate::auth::check_open(txn, file, opts.usage)?;
        let desc = file::describe(txn, file)?;
        if let Some(want) = &opts.lvlchk
            && desc.attr.lvlchk
        {
            for (name, id) in want {
                let actual = desc
                    .formats
                    .iter()
                    .find(|f| f.format.name == *name)
                    .map(|f| f.level_id.clone())
                    .unwrap_or_default();
                if actual != *id {
                    return Err(DbError::LevelCheck {
                        file: desc.name().to_string(),
                        format: name.to_string(),
                        expected: id.clone(),
                        actual,
                    });
                }
            }
        }
        if let Some(rf) = opts.record_format
            && !desc.formats.iter().any(|f| f.format.name == rf)
        {
            return Err(DbError::Definition {
                what: format!("file {} has no record format {rf}", desc.name()),
            });
        }
        let entry = *desc
            .member(opts.member)
            .ok_or_else(|| DbError::MemberNotFound {
                file: desc.name().to_string(),
                member: opts.member.to_string(),
            })?;
        let file_lock = if opts.usage.changes() {
            told_opening(txn, opts.job, &desc, &entry)?;
            LockState::SharedUpdate
        } else {
            LockState::SharedRead
        };
        let fname = desc.name().to_string();
        allocate(txn, opts.job, file, file_lock, &fname)?;
        let opened = Member::open(txn, &desc, &entry).and_then(|mut m| {
            allocate(txn, opts.job, m.id(), file_lock, &fname)?;
            if opts.keyed
                && m.attr().key_len > 0
                && let Err(e) = m.ensure_path(txn, &mut |_, _| {})
            {
                txn.store().locks_mut().unlock(opts.job, m.id(), file_lock);
                return Err(e);
            }
            Ok(m)
        });
        let mut member = match opened {
            Ok(m) => m,
            Err(e) => {
                txn.store().locks_mut().unlock(opts.job, file, file_lock);
                return Err(e);
            }
        };
        member.jrn.job = opts.job;
        // A logical file over a file in check pending is refused at its
        // first change (`before_write`), not here.
        let usable = crate::cst::enforce::usable(&member);
        if let Err(e) = usable.and_then(|()| crate::journal::member_event(txn, &member, "OP")) {
            let locks = txn.store().locks_mut();
            locks.unlock(opts.job, member.id(), file_lock);
            locks.unlock(opts.job, file, file_lock);
            return Err(e);
        }
        let fb = IoFeedback::new(member.format().format.name, member.name());
        Ok(Self {
            file,
            member,
            opts,
            pos: Pos::Start,
            locked: None,
            last_key: None,
            join: None,
            plan: None,
            plan_fmt: None,
            fb,
            locks,
            owner: locks::next_owner(),
            file_lock,
            open: true,
            cmt: None,
            trg: trigger::TrgState::default(),
            clock: None,
        })
    }

    /// Close: release the record lock, the member and the file.
    pub fn close(mut self, txn: &mut Txn<'_>) {
        self.release(txn);
    }

    /// Release every lock the path holds; it is closed afterwards.
    pub(crate) fn release(&mut self, txn: &mut Txn<'_>) {
        if !self.open {
            return;
        }
        self.unlock();
        if let Err(e) = crate::journal::member_event(txn, &self.member, "CL") {
            tracing::warn!("journal close entry for {}: {e}", self.member.name());
        }
        let locks = txn.store().locks_mut();
        locks.unlock(self.opts.job, self.member.id(), self.file_lock);
        locks.unlock(self.opts.job, self.file, self.file_lock);
        self.open = false;
    }

    /// Whether the path is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The member.
    #[must_use]
    pub fn member(&self) -> &Member {
        &self.member
    }

    /// The next identity value of the member's format, taken.
    pub fn next_identity(&mut self, txn: &mut Txn<'_>) -> Result<Option<i64>> {
        self.member.next_identity(txn)
    }

    /// How the path makes its trigger calls (`trg::Mode`); a new path
    /// refuses them.
    pub fn set_trigger_mode(&mut self, mode: Mode) {
        self.trg.mode = mode;
    }

    /// Reads through this path fire no read triggers (it reads only to
    /// change, as SQL's `UPDATE` and `DELETE` do).
    pub fn quiet_reads(&mut self) {
        self.trg.quiet_reads = true;
    }

    /// The calls of the after statement triggers for `event` of the
    /// physical members this path changes, as for a statement that changed
    /// no row (`trg::fire::statement_calls`).
    pub fn statement_calls(&mut self, txn: &mut Txn<'_>, event: Event) -> Result<Vec<Call>> {
        let lvl = self.trg_level();
        let set = self.trg.set_columns.clone();
        let one = |m: &Member| {
            m.trgs.as_ref().map_or_else(Vec::new, |a| {
                crate::trg::fire::statement_calls(a, m, event, set.as_deref(), lvl)
            })
        };
        if !self.member.is_logical() {
            return Ok(one(&self.member));
        }
        let fi = usize::from(self.format_index_of());
        if self.member.logical(fi)?.join {
            return Ok(Vec::new());
        }
        let base = self.member.open_base(txn, fi)?;
        Ok(one(&base))
    }

    /// The columns (system names) the SQL `UPDATE` through this path
    /// sets: its `UPDATE OF` triggers fire only when one is listed.
    pub fn set_columns(&mut self, cols: Vec<Name>) {
        self.trg.set_columns = Some(cols);
    }

    /// The job's answer to the before calls the last operation returned
    /// (`DbError::TriggersDue`): the same operation, given again, goes on
    /// with it.
    pub fn resume_triggers(&mut self, r: Resume) {
        self.trg.resume(r);
    }

    /// The after calls a deferring path's last operation left to make.
    pub fn take_due(&mut self) -> Vec<Call> {
        self.trg.take_due()
    }

    /// The trigger buffer's commit lock level digit.
    fn trg_level(&self) -> u8 {
        trigger::level_digit(self.lcklvl())
    }

    /// Put the path under the job's commit definition (`COMMIT(*YES)`).
    pub fn set_commit(&mut self, cmt: CommitRef) {
        self.cmt = Some(cmt);
    }

    /// Whether the path is under commitment control.
    #[must_use]
    pub fn has_commit(&self) -> bool {
        self.cmt.is_some()
    }

    /// The commit definition the path is under.
    #[must_use]
    pub fn commit_ref(&self) -> Option<&CommitRef> {
        self.cmt.as_ref()
    }

    /// Who holds the records this path locks: under commitment control
    /// the definition, which its paths share (as on the machine).
    fn holder(&self) -> Holder {
        let owner = self.cmt.as_ref().map_or(self.owner, |c| c.borrow().owner());
        Holder::new(self.opts.job, owner)
    }

    /// The lock level in force, when under commitment control.
    fn lcklvl(&self) -> Option<LckLvl> {
        self.cmt.as_ref().map(|c| c.borrow().lcklvl())
    }

    /// Before a change: under commitment control the cycle is opened and
    /// the member journals under it.
    fn begin_change(&mut self, txn: &mut Txn<'_>) -> Result<()> {
        let Some(c) = self.cmt.clone() else {
            return Ok(());
        };
        let r = c.borrow_mut().begin_change(txn, &self.member);
        match r {
            Ok(cycle) => {
                self.member.jrn.commit_cycle = cycle;
                Ok(())
            }
            Err(e) => {
                self.fb.fail(&e);
                Err(e)
            }
        }
    }

    /// Before a physical record changes: the constraints, after the
    /// before-row trigger programs (`trg.before`, `ADDPFTRG
    /// TRGTIME(*BEFORE)`) as IBM orders them; after-row triggers go
    /// after the member's change in `write`, `update` and `delete`.
    fn before_row(
        &mut self,
        txn: &mut Txn<'_>,
        event: RowEvent,
        rrn: Option<u64>,
        new: Option<(&[u8], &[u8])>,
    ) -> Result<()> {
        use crate::cst::enforce;
        match (event, rrn, new) {
            (RowEvent::Insert, _, Some((d, n))) => enforce::before_write(txn, &self.member, d, n),
            (RowEvent::Update, Some(rrn), Some((d, n))) => {
                enforce::before_update(txn, &self.member, rrn, d, n)
            }
            (RowEvent::Delete, Some(rrn), _) => {
                enforce::before_delete(txn, &mut self.member, rrn, self.cmt.as_ref())
            }
            _ => Ok(()),
        }
    }

    /// `begin_change` for the based-on member a logical path writes.
    fn begin_change_on(&mut self, txn: &mut Txn<'_>, m: &mut Member) -> Result<()> {
        let Some(c) = self.cmt.clone() else {
            return Ok(());
        };
        match c.borrow_mut().begin_change(txn, m) {
            Ok(cycle) => {
                m.jrn.commit_cycle = cycle;
                Ok(())
            }
            Err(e) => {
                self.fb.fail(&e);
                Err(e)
            }
        }
    }

    /// The based-on member and format a logical path's changes go to.
    fn base_for_change(
        &self,
        txn: &mut Txn<'_>,
    ) -> Result<(Member, FormatDef, lf::LogicalDef, FormatDef)> {
        let fi = usize::from(self.format_index_of());
        let base = self.member.open_base(txn, fi)?;
        let lf_fmt = self.member.format_at(fi).clone();
        let log = self.member.logical(fi)?.clone();
        let base_fmt = self.member.bases[fi].format.clone();
        Ok((base, lf_fmt, log, base_fmt))
    }

    /// `WRITE` through a logical file: the record goes to the based-on
    /// member with the fields the format lacks at their defaults.
    fn write_logical(&mut self, txn: &mut Txn<'_>, data: &[u8], null_map: &[u8]) -> Result<u64> {
        let (mut base, lf_fmt, log, base_fmt) = self.base_for_change(txn)?;
        let (rec, nulls) = lfwrite::to_base(&lf_fmt, &log, &base_fmt, data, null_map, None)?;
        let lvl = self.trg_level();
        let row = Row {
            event: Event::Insert,
            rrn: 0,
            old: None,
            new: Some((&rec, &nulls)),
            set: None,
        };
        let (rec, nulls) = self
            .trg
            .before(txn, &mut base, &row, lvl)?
            .unwrap_or((rec, nulls));
        let (rec, nulls) = match self.stamp_for(txn, &base, false)? {
            Some(s) => Self::stamped(&s, &rec, &nulls)?,
            None => (rec, nulls),
        };
        crate::cst::enforce::before_write(txn, &base, &rec, &nulls)?;
        self.begin_change_on(txn, &mut base)?;
        let rrn = base.write_new(txn, &rec, &nulls)?;
        self.hold_new(base.id(), rrn);
        self.fb.rrn = rrn;
        let row = Row {
            event: Event::Insert,
            rrn,
            old: None,
            new: Some((&rec, &nulls)),
            set: None,
        };
        self.trg.after(txn, &mut base, &row, lvl)?;
        Ok(rrn)
    }

    /// `UPDATE` through a logical file: the based-on record keeps the
    /// fields the format lacks.
    fn update_logical(
        &mut self,
        txn: &mut Txn<'_>,
        rrn: u64,
        data: &[u8],
        null_map: &[u8],
    ) -> Result<()> {
        let (mut base, lf_fmt, log, base_fmt) = self.base_for_change(txn)?;
        let old = base
            .read(txn, rrn)?
            .ok_or(DbError::RecordNotFound { rrn })?;
        let (rec, nulls) = lfwrite::to_base(
            &lf_fmt,
            &log,
            &base_fmt,
            data,
            null_map,
            Some((&old.record, &old.null_map)),
        )?;
        let lvl = self.trg_level();
        let row = Row {
            event: Event::Update,
            rrn,
            old: Some((&old.record, &old.null_map)),
            new: Some((&rec, &nulls)),
            set: None,
        };
        let (rec, nulls) = self
            .trg
            .before(txn, &mut base, &row, lvl)?
            .unwrap_or((rec, nulls));
        let stamp = self.stamp_for(txn, &base, true)?;
        let (rec, nulls, history) = match &stamp {
            Some(s) => {
                let h = Self::history_rows(s, (&old.record, &old.null_map), false)?;
                let (r, n) = Self::stamped(s, &rec, &nulls)?;
                (r, n, h)
            }
            None => (rec, nulls, Vec::new()),
        };
        crate::cst::enforce::before_update(txn, &base, rrn, &rec, &nulls)?;
        self.begin_change_on(txn, &mut base)?;
        base.update(txn, rrn, &rec, &nulls)?;
        if let Some(s) = &stamp {
            self.write_history(txn, s, &history)?;
        }
        let row = Row {
            event: Event::Update,
            rrn,
            old: Some((&old.record, &old.null_map)),
            new: Some((&rec, &nulls)),
            set: None,
        };
        self.trg.after(txn, &mut base, &row, lvl)
    }

    /// `DELETE` through a logical file.
    fn delete_logical(&mut self, txn: &mut Txn<'_>, rrn: u64) -> Result<()> {
        let fi = usize::from(self.format_index_of());
        if self.member.logical(fi)?.join {
            return Err(DbError::Definition {
                what: format!(
                    "logical format {} cannot be written through: it is a join format",
                    self.member.format_at(fi).format.name
                ),
            });
        }
        let mut base = self.member.open_base(txn, fi)?;
        let old = Self::old_for(txn, &base, Event::Delete, rrn)?;
        let lvl = self.trg_level();
        let row = Row {
            event: Event::Delete,
            rrn,
            old: old
                .as_ref()
                .map(|s| (s.record.as_slice(), s.null_map.as_slice())),
            new: None,
            set: None,
        };
        self.trg.before(txn, &mut base, &row, lvl)?;
        let stamp = self.stamp_for(txn, &base, true)?;
        let history = match &stamp {
            Some(s) if s_versioned(s) => {
                let was = base
                    .read(txn, rrn)?
                    .ok_or(DbError::RecordNotFound { rrn })?;
                Self::history_rows(s, (&was.record, &was.null_map), true)?
            }
            _ => Vec::new(),
        };
        self.begin_change_on(txn, &mut base)?;
        crate::cst::enforce::before_delete(txn, &mut base, rrn, self.cmt.as_ref())?;
        base.delete(txn, rrn)?;
        if let Some(s) = &stamp {
            self.write_history(txn, s, &history)?;
        }
        self.trg.after(txn, &mut base, &row, lvl)
    }

    /// The record as it was, when `m` has triggers for `event`.
    fn old_for(
        txn: &mut Txn<'_>,
        m: &Member,
        event: Event,
        rrn: u64,
    ) -> Result<Option<crate::member::Slot>> {
        if m.trgs.as_ref().is_some_and(|a| a.any(event)) {
            m.read(txn, rrn)
        } else {
            Ok(None)
        }
    }

    /// `WRITE` of a physical record: before triggers, constraints, the
    /// record, after triggers.
    fn write_physical(&mut self, txn: &mut Txn<'_>, data: &[u8], null_map: &[u8]) -> Result<u64> {
        let lvl = self.trg_level();
        let row = Row {
            event: Event::Insert,
            rrn: 0,
            old: None,
            new: Some((data, null_map)),
            set: None,
        };
        let replaced = self.trg.before(txn, &mut self.member, &row, lvl)?;
        let (data, null_map) = replaced
            .as_ref()
            .map_or((data, null_map), |(d, n)| (d.as_slice(), n.as_slice()));
        let stamped = match self.stamp_for(txn, &self.member, false)? {
            Some(s) => Some(Self::stamped(&s, data, null_map)?),
            None => None,
        };
        let (data, null_map) = stamped
            .as_ref()
            .map_or((data, null_map), |(d, n)| (d.as_slice(), n.as_slice()));
        self.before_row(txn, RowEvent::Insert, None, Some((data, null_map)))?;
        self.begin_change(txn)?;
        let rrn = self.member.write_new(txn, data, null_map)?;
        self.fb.rrn = rrn;
        let member = self.member.id();
        self.hold_new(member, rrn);
        let row = Row {
            event: Event::Insert,
            rrn,
            old: None,
            new: Some((data, null_map)),
            set: None,
        };
        self.trg.after(txn, &mut self.member, &row, lvl)?;
        Ok(rrn)
    }

    /// `UPDATE` of a physical record.
    fn update_physical(
        &mut self,
        txn: &mut Txn<'_>,
        rrn: u64,
        data: &[u8],
        null_map: &[u8],
    ) -> Result<()> {
        let old = Self::old_for(txn, &self.member, Event::Update, rrn)?;
        let lvl = self.trg_level();
        let row = Row {
            event: Event::Update,
            rrn,
            old: old
                .as_ref()
                .map(|s| (s.record.as_slice(), s.null_map.as_slice())),
            new: Some((data, null_map)),
            set: None,
        };
        let replaced = self.trg.before(txn, &mut self.member, &row, lvl)?;
        let (data, null_map) = replaced
            .as_ref()
            .map_or((data, null_map), |(d, n)| (d.as_slice(), n.as_slice()));
        let stamp = self.stamp_for(txn, &self.member, true)?;
        let mut history = Vec::new();
        let stamped = match &stamp {
            Some(s) => {
                if s_versioned(s) {
                    let was = self
                        .member
                        .read(txn, rrn)?
                        .ok_or(DbError::RecordNotFound { rrn })?;
                    history = Self::history_rows(s, (&was.record, &was.null_map), false)?;
                }
                Some(Self::stamped(s, data, null_map)?)
            }
            None => None,
        };
        let (data, null_map) = stamped
            .as_ref()
            .map_or((data, null_map), |(d, n)| (d.as_slice(), n.as_slice()));
        self.before_row(txn, RowEvent::Update, Some(rrn), Some((data, null_map)))?;
        self.begin_change(txn)?;
        self.member.update(txn, rrn, data, null_map)?;
        if let Some(s) = &stamp {
            self.write_history(txn, s, &history)?;
        }
        let row = Row {
            new: Some((data, null_map)),
            ..row
        };
        self.trg.after(txn, &mut self.member, &row, lvl)
    }

    /// `DELETE` of a physical record.
    fn delete_physical(&mut self, txn: &mut Txn<'_>, rrn: u64) -> Result<()> {
        let old = Self::old_for(txn, &self.member, Event::Delete, rrn)?;
        let lvl = self.trg_level();
        let row = Row {
            event: Event::Delete,
            rrn,
            old: old
                .as_ref()
                .map(|s| (s.record.as_slice(), s.null_map.as_slice())),
            new: None,
            set: None,
        };
        self.trg.before(txn, &mut self.member, &row, lvl)?;
        let stamp = self.stamp_for(txn, &self.member, true)?;
        let history = match &stamp {
            Some(s) if s_versioned(s) => {
                let was = self
                    .member
                    .read(txn, rrn)?
                    .ok_or(DbError::RecordNotFound { rrn })?;
                Self::history_rows(s, (&was.record, &was.null_map), true)?
            }
            _ => Vec::new(),
        };
        self.begin_change(txn)?;
        self.before_row(txn, RowEvent::Delete, Some(rrn), None)?;
        self.member.delete(txn, rrn)?;
        if let Some(s) = &stamp {
            self.write_history(txn, s, &history)?;
        }
        self.trg.after(txn, &mut self.member, &row, lvl)
    }

    /// Record a failure in the feedback, unless it is the before calls
    /// due: the operation is not over.
    fn failed(&mut self, e: DbError) -> DbError {
        if !matches!(e, DbError::TriggersDue { .. }) {
            self.fb.fail(&e);
        }
        e
    }

    /// Whether this path may read: one that cannot call trigger programs
    /// may not read a file with read triggers, nor a logical path over
    /// one; nor (BLOCKED(rel)) a logical path over more than one member
    /// with them, whose records are no one member's.
    fn may_read(&self) -> Result<()> {
        if self.member.is_logical() {
            let refused = matches!(self.trg.mode, Mode::Refuse) || self.member.bases.len() != 1;
            if self.member.base_read_triggers && refused && !self.trg.quiet_reads {
                return Err(DbError::TriggerNotCallable {
                    file: self.member.file.name().to_string(),
                });
            }
            return Ok(());
        }
        self.trg.may_read(&self.member)
    }

    /// A logical path's read of base record `rrn`: the based-on file's
    /// read triggers, with its record (as the primary's `CPYF` from an
    /// index fires them).
    fn base_read(&mut self, txn: &mut Txn<'_>, rrn: u64) -> Result<()> {
        let [base] = self.member.bases.as_slice() else {
            return Ok(());
        };
        let id = base.member;
        let file_id = store::obj::ops::read_header(txn, id)?.1.library;
        let desc = file::describe(txn, file_id)?;
        let Some(md) = desc.members.iter().find(|d| d.object == id).copied() else {
            return Ok(());
        };
        let mut bm = Member::open(txn, &desc, &md)?;
        let Some(slot) = bm.read(txn, rrn)? else {
            return Ok(());
        };
        let lvl = self.trg_level();
        let row = Row {
            event: Event::Read,
            rrn,
            old: Some((&slot.record, &slot.null_map)),
            new: None,
            set: None,
        };
        self.trg.after(txn, &mut bm, &row, lvl)
    }

    /// After a change: the record lock goes to the commit definition, or
    /// is released.
    fn keep_or_unlock(&mut self) {
        let Some((member, k)) = self.locked.take() else {
            return;
        };
        let who = self.holder();
        match &self.cmt {
            Some(c) => c.borrow_mut().hold(member, k.rrn, who),
            None => {
                self.locks
                    .lock()
                    .expect("lock table")
                    .unlock(member, k.rrn, who);
            }
        }
    }

    /// A record just written to `member` stays locked until the cycle
    /// ends.
    fn hold_new(&mut self, member: ObjectId, rrn: u64) {
        let Some(c) = &self.cmt else {
            return;
        };
        let who = self.holder();
        let _ = self
            .locks
            .lock()
            .expect("lock table")
            .lock(member, rrn, who);
        c.borrow_mut().hold(member, rrn, who);
    }

    /// After a commit or rollback: the member is reread, no record is
    /// held, the position stays.
    pub fn after_commit(&mut self, txn: &mut Txn<'_>) -> Result<()> {
        if let Some((member, k)) = self.locked.take() {
            self.locks
                .lock()
                .expect("lock table")
                .unlock(member, k.rrn, self.holder());
        }
        self.member.jrn.commit_cycle = 0;
        self.member.refresh(txn)
    }

    /// The options.
    #[must_use]
    pub fn opts(&self) -> &OpenOpts {
        &self.opts
    }

    /// `OPNQRYF`: reads follow `entries`, keyed over `fmt`'s keys, from
    /// the start.
    pub fn set_plan(&mut self, entries: Vec<PathKey>, fmt: FormatDef) {
        self.plan = Some(entries);
        self.plan_fmt = Some(fmt);
        self.pos = Pos::Start;
    }

    /// Whether reads go by key.
    fn keyed(&self) -> bool {
        self.plan.is_some() || (self.opts.keyed && self.member.attr().key_len > 0)
    }

    /// The format a key argument is encoded for.
    fn key_format(&self) -> usize {
        self.opts
            .record_format
            .and_then(|rf| {
                self.member
                    .file
                    .formats
                    .iter()
                    .position(|f| f.format.name == rf)
            })
            .unwrap_or(0)
    }

    fn format_index_of(&self) -> u16 {
        if self.member.is_multi_format() {
            u16::try_from(self.key_format()).expect("few")
        } else {
            self.member.attr().format
        }
    }

    /// The physical member a record of `format` lives in.
    fn lock_member(&self, format: u16) -> ObjectId {
        if self.member.is_logical() {
            self.member.bases[usize::from(format)].member
        } else {
            self.member.id()
        }
    }

    fn begin(&mut self, txn: &mut Txn<'_>, opcode: &'static str) -> Result<()> {
        if !self.open {
            self.fb.begin(opcode);
            let e = DbError::Closed;
            self.fb.fail(&e);
            return Err(e);
        }
        self.fb.begin(opcode);
        self.member.refresh(txn)?;
        Ok(())
    }

    fn need(&mut self, ok: bool, what: &str) -> Result<()> {
        if ok {
            return Ok(());
        }
        let e = DbError::Definition {
            what: format!("file not open for {what}"),
        };
        self.fb.fail(&e);
        Err(e)
    }

    /// Encode a search argument as a key prefix.
    fn prefix(&self, arg: &KeyArg) -> Result<Vec<u8>> {
        match arg {
            KeyArg::Values(values) => {
                let fmt = self
                    .plan_fmt
                    .as_ref()
                    .unwrap_or(&self.member.file.formats[self.key_format()]);
                if values.len() > fmt.format.keys.len() {
                    return Err(DbError::Definition {
                        what: format!(
                            "{} key fields given, format {} has {}",
                            values.len(),
                            fmt.format.name,
                            fmt.format.keys.len()
                        ),
                    });
                }
                path::values_key(fmt, values)
            }
            KeyArg::Bytes(b) => Ok(b.clone()),
            other => Err(DbError::Definition {
                what: format!("{other:?} is not a key"),
            }),
        }
    }

    /// The records a path entry names: one, or a join format's several.
    fn fetch_all(&self, txn: &mut Txn<'_>, k: &PathKey) -> Result<Vec<Record>> {
        let slots = self.member.read_entries(txn, k)?;
        let fi = if self.member.is_logical() || self.member.is_multi_format() {
            k.format
        } else {
            self.member.attr().format
        };
        let format = self.member.format_at(usize::from(fi)).format.name;
        Ok(slots
            .into_iter()
            .map(|slot| Record {
                format,
                format_index: fi,
                rrn: k.rrn,
                data: slot.record,
                null_map: slot.null_map,
            })
            .collect())
    }

    /// The record of entry `k` a read in this direction gives first; a
    /// join entry's other records wait for the reads that follow.
    fn take(&mut self, txn: &mut Txn<'_>, k: &PathKey, forward: bool) -> Result<Option<Record>> {
        let mut records = self.fetch_all(txn, k)?;
        if records.len() <= 1 {
            self.join = None;
            return Ok(records.pop());
        }
        let at = if forward { 0 } else { records.len() - 1 };
        let r = records[at].clone();
        self.join = Some(JoinCursor {
            entry: k.clone(),
            records,
            at,
        });
        Ok(Some(r))
    }

    /// The next entry in the direction asked, honouring the record
    /// format restriction and skipping records `DYNSLT` omits. A join
    /// entry with several records gives them one read at a time.
    fn step(&mut self, txn: &mut Txn<'_>, forward: bool) -> Result<Option<(PathKey, Record)>> {
        if let Some(c) = &mut self.join
            && matches!(&self.pos, Pos::At(k) if *k == c.entry)
        {
            let next = if forward {
                c.at.checked_add(1).filter(|n| *n < c.records.len())
            } else {
                c.at.checked_sub(1)
            };
            if let Some(n) = next {
                c.at = n;
                return Ok(Some((c.entry.clone(), c.records[n].clone())));
            }
        }
        if self.plan.is_some() {
            return self.step_planned(txn, forward);
        }
        if self.keyed() {
            return self.step_keyed(txn, forward);
        }
        self.step_arrival(txn, forward)
    }

    /// The next entry of an `OPNQRYF` plan from the position; a record
    /// deleted since the plan was made is skipped.
    fn step_planned(
        &mut self,
        txn: &mut Txn<'_>,
        forward: bool,
    ) -> Result<Option<(PathKey, Record)>> {
        let plan = self.plan.clone().expect("planned");
        let n = plan.len();
        let same = |a: &PathKey, b: &PathKey| a.format == b.format && a.rrn == b.rrn;
        let start: Option<usize> = match (&self.pos, forward) {
            (Pos::Start, true) => (n > 0).then_some(0),
            (Pos::Start, false) | (Pos::End, true) => None,
            (Pos::End, false) => n.checked_sub(1),
            (Pos::Before(p), true) => plan.iter().position(|k| k.key.as_slice() >= p.as_slice()),
            (Pos::Before(p), false) => plan.iter().rposition(|k| k.key.as_slice() < p.as_slice()),
            (Pos::After(p), true) => plan
                .iter()
                .position(|k| k.key.as_slice() > p.as_slice() && !k.key.starts_with(p)),
            (Pos::After(p), false) => plan
                .iter()
                .rposition(|k| k.key.starts_with(p) || k.key.as_slice() < p.as_slice()),
            (Pos::At(at), true) => plan
                .iter()
                .position(|k| same(k, at))
                .map(|i| i + 1)
                .filter(|i| *i < n),
            (Pos::At(at), false) => plan
                .iter()
                .position(|k| same(k, at))
                .and_then(|i| i.checked_sub(1)),
        };
        let Some(mut i) = start else {
            return Ok(None);
        };
        loop {
            let k = plan[i].clone();
            self.pos = Pos::At(k.clone());
            if let Some(r) = self.take(txn, &k, forward)? {
                return Ok(Some((k, r)));
            }
            if forward {
                i += 1;
                if i >= n {
                    return Ok(None);
                }
            } else {
                let Some(prev) = i.checked_sub(1) else {
                    return Ok(None);
                };
                i = prev;
            }
        }
    }

    fn step_keyed(
        &mut self,
        txn: &mut Txn<'_>,
        forward: bool,
    ) -> Result<Option<(PathKey, Record)>> {
        let want = self.opts.record_format.map(|_| self.format_index_of());
        let p = self.member.path().ok_or_else(|| DbError::Corrupt {
            what: "keyed open without an access path".into(),
        })?;
        let mut pos = self.pos.clone();
        // A read usually takes the first entry; more once some are skipped.
        let mut n = 1;
        loop {
            let batch = if forward {
                match &pos {
                    Pos::Start => p.scan(txn, Bound::Unbounded, Bound::Unbounded, n)?,
                    Pos::End => Vec::new(),
                    Pos::Before(k) => p.scan(txn, Bound::Included(k), Bound::Unbounded, n)?,
                    Pos::After(k) => p.scan(txn, Bound::Excluded(k), Bound::Unbounded, n)?,
                    Pos::At(k) => p.scan_from(txn, Bound::Excluded(k), n)?,
                }
            } else {
                match &pos {
                    Pos::Start => Vec::new(),
                    Pos::End => p.scan_back(txn, Bound::Unbounded, n)?,
                    Pos::Before(k) => p.scan_back(txn, Bound::Excluded(k), n)?,
                    Pos::After(k) => p.scan_back(txn, Bound::Included(k), n)?,
                    Pos::At(k) => p.scan_back_from(txn, Bound::Excluded(k), n)?,
                }
            };
            n = 8;
            if batch.is_empty() {
                return Ok(None);
            }
            for k in batch {
                pos = Pos::At(k.clone());
                if want.is_some_and(|w| w != k.format) {
                    continue;
                }
                if let Some(r) = self.take(txn, &k, forward)? {
                    return Ok(Some((k, r)));
                }
            }
        }
    }

    /// Slots in the member read in arrival sequence (format 0 of a
    /// logical member).
    fn arrival_slots(&self, txn: &mut Txn<'_>) -> Result<u64> {
        if self.member.is_logical() {
            Ok(Core::load(txn, self.member.bases[0].member)?.attr.slots)
        } else {
            Ok(self.member.attr().slots)
        }
    }

    fn step_arrival(
        &mut self,
        txn: &mut Txn<'_>,
        forward: bool,
    ) -> Result<Option<(PathKey, Record)>> {
        let slots = self.arrival_slots(txn)?;
        let mut rrn = match (&self.pos, forward) {
            (Pos::Start, true) => 1,
            (Pos::Start, false) | (Pos::End, true) => return Ok(None),
            (Pos::End, false) => slots,
            (Pos::Before(_) | Pos::After(_), _) => {
                return Err(DbError::Definition {
                    what: "key positioning on a file opened in arrival sequence".into(),
                });
            }
            (Pos::At(k), true) => k.rrn + 1,
            (Pos::At(k), false) => k.rrn.saturating_sub(1),
        };
        while rrn >= 1 && rrn <= slots {
            let k = PathKey {
                key: Vec::new(),
                format: 0,
                rrn,
            };
            if let Some(r) = self.take(txn, &k, forward)? {
                return Ok(Some((k, r)));
            }
            if forward {
                rrn += 1;
            } else {
                rrn -= 1;
            }
        }
        Ok(None)
    }

    /// Take the record lock when the open allows changes.
    fn take_lock(&mut self, k: &PathKey, lock: bool) -> Result<()> {
        self.unlock();
        let lock = lock || matches!(self.lcklvl(), Some(LckLvl::Cs | LckLvl::All));
        let changes = self.opts.usage.update || self.opts.usage.delete;
        if !changes && self.lcklvl() == Some(LckLvl::All) {
            // A read-only path under `*ALL`: a read lock to the cycle's end.
            return self.lock_read(k);
        }
        if !(lock && changes) {
            return Ok(());
        }
        let member = self.lock_member(k.format);
        let mut table = self.locks.lock().expect("lock table");
        match table.lock(member, k.rrn, self.holder()) {
            Ok(()) => {}
            Err(Refused::Job(holder)) => {
                return Err(DbError::RecordLocked {
                    file: self.member.file.name().to_string(),
                    member: self.member.name().to_string(),
                    rrn: k.rrn,
                    holder: holder.0,
                });
            }
            Err(Refused::SameJob) => {
                return Err(DbError::RecordLockedInJob {
                    file: self.member.file.name().to_string(),
                    member: self.member.name().to_string(),
                    rrn: k.rrn,
                });
            }
        }
        self.locked = Some((member, k.clone()));
        Ok(())
    }

    /// The commit definition's read lock on a record this path read.
    fn lock_read(&mut self, k: &PathKey) -> Result<()> {
        let Some(c) = self.cmt.clone() else {
            return Ok(());
        };
        let member = self.lock_member(k.format);
        match c.borrow_mut().lock_read(member, k.rrn) {
            Ok(()) => Ok(()),
            Err(Refused::Job(holder)) => Err(DbError::RecordLocked {
                file: self.member.file.name().to_string(),
                member: self.member.name().to_string(),
                rrn: k.rrn,
                holder: holder.0,
            }),
            Err(Refused::SameJob) => Err(DbError::RecordLockedInJob {
                file: self.member.file.name().to_string(),
                member: self.member.name().to_string(),
                rrn: k.rrn,
            }),
        }
    }

    /// Release the record lock held, if any; under `LCKLVL(*ALL)` the
    /// commit definition keeps it instead.
    pub fn unlock(&mut self) {
        if self.lcklvl() == Some(LckLvl::All) {
            self.keep_or_unlock();
            return;
        }
        if let Some((member, k)) = self.locked.take() {
            // A record the cycle changed stays locked to its end.
            if self
                .cmt
                .as_ref()
                .is_some_and(|c| c.borrow().holds(member, k.rrn))
            {
                return;
            }
            self.locks
                .lock()
                .expect("lock table")
                .unlock(member, k.rrn, self.holder());
        }
    }

    fn deliver(
        &mut self,
        txn: &mut Txn<'_>,
        found: Option<(PathKey, Record)>,
        lock: bool,
    ) -> Result<Option<Record>> {
        match found {
            None => {
                self.fb.eof = true;
                self.fb.status = status::EOF;
                Ok(None)
            }
            Some((k, r)) => {
                if let Err(e) = self.may_read() {
                    self.fb.fail(&e);
                    return Err(e);
                }
                if let Err(e) = self.take_lock(&k, lock) {
                    self.fb.fail(&e);
                    return Err(e);
                }
                if self.member.is_logical()
                    && self.member.base_read_triggers
                    && !self.trg.quiet_reads
                {
                    if let Err(e) = self.base_read(txn, k.rrn) {
                        self.unlock();
                        self.fb.fail(&e);
                        return Err(e);
                    }
                } else if !self.member.is_logical()
                    && self.member.trgs.is_some()
                    && !self.trg.quiet_reads
                {
                    let lvl = self.trg_level();
                    let row = Row {
                        event: Event::Read,
                        rrn: k.rrn,
                        old: Some((&r.data, &r.null_map)),
                        new: None,
                        set: None,
                    };
                    if let Err(e) = self.trg.after(txn, &mut self.member, &row, lvl) {
                        self.unlock();
                        self.fb.fail(&e);
                        return Err(e);
                    }
                }
                self.fb.rrn = k.rrn;
                self.fb.key.clone_from(&k.key);
                self.fb.format = r.format;
                self.fb.found = true;
                self.last_key = Some(k.key.clone());
                self.pos = Pos::At(k);
                Ok(Some(r))
            }
        }
    }

    /// `SETLL`: position before the first record whose key is at or
    /// above the argument. `%FOUND` when one exists, `%EQUAL` when its
    /// key begins with the argument.
    pub fn setll(&mut self, txn: &mut Txn<'_>, arg: &KeyArg) -> Result<()> {
        self.begin(txn, "SETLL")?;
        self.need(self.opts.usage.input, "input")?;
        match arg {
            KeyArg::Start | KeyArg::LoVal => {
                self.pos = Pos::Start;
                let next = self.peek(txn, true)?;
                self.fb.found = next.is_some();
                // The feedback's RRN is the record positioned before.
                if let Some((k, _)) = next {
                    self.fb.rrn = k.rrn;
                }
            }
            KeyArg::End | KeyArg::HiVal => {
                // Nothing lies at or after the end: not found, as the
                // machine reports it.
                self.pos = Pos::End;
                self.fb.found = false;
                self.fb.equal = false;
            }
            KeyArg::Rrn(n) if self.keyed() => self.setll_rrn_keyed(txn, *n)?,
            KeyArg::Rrn(n) => {
                self.pos = Pos::At(PathKey {
                    key: Vec::new(),
                    format: 0,
                    rrn: n.saturating_sub(1),
                });
                let next = self.peek(txn, true)?;
                self.fb.found = next.is_some();
                self.fb.equal = next.is_some_and(|(k, _)| k.rrn == *n);
            }
            _ => {
                self.need(self.keyed(), "keyed access")?;
                let prefix = self.prefix(arg)?;
                self.pos = Pos::Before(prefix.clone());
                let next = self.peek(txn, true)?;
                self.fb.found = next.is_some();
                self.fb.equal = next.is_some_and(|(k, _)| k.key.starts_with(&prefix));
            }
        }
        self.not_found_status();
        Ok(())
    }

    /// `SETLL`/`SETGT` with no record to read next: status `00012`, as
    /// the machine's RPG file status shows.
    fn not_found_status(&mut self) {
        if !self.fb.found && self.fb.status == status::OK {
            self.fb.status = status::NOT_FOUND;
        }
    }

    /// `SETLL` by RRN on a keyed open: before the record's own entry, so
    /// the next read returns it and reads go on in key order.
    fn setll_rrn_keyed(&mut self, txn: &mut Txn<'_>, rrn: u64) -> Result<()> {
        if self.member.is_logical() {
            let e = DbError::Definition {
                what: "RRN positioning on a keyed logical file".into(),
            };
            self.fb.fail(&e);
            return Err(e);
        }
        let Some(slot) = self.member.read(txn, rrn)?.filter(|s| !s.deleted) else {
            self.fb.found = false;
            self.fb.equal = false;
            return Ok(());
        };
        let entry = PathKey {
            key: self.member.key_of(&slot.record, &slot.null_map)?,
            format: 0,
            rrn,
        };
        self.pos = Pos::At(entry);
        self.pos = match self.step(txn, false)? {
            Some((k, _)) => Pos::At(k),
            None => Pos::Start,
        };
        self.fb.found = true;
        self.fb.equal = true;
        Ok(())
    }

    /// `SETGT`: position after the last record whose key begins with the
    /// argument. `%FOUND` when a record follows.
    pub fn setgt(&mut self, txn: &mut Txn<'_>, arg: &KeyArg) -> Result<()> {
        self.begin(txn, "SETGT")?;
        self.need(self.opts.usage.input, "input")?;
        match arg {
            KeyArg::Start | KeyArg::LoVal => self.pos = Pos::Start,
            KeyArg::End | KeyArg::HiVal => self.pos = Pos::End,
            KeyArg::Rrn(n) => {
                self.need(!self.keyed(), "arrival sequence")?;
                self.pos = Pos::At(PathKey {
                    key: Vec::new(),
                    format: 0,
                    rrn: *n,
                });
            }
            _ => {
                self.need(self.keyed(), "keyed access")?;
                self.pos = Pos::After(self.prefix(arg)?);
            }
        }
        self.fb.found = self.peek(txn, true)?.is_some();
        self.not_found_status();
        Ok(())
    }

    /// The next record without moving.
    fn peek(&mut self, txn: &mut Txn<'_>, forward: bool) -> Result<Option<(PathKey, Record)>> {
        let saved = self.pos.clone();
        let found = self.step(txn, forward);
        self.pos = saved;
        found
    }

    /// `READ`: the next record. `lock` is false for the `(N)` extender.
    pub fn read(&mut self, txn: &mut Txn<'_>, lock: bool) -> Result<Option<Record>> {
        self.begin(txn, "READ")?;
        self.need(self.opts.usage.input, "input")?;
        self.unlock();
        let found = self.step(txn, true)?;
        if found.is_none() {
            self.pos = Pos::End;
        }
        self.deliver(txn, found, lock)
    }

    /// `READP`: the previous record.
    pub fn readp(&mut self, txn: &mut Txn<'_>, lock: bool) -> Result<Option<Record>> {
        self.begin(txn, "READP")?;
        self.need(self.opts.usage.input, "input")?;
        self.unlock();
        let found = self.step(txn, false)?;
        if found.is_none() {
            self.pos = Pos::Start;
        }
        self.deliver(txn, found, lock)
    }

    /// `READE`: the next record whose key begins with the argument, or
    /// with the last record's key when no argument is given.
    pub fn reade(
        &mut self,
        txn: &mut Txn<'_>,
        arg: Option<&KeyArg>,
        lock: bool,
    ) -> Result<Option<Record>> {
        self.begin(txn, "READE")?;
        self.read_equal(txn, arg, lock, true)
    }

    /// `READPE`: like `READE`, backward.
    pub fn readpe(
        &mut self,
        txn: &mut Txn<'_>,
        arg: Option<&KeyArg>,
        lock: bool,
    ) -> Result<Option<Record>> {
        self.begin(txn, "READPE")?;
        self.read_equal(txn, arg, lock, false)
    }

    fn read_equal(
        &mut self,
        txn: &mut Txn<'_>,
        arg: Option<&KeyArg>,
        lock: bool,
        forward: bool,
    ) -> Result<Option<Record>> {
        self.need(self.opts.usage.input, "input")?;
        self.need(self.keyed(), "keyed access")?;
        let prefix = match arg {
            Some(a) => self.prefix(a)?,
            None => self.last_key.clone().ok_or_else(|| DbError::Definition {
                what: "READE without a key needs a record read first".into(),
            })?,
        };
        self.unlock();
        let found = self.peek(txn, forward)?;
        let found = found.filter(|(k, _)| k.key.starts_with(&prefix));
        if found.is_none() {
            // The file is at its end in the reading direction until it is
            // positioned again: a READ after a READE mismatch is end of
            // file on the machine.
            self.pos = if forward { Pos::End } else { Pos::Start };
            self.fb.eof = true;
            self.fb.status = status::EOF;
            return Ok(None);
        }
        self.deliver(txn, found, lock)
    }

    /// `CHAIN`: the record with the key or RRN. Not found leaves the
    /// file positioned where the record would be.
    pub fn chain(&mut self, txn: &mut Txn<'_>, arg: &KeyArg, lock: bool) -> Result<Option<Record>> {
        self.begin(txn, "CHAIN")?;
        self.need(self.opts.usage.input, "input")?;
        // Any read gives up the record held so far.
        self.unlock();
        let found = if let KeyArg::Rrn(n) = arg {
            let k = PathKey {
                key: Vec::new(),
                format: 0,
                rrn: *n,
            };
            let r = if self.member.is_logical() && self.keyed() {
                None
            } else {
                self.take(txn, &k, true)?
            };
            if let Some(r) = r {
                Some((k, r))
            } else {
                self.pos = Pos::At(PathKey {
                    key: Vec::new(),
                    format: 0,
                    rrn: n.saturating_sub(1),
                });
                None
            }
        } else {
            self.need(self.keyed(), "keyed access")?;
            let prefix = self.prefix(arg)?;
            self.pos = Pos::Before(prefix.clone());
            let next = self.step(txn, true)?;
            match next {
                Some((k, r)) if k.key.starts_with(&prefix) => Some((k, r)),
                _ => {
                    self.pos = Pos::Before(prefix);
                    None
                }
            }
        };
        if found.is_none() {
            self.fb.status = status::NOT_FOUND;
            self.fb.found = false;
            return Ok(None);
        }
        self.deliver(txn, found, lock)
    }

    /// `WRITE`: add a record. The position does not move.
    pub fn write(&mut self, txn: &mut Txn<'_>, data: &[u8], null_map: &[u8]) -> Result<u64> {
        self.begin(txn, "WRITE")?;
        self.need(self.opts.usage.output, "output")?;
        if self.opts.inhwrt {
            return Ok(0);
        }
        let r = if self.member.is_logical() {
            self.write_logical(txn, data, null_map)
        } else {
            self.write_physical(txn, data, null_map)
        };
        r.map_err(|e| self.failed(e))
    }

    /// The record read for update, or the error RPG reports as 01221.
    fn current(&mut self) -> Result<(ObjectId, PathKey)> {
        if let Some(l) = &self.locked {
            return Ok(l.clone());
        }
        let e = DbError::NoLockedRecord {
            file: self.member.file.name().to_string(),
        };
        self.fb.fail(&e);
        Err(e)
    }

    /// `UPDATE`: replace the record last read for update.
    pub fn update(&mut self, txn: &mut Txn<'_>, data: &[u8], null_map: &[u8]) -> Result<()> {
        self.begin(txn, "UPDATE")?;
        self.need(self.opts.usage.update, "update")?;
        let (_, k) = self.current()?;
        if self.opts.inhwrt {
            self.unlock();
            self.fb.rrn = k.rrn;
            return Ok(());
        }
        let result = if self.member.is_logical() {
            self.update_logical(txn, k.rrn, data, null_map)
        } else {
            self.update_physical(txn, k.rrn, data, null_map)
        };
        // Before calls due: the record stays held for the resumed update.
        if let Err(DbError::TriggersDue { .. }) = &result {
            return result;
        }
        self.keep_or_unlock();
        self.fb.rrn = k.rrn;
        result.map_err(|e| self.failed(e))
    }

    /// `DELETE`: delete the record last read for update.
    pub fn delete(&mut self, txn: &mut Txn<'_>) -> Result<()> {
        self.begin(txn, "DELETE")?;
        self.need(self.opts.usage.delete, "delete")?;
        let (_, k) = self.current()?;
        if self.opts.inhwrt {
            self.unlock();
            self.fb.rrn = k.rrn;
            return Ok(());
        }
        let result = if self.member.is_logical() {
            self.delete_logical(txn, k.rrn)
        } else {
            self.delete_physical(txn, k.rrn)
        };
        if let Err(DbError::TriggersDue { .. }) = &result {
            return result;
        }
        self.keep_or_unlock();
        self.fb.rrn = k.rrn;
        result.map_err(|e| self.failed(e))
    }

    /// `DELETE` with a key: `CHAIN` then delete.
    pub fn delete_key(&mut self, txn: &mut Txn<'_>, arg: &KeyArg) -> Result<bool> {
        if self.chain(txn, arg, true)?.is_none() {
            return Ok(false);
        }
        self.delete(txn)?;
        Ok(true)
    }

    /// `UNLOCK`: release the record read for update.
    pub fn unlock_op(&mut self, txn: &mut Txn<'_>) -> Result<()> {
        self.begin(txn, "UNLOCK")?;
        self.unlock();
        Ok(())
    }

    /// `FEOD`: force end of data. Nothing is buffered, so nothing to do.
    pub fn feod(&mut self, txn: &mut Txn<'_>) -> Result<()> {
        self.begin(txn, "FEOD")
    }

    /// The value of a field of a record of this file.
    pub fn field(&self, record: &Record, name: &str) -> Result<Value> {
        let fmt = self.member.format_at(usize::from(record.format_index));
        let n = Name::parse(name).map_err(|e| DbError::Definition {
            what: e.to_string(),
        })?;
        let (i, f) = fmt.format.field(&n).ok_or_else(|| DbError::Definition {
            what: format!("format {} has no field {name}", fmt.format.name),
        })?;
        crate::record::read_field(f, &record.data, &record.null_map, fmt.null_index(i))
    }
}

impl FileKind {
    /// Whether records are written here.
    #[must_use]
    pub fn is_physical(self) -> bool {
        matches!(self, Self::Physical | Self::Source)
    }
}
