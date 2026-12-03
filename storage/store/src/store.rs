// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The store: an ASP with a page cache, a WAL, transactions, checkpoints
//! and recovery.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use blockdev::BlockDev;
use tracing::{info, warn};

use crate::asp::mirror::{Resume, ResumeJournal, ResumeProgress};
use crate::asp::unit::UnitState;
use crate::asp::{Asp, FormatParams, UnitEvent, UnitInfo};
use crate::cache::{CacheStats, PageCache};
use crate::group::{self, Group};
use crate::obj::ObjectId;
use crate::obj::guard::Guard;
use crate::obj::lock::LockTable;
use crate::page::pager::PageNo;
use crate::page::{PAGE_SIZE, Page, PageType};
use crate::txn::Txn;
use crate::wal::Wal;
use crate::wal::record::WalRecord;
use crate::{Result, StoreError};

mod ifs;
mod parity;

/// The most pages one write of a commit carries.
const MAX_RUN: usize = 256;

/// Tunables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreConfig {
    /// Page cache size in pages. 65536 pages is 256 MiB.
    pub cache_pages: usize,
    /// Checkpoint after this many transactions.
    pub checkpoint_txns: u64,
    /// Checkpoint when this many seconds have passed (`tick`).
    pub checkpoint_secs: u64,
}

impl Default for StoreConfig {
    fn default() -> Self {
        Self {
            cache_pages: 65536,
            checkpoint_txns: 256,
            checkpoint_secs: 30,
        }
    }
}

/// What recovery did at open.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Recovery {
    /// Transactions replayed from the WAL.
    pub replayed: u64,
    /// Superblock generation found.
    pub generation: u64,
    /// What `open` found out about the units.
    pub events: Vec<UnitEvent>,
}

/// Counters since open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StoreStats {
    /// Transactions committed.
    pub commits: u64,
    /// Transactions aborted.
    pub aborts: u64,
    /// Checkpoints taken.
    pub checkpoints: u64,
    /// WAL pages written.
    pub wal_pages: u64,
    /// Page images logged.
    pub images: u64,
    /// Patches logged.
    pub patches: u64,
    /// The cache's counters.
    pub cache: CacheStats,
}

/// An open store.
pub struct Store {
    asp: Asp,
    cache: PageCache,
    wal: Wal,
    config: StoreConfig,
    next_txn: u64,
    objdir_root: Option<PageNo>,
    next_serial: u64,
    /// Pages imaged in the WAL since the last checkpoint.
    imaged: HashSet<PageNo>,
    txns_since_checkpoint: u64,
    last_checkpoint_at: u64,
    broken: Option<&'static str>,
    /// Reclaim storage's exclusive mode: `begin` refuses until released.
    quiesced: bool,
    stats: StoreStats,
    locks: LockTable,
    guard: Option<Arc<dyn Guard>>,
    watcher: Option<Arc<dyn crate::obj::watch::Watcher>>,
    /// Header pages found in the object directory with this root.
    headers: (Option<PageNo>, HashMap<ObjectId, PageNo>),
    /// The open group commit, if any (`begin_group`).
    group: Option<Group>,
    /// The IFS volume's smallest growth and smallest creation, pages.
    ifs_limits: (u64, u64),
    /// Counters' values drawn by transactions that may not commit, kept
    /// in memory only so an aborted one does not give them back.
    drawn: HashMap<ObjectId, i128>,
}

impl Store {
    /// Format the units and open the new store.
    pub fn format(
        devs: Vec<Box<dyn BlockDev>>,
        params: &FormatParams,
        config: StoreConfig,
    ) -> Result<Self> {
        let asp = Asp::format(devs, params)?;
        let mut s = Self::from_asp(asp, config);
        s.last_checkpoint_at = params.now;
        Ok(s)
    }

    /// Open the units, replay the WAL, checkpoint.
    pub fn open(devs: Vec<Box<dyn BlockDev>>, config: StoreConfig) -> Result<(Self, Recovery)> {
        let (asp, events) = Asp::open(devs)?;
        let mut s = Self::from_asp(asp, config);
        let generation = s.asp.superblock().generation;
        let records = s.wal.scan(s.asp.io())?;
        let replayed = records.len() as u64;
        for found in records {
            let r = WalRecord::decode(&found.payload)?;
            if r.txn != found.txn {
                return Err(StoreError::Corrupt {
                    page: 0,
                    what: format!("WAL record {} carries transaction {}", found.txn, r.txn),
                });
            }
            s.replay(&r)?;
            s.next_txn = r.txn + 1;
        }
        if replayed > 0 {
            info!("store: replayed {replayed} transaction(s) from the WAL");
        }
        s.checkpoint()?;
        Ok((
            s,
            Recovery {
                replayed,
                generation,
                events,
            },
        ))
    }

    /// Add an unprotected unit to the ASP and publish it.
    pub fn add_unit(
        &mut self,
        dev: Box<dyn BlockDev>,
        unit_uuid: [u8; 16],
        serial: &str,
    ) -> Result<u16> {
        self.check()?;
        let unit = self.asp.add_unit(dev, unit_uuid, serial)?;
        self.checkpoint()?;
        Ok(unit)
    }

    /// Remove the unit of the last span, which must be unprotected:
    /// everything on it is moved to the other units first. Each step
    /// is checkpointed; the device is wiped only once the table without
    /// it is durable.
    pub fn remove_unit(&mut self, unit: u16) -> Result<Box<dyn BlockDev>> {
        self.check()?;
        self.not_parity(unit)?;
        self.asp.check_removable(unit)?;
        self.drain_unit(unit)?;
        let removed = self.asp.remove_unit(unit);
        if removed.is_err() {
            let _ = self.asp.exclude_unit(unit, false);
        }
        let dev = removed?;
        self.checkpoint()?;
        crate::asp::wipe_unit(dev.as_ref())?;
        Ok(dev)
    }

    /// The unit table with usage and attachment.
    #[must_use]
    pub fn units(&self) -> Vec<UnitInfo> {
        self.asp.units()
    }

    /// Pair a unit with a new device and publish the pair; the new half
    /// is resuming until [`resume_step`](Self::resume_step) finishes.
    pub fn start_mirror(
        &mut self,
        unit: u16,
        dev: Box<dyn BlockDev>,
        unit_uuid: [u8; 16],
        serial: &str,
    ) -> Result<u16> {
        self.check()?;
        self.not_parity(unit)?;
        let new = self.asp.start_mirror(unit, dev, unit_uuid, serial)?;
        self.checkpoint()?;
        Ok(new)
    }

    /// Dissolve a pair, keeping `keep`.
    pub fn stop_mirror(&mut self, keep: u16) -> Result<Option<Box<dyn BlockDev>>> {
        self.check()?;
        let dev = self.asp.stop_mirror(keep)?;
        self.checkpoint()?;
        Ok(dev)
    }

    /// Stop writing to a half.
    pub fn suspend_unit(&mut self, unit: u16) -> Result<()> {
        self.check()?;
        self.asp.suspend(unit)?;
        self.checkpoint()
    }

    /// Begin, or continue, bringing a half back in step.
    pub fn resume_unit(&mut self, unit: u16, journal: &mut dyn ResumeJournal) -> Result<Resume> {
        self.check()?;
        let r = self.asp.resume(unit, journal)?;
        self.checkpoint()?;
        Ok(r)
    }

    /// Whether the journal holds a background resume of `unit`: one an
    /// operator started, which goes on with the system up after a power
    /// down or a crash, unlike the synchronization start mirrored
    /// protection leaves to the IPL.
    pub fn resume_in_background(&self, unit: u16, journal: &mut dyn ResumeJournal) -> bool {
        self.asp
            .superblock()
            .units
            .get(usize::from(unit))
            .and_then(|e| journal.load(e.unit_uuid))
            .is_some_and(|s| s.background)
    }

    /// Copy up to `budget` chunks for a resume; publishes the half as
    /// active when the copy completes.
    pub fn resume_step(
        &mut self,
        resume: &mut Resume,
        journal: &mut dyn ResumeJournal,
        budget: u64,
    ) -> Result<ResumeProgress> {
        self.check()?;
        let progress = self.asp.resume_step(resume, journal, budget)?;
        if progress.complete {
            self.checkpoint()?;
        }
        Ok(progress)
    }

    /// Put a new device in the place of a missing or failed half.
    pub fn replace_unit(
        &mut self,
        unit: u16,
        dev: Box<dyn BlockDev>,
        unit_uuid: [u8; 16],
        serial: &str,
    ) -> Result<()> {
        self.check()?;
        if self.asp.parity_set_of(unit).is_some() {
            self.asp.replace_parity_unit(unit, dev, unit_uuid, serial)?;
        } else {
            self.asp.replace_unit(unit, dev, unit_uuid, serial)?;
        }
        self.checkpoint()
    }

    /// The hot spares.
    #[must_use]
    pub fn hot_spares(&self) -> Vec<crate::asp::spare::SpareInfo> {
        self.asp.hot_spares()
    }

    /// Make a blank disk a hot spare.
    pub fn start_hot_spare(&mut self, dev: Box<dyn BlockDev>, unit_uuid: [u8; 16]) -> Result<()> {
        self.check()?;
        self.asp.start_hot_spare(dev, unit_uuid)?;
        self.checkpoint()
    }

    /// Stop holding a hot spare; the device it had, wiped.
    pub fn stop_hot_spare(&mut self, unit_uuid: &[u8; 16]) -> Result<Option<Box<dyn BlockDev>>> {
        self.check()?;
        let dev = self.asp.stop_hot_spare(unit_uuid)?;
        self.checkpoint()?;
        if let Some(d) = &dev {
            crate::asp::wipe_unit(d.as_ref())?;
        }
        Ok(dev)
    }

    /// Put a hot spare in the place of every failed unit one fits: a
    /// parity member is rebuilt by the parity work, a mirrored half
    /// comes back resuming and the caller resumes it. `serial_of` names
    /// a spare's serial number from its UUID (the hardware knows it).
    pub fn use_hot_spares(
        &mut self,
        serial_of: &dyn Fn(&[u8; 16]) -> String,
    ) -> Result<Vec<crate::asp::spare::SpareUsed>> {
        let mut used = Vec::new();
        if self.asp.hot_spares().iter().all(|s| !s.attached) {
            return Ok(used);
        }
        self.check()?;
        for f in self.asp.failed_units() {
            let Some((uuid, dev)) = self.asp.take_spare(f.need) else {
                continue;
            };
            let serial = serial_of(&uuid);
            if f.parity {
                self.asp.replace_parity_unit(f.unit, dev, uuid, &serial)?;
            } else {
                self.asp.replace_unit(f.unit, dev, uuid, &serial)?;
            }
            tracing::warn!("asp: hot spare took the place of failed unit {}", f.unit);
            used.push(crate::asp::spare::SpareUsed {
                unit: f.unit,
                unit_uuid: uuid,
                parity: f.parity,
            });
        }
        if !used.is_empty() {
            self.checkpoint()?;
        }
        Ok(used)
    }

    /// A page of one physical unit, as it is on the device.
    pub fn read_unit_page(&mut self, unit: u16, lba: u64) -> Result<Vec<u8>> {
        if unit >= self.asp.io().unit_count() {
            return Err(StoreError::UnitMissing {
                unit,
                what: "no such unit".into(),
            });
        }
        let page = self.asp.io().read_unit_page(unit, lba)?;
        Ok(page.bytes().to_vec())
    }

    /// An object's header page.
    pub fn object_header_page(&mut self, id: ObjectId) -> Result<Vec<u8>> {
        let mut t = self.begin()?;
        let page = crate::obj::dir::header_page(&mut t, id)?;
        let p = crate::page::pager::Pager::read(&mut t, page)?;
        t.abort();
        Ok(p.bytes().to_vec())
    }

    /// A unit's state now.
    #[must_use]
    pub fn unit_state(&self, unit: u16) -> UnitState {
        self.asp.unit_state(unit)
    }

    /// Events the I/O layer logged since the last call: pages rewritten
    /// from a mirror, halves taken out of service.
    pub fn drain_io_events(&mut self) -> Vec<crate::asp::io::IoEvent> {
        let mut events = self.asp.io().drain_events();
        events.extend(self.asp_mut().drain_parity_events());
        events
    }

    fn from_asp(asp: Asp, config: StoreConfig) -> Self {
        let sb = asp.superblock();
        let wal = Wal {
            start: sb.wal_start,
            pages: sb.wal_pages,
            head: sb.wal_head,
            tail: sb.wal_tail,
        };
        Self {
            cache: PageCache::new(config.cache_pages),
            wal,
            config,
            next_txn: sb.last_txn + 1,
            objdir_root: sb.objdir_root,
            next_serial: sb.next_serial,
            imaged: HashSet::new(),
            txns_since_checkpoint: 0,
            last_checkpoint_at: 0,
            broken: None,
            quiesced: false,
            stats: StoreStats::default(),
            locks: LockTable::default(),
            guard: None,
            watcher: None,
            headers: (None, HashMap::new()),
            drawn: HashMap::new(),
            group: None,
            ifs_limits: (
                crate::asp::ifs::ops::MIN_GROW,
                crate::asp::ifs::ops::CREATE_MIN,
            ),
            asp,
        }
    }

    /// Redo one committed transaction.
    fn replay(&mut self, r: &WalRecord) -> Result<()> {
        let alloc = self.asp.allocator_mut();
        for e in &r.allocs {
            alloc.replay_alloc(*e)?;
        }
        for e in &r.frees {
            alloc.replay_free(*e)?;
        }
        for (owner, root) in &r.roots {
            self.set_root(*owner, *root)?;
        }
        for (pno, image) in &r.images {
            let mut page = Page::from_bytes(image);
            page.verify(*pno)?;
            self.asp.io().write_raw(*pno, &mut page)?;
        }
        for p in &r.patches {
            let mut page = self.asp.io().read_page(p.page)?;
            let t = page.trailer();
            let at = usize::from(p.offset);
            page.body_mut()[at..at + p.bytes.len()].copy_from_slice(&p.bytes);
            page.seal(
                PageType::from_u16(t.page_type).unwrap_or(PageType::ObjectData),
                t.owner,
                r.txn,
            );
            self.asp.io().write_raw(p.page, &mut page)?;
        }
        self.next_serial = r.next_serial;
        Ok(())
    }

    fn set_root(&mut self, owner: ObjectId, root: Option<PageNo>) -> Result<()> {
        if !owner.is_none() {
            return Err(StoreError::Corrupt {
                page: root.unwrap_or(0),
                what: format!(
                    "root published for {owner}; only the object directory has a WAL root"
                ),
            });
        }
        self.objdir_root = root;
        Ok(())
    }

    /// The ID the next transaction begun gets.
    pub(crate) fn next_txn_id(&self) -> u64 {
        self.next_txn
    }

    pub(crate) fn check(&self) -> Result<()> {
        match self.broken {
            Some(op) => Err(StoreError::Broken { op }),
            None => Ok(()),
        }
    }

    /// Start a transaction. Refused while the store is quiesced.
    pub fn begin(&mut self) -> Result<Txn<'_>> {
        if self.quiesced {
            return Err(StoreError::Quiesced);
        }
        self.begin_exclusive()
    }

    /// Start a transaction for the one that quiesced the store.
    pub(crate) fn begin_exclusive(&mut self) -> Result<Txn<'_>> {
        self.check()?;
        let id = self.next_txn;
        Ok(Txn::new(self, id))
    }

    /// Enter the exclusive mode reclaim storage needs: from here until
    /// `release`, `begin` fails with `Quiesced`. Refused with `Busy`
    /// while any job holds an object lock, since a rebuild under an
    /// open path or a held object would pull the ground from under it.
    /// `reclaim` calls this itself; the storage service calls it ahead
    /// of time to hold the jobs' requests back while it prepares.
    pub fn quiesce(&mut self) -> Result<()> {
        self.check()?;
        let objects = self.locks.locked_objects().len();
        if objects > 0 {
            return Err(StoreError::Busy { objects });
        }
        self.quiesced = true;
        Ok(())
    }

    /// Leave the exclusive mode.
    pub fn release(&mut self) {
        self.quiesced = false;
    }

    /// Whether the store is in the exclusive mode.
    #[must_use]
    pub fn is_quiesced(&self) -> bool {
        self.quiesced
    }

    /// Commit: write the transaction's new pages, log the record, then
    /// apply the in-place pages. In an open group the record joins the
    /// group's and the in-place pages wait for it.
    pub(crate) fn commit(
        &mut self,
        record: &WalRecord,
        fresh: Vec<(PageNo, Page)>,
        sealed: Vec<(PageNo, Page)>,
    ) -> Result<()> {
        self.check()?;
        let mut fresh = fresh;
        if let Err(e) = self.write_runs(&mut fresh) {
            self.broken = Some("page write");
            return Err(e);
        }
        for (pno, page) in fresh {
            self.cache.insert(pno, page);
        }
        if self.joins_group(record)? {
            let g = self.group.as_mut().expect("joined");
            g.merge(record);
            for (pno, page) in sealed {
                self.cache.insert(pno, page.clone());
                self.imaged.insert(pno);
                g.held.insert(pno, page);
            }
        } else {
            self.append(record)?;
            let mut sealed = sealed;
            if let Err(e) = self.write_runs(&mut sealed) {
                self.broken = Some("in-place write");
                return Err(e);
            }
            for (pno, page) in sealed {
                self.cache.insert(pno, page);
                self.imaged.insert(pno);
            }
        }
        self.stats.images += record.images.len() as u64;
        self.stats.patches += record.patches.len() as u64;
        for (owner, root) in &record.roots {
            self.set_root(*owner, *root)?;
        }
        self.next_serial = record.next_serial;
        self.next_txn = record.txn + 1;
        self.txns_since_checkpoint += 1;
        self.stats.commits += 1;
        if self.group.is_none() {
            self.checkpoint_due()?;
        }
        Ok(())
    }

    /// Log `record` and make it durable.
    fn append(&mut self, record: &WalRecord) -> Result<()> {
        let payload = record.encode()?;
        let pages = Wal::pages_for(payload.len());
        if pages > self.wal.pages {
            return Err(StoreError::TxnTooLarge {
                bytes: payload.len(),
                ring_bytes: usize::try_from(self.wal.pages).unwrap_or(usize::MAX)
                    * crate::wal::PAYLOAD,
            });
        }
        if pages > self.wal.free() {
            // The ring is full: make room. The transaction's own frees
            // are pending and would be released too early if the commit
            // failed afterwards, so any failure from here on is fatal.
            self.checkpoint()?;
        }
        if let Err(e) = self.wal.append(self.asp.io(), record.txn, &payload) {
            self.broken = Some("WAL write");
            return Err(e);
        }
        self.stats.wal_pages += pages;
        Ok(())
    }

    /// Checkpoint when enough transactions or WAL pages piled up.
    fn checkpoint_due(&mut self) -> Result<()> {
        if self.txns_since_checkpoint >= self.config.checkpoint_txns
            || self.wal.free() < self.wal.pages / 2
        {
            self.checkpoint()?;
        }
        Ok(())
    }

    /// Whether `record` joins the open group. When it does not fit, the
    /// group is flushed first, so a record logged alone stays in order.
    fn joins_group(&mut self, record: &WalRecord) -> Result<bool> {
        let room = |s: &Self| {
            usize::try_from(s.wal.free().min(group::MAX_PAGES)).unwrap_or(0) * crate::wal::PAYLOAD
        };
        let Some(g) = &self.group else {
            return Ok(false);
        };
        if g.fits(record, room(self)) {
            return Ok(true);
        }
        self.flush_group()?;
        Ok(self
            .group
            .as_ref()
            .is_some_and(|g| g.fits(record, room(self))))
    }

    /// Open a group commit: until `end_group`, transactions commit
    /// without a flush of their own and become durable together. Nothing
    /// a group committed may be reported done before `end_group`.
    pub fn begin_group(&mut self) {
        if self.group.is_none() {
            self.group = Some(Group::default());
        }
    }

    /// Make the group's transactions durable and close it.
    pub fn end_group(&mut self) -> Result<()> {
        let r = self.flush_group();
        self.group = None;
        r?;
        self.checkpoint_due()
    }

    /// Log the group's merged record, then write its in-place pages.
    fn flush_group(&mut self) -> Result<()> {
        let Some(g) = self.group.as_mut() else {
            return Ok(());
        };
        let Some(record) = g.record.take() else {
            return Ok(());
        };
        let mut held: Vec<(PageNo, Page)> = std::mem::take(&mut g.held).into_iter().collect();
        self.append(&record)?;
        if let Err(e) = self.write_runs(&mut held) {
            self.broken = Some("in-place write");
            return Err(e);
        }
        Ok(())
    }

    /// Write `pages` sorted by number, each run of consecutive pages on
    /// one unit in a single write.
    fn write_runs(&mut self, pages: &mut [(PageNo, Page)]) -> Result<()> {
        pages.sort_unstable_by_key(|(p, _)| *p);
        let mut at = 0;
        while at < pages.len() {
            let first = pages[at].0;
            let span = self.asp.layout().locate(first).map(|(s, _)| s);
            let mut end = at + 1;
            while end < pages.len()
                && end - at < MAX_RUN
                && pages[end].0 == first + (end - at) as u64
                && self.asp.layout().locate(pages[end].0).map(|(s, _)| s) == span
            {
                end += 1;
            }
            if end - at == 1 {
                self.asp.io().write_raw(first, &mut pages[at].1)?;
            } else {
                let mut buf = blockdev::AlignedBuf::new(end - at);
                for (i, (_, page)) in pages[at..end].iter().enumerate() {
                    buf[i * PAGE_SIZE..(i + 1) * PAGE_SIZE].copy_from_slice(page.bytes());
                }
                self.asp.io().write_bytes(first, &buf)?;
            }
            at = end;
        }
        Ok(())
    }

    /// The header page of `id` found earlier under directory `root`.
    pub(crate) fn header_cached(&self, root: Option<PageNo>, id: ObjectId) -> Option<PageNo> {
        if self.headers.0 != root {
            return None;
        }
        self.headers.1.get(&id).copied()
    }

    /// Remember the header page of `id` under directory `root`.
    pub(crate) fn header_found(&mut self, root: Option<PageNo>, id: ObjectId, page: PageNo) {
        if self.headers.0 != root || self.headers.1.len() >= 4096 {
            self.headers.1.clear();
            self.headers.0 = root;
        }
        self.headers.1.insert(id, page);
    }

    /// Forget every remembered header page: the directory changed.
    pub(crate) fn headers_changed(&mut self) {
        self.headers.1.clear();
    }

    /// Commit a transaction that changed nothing: no WAL record.
    pub(crate) fn commit_empty(&mut self) -> Result<()> {
        self.check()?;
        self.stats.commits += 1;
        Ok(())
    }

    pub(crate) fn note_abort(&mut self) {
        self.stats.aborts += 1;
    }

    /// Write the allocator's tree, the superblock, and advance the WAL
    /// tail past every committed transaction.
    pub fn checkpoint(&mut self) -> Result<()> {
        self.check()?;
        // A group's record goes first: the superblock is to describe it.
        self.flush_group()?;
        let sb = self.asp.superblock_mut();
        sb.objdir_root = self.objdir_root;
        sb.next_serial = self.next_serial;
        sb.last_txn = self.next_txn - 1;
        sb.wal_head = self.wal.head;
        sb.wal_tail = self.wal.head;
        if let Err(e) = self.asp.checkpoint() {
            self.broken = Some("checkpoint");
            warn!("store: checkpoint failed: {e}");
            return Err(e);
        }
        self.wal.tail = self.wal.head;
        self.imaged.clear();
        self.txns_since_checkpoint = 0;
        self.stats.checkpoints += 1;
        Ok(())
    }

    /// Time-based checkpoint: `now` in seconds. Returns whether one ran.
    pub fn tick(&mut self, now: u64) -> Result<bool> {
        if self.txns_since_checkpoint > 0
            && now.saturating_sub(self.last_checkpoint_at) >= self.config.checkpoint_secs
        {
            self.checkpoint()?;
            self.last_checkpoint_at = now;
            return Ok(true);
        }
        if self.txns_since_checkpoint == 0 {
            self.last_checkpoint_at = now;
        }
        Ok(false)
    }

    /// Checkpoint and close.
    pub fn close(mut self) -> Result<()> {
        self.checkpoint()
    }

    /// A page, from the cache or the units.
    pub fn read_page(&mut self, pno: PageNo) -> Result<Page> {
        if let Some(p) = self.group.as_ref().and_then(|g| g.held.get(&pno)) {
            return Ok(p.clone());
        }
        if let Some(p) = self.cache.get(pno) {
            return Ok(p);
        }
        let p = self.asp.io().read_page(pno)?;
        self.cache.insert(pno, p.clone());
        Ok(p)
    }

    pub(crate) fn write_page(
        &mut self,
        pno: PageNo,
        page: &mut Page,
        kind: PageType,
        owner: ObjectId,
        generation: u64,
    ) -> Result<()> {
        self.asp
            .io()
            .write_page(pno, page, kind, owner, generation)?;
        self.cache.insert(pno, page.clone());
        Ok(())
    }

    /// Size the page cache: `QMCHPOOL` in pages, read once the system
    /// values are.
    pub fn resize_cache(&mut self, pages: usize) {
        self.cache.resize(pages);
    }

    pub(crate) fn cache_remove(&mut self, pno: PageNo) {
        self.cache.remove(pno);
    }

    pub(crate) fn is_imaged(&self, pno: PageNo) -> bool {
        self.imaged.contains(&pno)
    }

    /// The object directory root.
    #[must_use]
    pub fn objdir_root(&self) -> Option<PageNo> {
        self.objdir_root
    }

    /// The next object serial.
    #[must_use]
    pub fn next_serial(&self) -> u64 {
        self.next_serial
    }

    /// Record QSYS in the superblock (published at the next checkpoint).
    pub fn asp_superblock_set_qsys(&mut self, qsys: ObjectId) {
        self.asp.superblock_mut().qsys = qsys;
    }

    /// The release that created the ASP or last upgraded it.
    #[must_use]
    pub fn asp_release(&self) -> release::Release {
        self.asp.superblock().release
    }

    /// Record the running release in the superblock: an upgrade install
    /// is done (published at the next checkpoint).
    pub fn asp_superblock_set_release(&mut self) {
        self.asp.superblock_mut().release = release::RELEASE;
    }

    /// The ASP threshold, percent used (DST and SST, Work with ASP
    /// threshold).
    #[must_use]
    pub fn asp_threshold(&self) -> u8 {
        self.asp.superblock().threshold
    }

    /// Change the ASP threshold (1 to 100), checkpointed.
    pub fn set_asp_threshold(&mut self, percent: u8) -> Result<()> {
        self.check()?;
        self.asp.superblock_mut().threshold = percent.clamp(1, 100);
        self.checkpoint()
    }

    /// Record the `*SYSVAL` object in the superblock.
    pub fn asp_superblock_set_sysval(&mut self, id: ObjectId) {
        self.asp.superblock_mut().sysval = id;
    }

    /// The ASP number objects here belong to.
    #[must_use]
    pub fn asp_number(&self) -> u16 {
        self.asp.superblock().asp_number
    }

    /// The object lock table.
    #[must_use]
    pub fn locks(&self) -> &LockTable {
        &self.locks
    }

    /// Install the authority guard every object operation consults.
    pub fn set_guard(&mut self, guard: Option<Arc<dyn Guard>>) {
        self.guard = guard;
    }

    /// The authority guard, if one is installed.
    #[must_use]
    pub fn guard(&self) -> Option<Arc<dyn Guard>> {
        self.guard.clone()
    }

    /// Install the watcher told of library, file and member changes
    /// ([`crate::obj::watch`]).
    pub fn set_watcher(&mut self, watcher: Option<Arc<dyn crate::obj::watch::Watcher>>) {
        self.watcher = watcher;
    }

    /// The watcher, if one is installed.
    #[must_use]
    pub fn watcher(&self) -> Option<Arc<dyn crate::obj::watch::Watcher>> {
        self.watcher.clone()
    }

    /// The object lock table, to take and release locks.
    pub fn locks_mut(&mut self) -> &mut LockTable {
        &mut self.locks
    }

    /// The next value a counter of `id` (an identity column's member, a
    /// sequence) gives at the least: past what any transaction drew, even
    /// one that did not commit. Kept in memory only, until the store
    /// closes.
    #[must_use]
    pub fn drawn(&self, id: ObjectId) -> Option<i128> {
        self.drawn.get(&id).copied()
    }

    /// Record the next value of a counter after a draw, or forget it
    /// (`None`) when the counter is set again.
    pub fn set_drawn(&mut self, id: ObjectId, next: Option<i128>) {
        match next {
            Some(v) => {
                self.drawn.insert(id, v);
            }
            None => {
                self.drawn.remove(&id);
            }
        }
    }

    /// The ASP.
    #[must_use]
    pub fn asp(&self) -> &Asp {
        &self.asp
    }

    pub(crate) fn asp_mut(&mut self) -> &mut Asp {
        &mut self.asp
    }

    /// The WAL cursors.
    #[must_use]
    pub fn wal(&self) -> &Wal {
        &self.wal
    }

    /// Counters.
    #[must_use]
    pub fn stats(&self) -> StoreStats {
        let mut s = self.stats;
        s.cache = self.cache.stats();
        s
    }

    /// Transactions committed since the last checkpoint.
    #[must_use]
    pub fn txns_since_checkpoint(&self) -> u64 {
        self.txns_since_checkpoint
    }

    /// The tunables.
    #[must_use]
    pub fn config(&self) -> &StoreConfig {
        &self.config
    }
}
