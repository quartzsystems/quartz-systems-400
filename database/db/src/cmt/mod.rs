// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Commitment control: a commit definition per job, and one per
//! activation group under `CMTSCOPE(*ACTGRP)` (the session keeps them
//! apart). Changes under a definition are journaled with a commit cycle
//! identifier, record locks stay until the cycle ends, and a rollback
//! undoes the cycle from the journal's before images. A savepoint marks
//! each journal's next sequence number; a rollback to it undoes the
//! cycle's entries after the marks and keeps the cycle and its locks.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use jrn::{Filter, Journal, code, dspjrn};
use qsname::Name;
use store::obj::{JobHandle, ObjectId};
use store::txn::Txn;

use crate::error::{DbError, Result};
use crate::file::{FileDesc, MemberEntry};
use crate::journal::undo::{ChangeReport, MemberMap, undo_paused};
use crate::journal::{JrnCtx, cycle_entry};
use crate::member::Member;
use crate::odp::{Holder, Refused, SharedLocks};

/// `LCKLVL`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LckLvl {
    /// `*CHG`: changed records stay locked until the cycle ends.
    #[default]
    Chg,
    /// `*CS`: every record read is locked until the next read; changed
    /// ones until the cycle ends.
    Cs,
    /// `*ALL`: every record read stays locked until the cycle ends.
    All,
}

impl LckLvl {
    /// Parse `*CHG`, `*CS`, `*ALL`.
    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        Some(match word.to_ascii_uppercase().as_str() {
            "*CHG" => Self::Chg,
            "*CS" => Self::Cs,
            "*ALL" => Self::All,
            _ => return None,
        })
    }

    /// The `*NAME`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Chg => "*CHG",
            Self::Cs => "*CS",
            Self::All => "*ALL",
        }
    }
}

/// A job's commit definition, shared with its open data paths.
pub type CommitRef = Rc<RefCell<CommitDef>>;

/// `CMTSCOPE`: whose the commit definition is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CmtScope {
    /// `*JOB`: the job's one definition, reached from every activation
    /// group without one of its own.
    Job,
    /// `*ACTGRP`: the named activation group's own definition.
    ActGrp(String),
}

/// The commit definition.
pub struct CommitDef {
    job: JobHandle,
    lcklvl: LckLvl,
    locks: SharedLocks,
    dft_jrn: Option<ObjectId>,
    /// The open cycle, 0 when none.
    cycle: u64,
    /// Journals the cycle wrote `C BC` to.
    journals: Vec<ObjectId>,
    /// Members changed in the cycle, for the rollback.
    touched: HashMap<(Name, Name, Name), (FileDesc, MemberEntry)>,
    /// Record locks held until the cycle ends, with their holders.
    held: Vec<(ObjectId, u64, Holder)>,
    /// Read locks held until the cycle ends (`*ALL`), the definition's.
    reads: Vec<(ObjectId, u64)>,
    /// Changes made in the cycle.
    changes: u64,
    /// The definition's owner number in the record lock table.
    owner: u64,
    /// Savepoints set in the cycle, oldest first.
    savepoints: Vec<Savepoint>,
    /// The system time of the cycle's first change to a table with a row
    /// begin column (`temporal`).
    systime: Option<crate::temporal::SysTime>,
}

/// A savepoint of the open cycle.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Savepoint {
    name: String,
    unique: bool,
    /// Each journal of the cycle then, with its next sequence number.
    marks: Vec<(ObjectId, u64)>,
}

/// Why a savepoint could not be set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetSavepoint {
    /// Set.
    Set,
    /// One of that name exists and one of the two is `UNIQUE`.
    Exists,
}

impl std::fmt::Debug for CommitDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommitDef")
            .field("job", &self.job)
            .field("lcklvl", &self.lcklvl)
            .field("cycle", &self.cycle)
            .field("changes", &self.changes)
            .field("held", &self.held.len())
            .field("reads", &self.reads.len())
            .finish_non_exhaustive()
    }
}

impl CommitDef {
    /// `STRCMTCTL`.
    #[must_use]
    pub fn new(
        job: JobHandle,
        lcklvl: LckLvl,
        locks: SharedLocks,
        dft_jrn: Option<ObjectId>,
    ) -> Self {
        Self {
            job,
            lcklvl,
            locks,
            dft_jrn,
            cycle: 0,
            journals: Vec::new(),
            touched: HashMap::new(),
            held: Vec::new(),
            reads: Vec::new(),
            changes: 0,
            owner: crate::odp::locks::next_owner(),
            savepoints: Vec::new(),
            systime: None,
        }
    }

    /// The definition's owner number in the record lock table: its
    /// paths hold their records together.
    #[must_use]
    pub fn owner(&self) -> u64 {
        self.owner
    }

    /// `STRCMTCTL` as a shared handle, with `C SC` in the default journal.
    pub fn start(
        txn: &mut Txn<'_>,
        job: JobHandle,
        lcklvl: LckLvl,
        locks: SharedLocks,
        dft_jrn: Option<ObjectId>,
        now: u64,
    ) -> Result<CommitRef> {
        let def = Self::new(job, lcklvl, locks, dft_jrn);
        if let Some(j) = dft_jrn {
            cycle_entry(txn, j, "SC", 0, def.ctx(Some(now)))?;
        }
        Ok(Rc::new(RefCell::new(def)))
    }

    /// The lock level.
    #[must_use]
    pub fn lcklvl(&self) -> LckLvl {
        self.lcklvl
    }

    /// Change the lock level between units of work: refused (false)
    /// while the cycle has changes not committed or rolled back.
    pub fn set_lcklvl(&mut self, lcklvl: LckLvl) -> bool {
        if self.cycle != 0 {
            return false;
        }
        self.lcklvl = lcklvl;
        true
    }

    /// The open cycle, 0 when none.
    #[must_use]
    pub fn cycle(&self) -> u64 {
        self.cycle
    }

    /// Changes made in the open cycle.
    #[must_use]
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// Record locks held for the cycle, with their holders.
    #[must_use]
    pub fn held(&self) -> &[(ObjectId, u64, Holder)] {
        &self.held
    }

    /// Read locks held for the cycle.
    #[must_use]
    pub fn reads(&self) -> &[(ObjectId, u64)] {
        &self.reads
    }

    /// A record read under `*ALL`: read-locked by the definition until
    /// the cycle ends, so no other job changes it meanwhile.
    pub fn lock_read(&mut self, member: ObjectId, rrn: u64) -> std::result::Result<(), Refused> {
        let who = Holder::new(self.job, self.owner);
        if self
            .locks
            .lock()
            .expect("lock table")
            .lock_read(member, rrn, who)?
        {
            self.reads.push((member, rrn));
        }
        Ok(())
    }

    /// Whether the cycle holds a record.
    #[must_use]
    pub fn holds(&self, member: ObjectId, rrn: u64) -> bool {
        self.held.iter().any(|(m, r, _)| *m == member && *r == rrn)
    }

    fn ctx(&self, now: Option<u64>) -> JrnCtx {
        JrnCtx {
            job: self.job,
            commit_cycle: self.cycle,
            now,
            rollback: false,
            applied: false,
        }
    }

    /// A change to `m` is about to happen: open the cycle if none is,
    /// write `C BC` to the member's journal on its first change, and
    /// return the cycle identifier the change is journaled under.
    pub fn begin_change(&mut self, txn: &mut Txn<'_>, m: &Member) -> Result<u64> {
        let journal = m.file.attr.journal;
        if journal.is_none() {
            return Err(DbError::CommitNeedsJournal {
                file: m.file.name().to_string(),
            });
        }
        if self.cycle == 0 {
            self.cycle = Journal::load(txn, journal)?.attr.next_seq;
        }
        if !self.journals.contains(&journal) {
            cycle_entry(txn, journal, "BC", self.cycle, self.ctx(m.jrn.now))?;
            self.journals.push(journal);
        }
        let entry = m
            .file
            .members
            .iter()
            .find(|e| e.object == m.id())
            .copied()
            .ok_or_else(|| DbError::MemberNotFound {
                file: m.file.name().to_string(),
                member: m.name().to_string(),
            })?;
        self.touched
            .entry((m.file.library_name, m.file.name(), m.name()))
            .or_insert_with(|| (m.file.clone(), entry));
        self.changes += 1;
        Ok(self.cycle)
    }

    /// The cycle's system time: `first` the first time it is asked for.
    pub fn system_time(
        &mut self,
        first: impl FnOnce() -> crate::temporal::SysTime,
    ) -> crate::temporal::SysTime {
        *self.systime.get_or_insert_with(first)
    }

    /// Keep a record lock `who` holds until the cycle ends.
    pub fn hold(&mut self, member: ObjectId, rrn: u64, who: Holder) {
        if !self.holds(member, rrn) {
            self.held.push((member, rrn, who));
        }
    }

    fn release_locks(&mut self) {
        // The next cycle takes a system time of its own.
        self.systime = None;
        let mut table = self.locks.lock().expect("lock table");
        for (member, rrn, who) in self.held.drain(..) {
            table.unlock(member, rrn, who);
        }
        let reader = Holder::new(self.job, self.owner);
        for (member, rrn) in self.reads.drain(..) {
            table.unlock_read(member, rrn, reader);
        }
    }

    fn close_cycle(&mut self, txn: &mut Txn<'_>, kind: &str, now: Option<u64>) -> Result<u64> {
        let cycle = self.cycle;
        let ctx = self.ctx(now);
        for j in std::mem::take(&mut self.journals) {
            cycle_entry(txn, j, kind, cycle, ctx)?;
        }
        self.release_locks();
        self.touched.clear();
        self.savepoints.clear();
        self.cycle = 0;
        self.changes = 0;
        Ok(cycle)
    }

    /// `COMMIT`: `C CM` to every journal of the cycle, locks released.
    /// Returns the cycle committed, 0 when none was open.
    pub fn commit(&mut self, txn: &mut Txn<'_>, now: Option<u64>) -> Result<u64> {
        if self.cycle == 0 {
            self.release_locks();
            return Ok(0);
        }
        self.close_cycle(txn, "CM", now)
    }

    /// `ROLLBACK`: undo the cycle from its journal entries newest first,
    /// then `C RB`.
    pub fn rollback(&mut self, txn: &mut Txn<'_>, now: Option<u64>) -> Result<ChangeReport> {
        self.rollback_paused(txn, now, &mut crate::no_pause)
    }

    /// [`Self::rollback`] that pauses between batches of changes undone,
    /// the cycle's record locks held throughout. A cycle left part undone
    /// (a crash) is rolled back the rest of the way at the next IPL: the
    /// undoing entries are the cycle's, and undone in turn.
    pub fn rollback_paused(
        &mut self,
        txn: &mut Txn<'_>,
        now: Option<u64>,
        pause: crate::Pause<'_>,
    ) -> Result<ChangeReport> {
        if self.cycle == 0 {
            self.release_locks();
            return Ok(ChangeReport::default());
        }
        let cycle = self.cycle;
        let mut each = Vec::new();
        for j in &self.journals {
            let f = Filter {
                commit_cycle: Some(cycle),
                codes: vec![code::RECORD],
                ..Filter::default()
            };
            each.push(dspjrn(txn, *j, &f)?);
        }
        let entries = merge(each);
        let map: MemberMap = self.touched.clone();
        let ctx = JrnCtx {
            rollback: true,
            ..self.ctx(now)
        };
        let report = undo_paused(txn, &entries, &map, ctx, pause)?;
        self.close_cycle(txn, "RB", now)?;
        Ok(report)
    }

    /// `SAVEPOINT name [UNIQUE]`: one of the same name not `UNIQUE` is
    /// replaced.
    pub fn set_savepoint(
        &mut self,
        txn: &mut Txn<'_>,
        name: &str,
        unique: bool,
    ) -> Result<SetSavepoint> {
        if let Some(i) = self.savepoints.iter().position(|s| s.name == name) {
            if unique || self.savepoints[i].unique {
                return Ok(SetSavepoint::Exists);
            }
            self.savepoints.remove(i);
        }
        self.nest_savepoint(txn, name, unique)?;
        Ok(SetSavepoint::Set)
    }

    /// A savepoint over any of the same name (an `ATOMIC` compound in a
    /// routine that calls itself): the names find the latest.
    pub fn nest_savepoint(&mut self, txn: &mut Txn<'_>, name: &str, unique: bool) -> Result<()> {
        let marks = self.marks(txn)?;
        self.savepoints.push(Savepoint {
            name: name.to_string(),
            unique,
            marks,
        });
        Ok(())
    }

    fn marks(&self, txn: &mut Txn<'_>) -> Result<Vec<(ObjectId, u64)>> {
        let mut marks = Vec::with_capacity(self.journals.len());
        for &j in &self.journals {
            marks.push((j, Journal::load(txn, j)?.attr.next_seq));
        }
        Ok(marks)
    }

    /// Whether any savepoint is set.
    #[must_use]
    pub fn has_savepoints(&self) -> bool {
        !self.savepoints.is_empty()
    }

    /// `RELEASE SAVEPOINT name`: it and every later one go; false when
    /// there is none of that name.
    pub fn release_savepoint(&mut self, name: &str) -> bool {
        match self.savepoints.iter().rposition(|s| s.name == name) {
            Some(i) => {
                self.savepoints.truncate(i);
                true
            }
            None => false,
        }
    }

    /// `ROLLBACK TO SAVEPOINT [name]` (the latest without one): the
    /// cycle's changes since it undone newest first, later savepoints
    /// released; it stays, and so do the cycle and its locks. `None`
    /// when there is no such savepoint.
    pub fn rollback_to_savepoint(
        &mut self,
        txn: &mut Txn<'_>,
        name: Option<&str>,
        now: Option<u64>,
        pause: crate::Pause<'_>,
    ) -> Result<Option<ChangeReport>> {
        let at = match name {
            Some(n) => self.savepoints.iter().rposition(|s| s.name == n),
            None => self.savepoints.len().checked_sub(1),
        };
        let Some(at) = at else { return Ok(None) };
        self.savepoints.truncate(at + 1);
        if self.cycle == 0 {
            return Ok(Some(ChangeReport::default()));
        }
        let marks = self.savepoints[at].marks.clone();
        let mut each = Vec::new();
        for j in &self.journals {
            let from = marks.iter().find(|(m, _)| m == j).map(|(_, s)| *s);
            let f = Filter {
                commit_cycle: Some(self.cycle),
                codes: vec![code::RECORD],
                from_seq: from,
                ..Filter::default()
            };
            each.push(dspjrn(txn, *j, &f)?);
        }
        let entries = merge(each);
        let map: MemberMap = self.touched.clone();
        let ctx = JrnCtx {
            rollback: true,
            ..self.ctx(now)
        };
        let report = undo_paused(txn, &entries, &map, ctx, pause)?;
        // The savepoint now marks the end of the undoing entries: a
        // second rollback to it has nothing to undo, while one to an
        // earlier savepoint undoes the changes and their undoing alike.
        self.savepoints[at].marks = self.marks(txn)?;
        Ok(Some(report))
    }

    /// `ENDCMTCTL`: an open cycle is rolled back first.
    pub fn end(&mut self, txn: &mut Txn<'_>, now: Option<u64>) -> Result<ChangeReport> {
        let r = self.rollback(txn, now)?;
        let _ = self.dft_jrn;
        Ok(r)
    }
}

/// The entries of several journals in one order: each journal's in its
/// sequence (the undoing of a rollback to a savepoint may carry an
/// earlier time than the changes it undid), the journals interleaved
/// by time.
fn merge(each: Vec<Vec<jrn::Entry>>) -> Vec<jrn::Entry> {
    let mut lists: Vec<std::collections::VecDeque<jrn::Entry>> =
        each.into_iter().map(Into::into).collect();
    let mut out = Vec::new();
    loop {
        let next = lists
            .iter()
            .enumerate()
            .filter_map(|(i, l)| l.front().map(|e| (e.time, e.micros, i)))
            .min();
        let Some((_, _, i)) = next else { break };
        out.extend(lists[i].pop_front());
    }
    out
}
