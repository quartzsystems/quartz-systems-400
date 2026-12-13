// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The object store at IPL: locate the ASP 1 units (C1001070), open
//! them with WAL recovery or format a blank one (C1001080), bootstrap the
//! system libraries on first boot (C6001007), run the temporary ASP for
//! QTEMP, checkpoint on a timer, and close at power down (D1001010).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use blockdev::{BlockDev, LinuxBlockDev, MemBlockDev};
use licpart::{Device, LicPart};
use qsname::Name;
use store::asp::io::IoEvent;
use store::asp::superblock::FLAG_RCLSTG_REQUIRED;
use store::obj::{CreateParams, ObjectId, ops, types};
use store::{
    FormatParams, MemJournal, Recovery, Resume, ResumeJournal, ResumeState, Store, StoreConfig,
    StoreError, UnitEvent,
};

use crate::ipl::system::{System, now_unix};
use crate::src;

/// WAL ring: 64 MiB.
const WAL_PAGES: u64 = 16384;
/// The temporary ASP: 64 MiB of memory.
const TEMP_PAGES: u64 = 16384;
/// Libraries every system has, created on first boot after QSYS.
pub const SYSTEM_LIBRARIES: &[&str] = &[
    "QGPL",
    "QUSRSYS",
    "QSYS2",
    "QRECOVERY",
    "QSPL",
    "QRCL",
    "QHLPSYS",
];

/// ASP 1 as opened for this IPL.
pub struct Storage {
    /// The store.
    pub store: Store,
    /// QSYS, once the object layer is initialized.
    pub qsys: Option<ObjectId>,
    /// Formatted during this IPL: the libraries still need creating.
    pub fresh: bool,
    /// What recovery did.
    pub recovery: Recovery,
    /// The units' device nodes, in the order they were found.
    pub devices: Vec<PathBuf>,
    /// A mirrored half being copied in the background.
    pub resume: Option<Resume>,
}

/// Chunks (1 MiB each) copied per step of a background resume.
const RESUME_BUDGET: u64 = 16;
/// Chunks per step of the synchronization at IPL.
const SYNC_BUDGET: u64 = 64;

/// The resume journal in the LIC partition, or in memory without one.
pub enum Journal<'a> {
    /// On the LIC partition.
    Lic(&'a mut LicPart<Box<dyn Device>>),
    /// In memory: a crash starts the copy over.
    Mem(MemJournal),
}

impl ResumeJournal for Journal<'_> {
    fn load(&mut self, unit_uuid: [u8; 16]) -> Option<ResumeState> {
        match self {
            Journal::Lic(part) => part
                .read_resume()
                .and_then(|b| ResumeState::decode(&b))
                .filter(|s| s.unit_uuid == unit_uuid),
            Journal::Mem(m) => m.load(unit_uuid),
        }
    }
    fn save(&mut self, state: &ResumeState) -> store::Result<()> {
        match self {
            Journal::Lic(part) => {
                part.write_resume(&state.encode())
                    .map_err(|e| StoreError::Journal {
                        what: e.to_string(),
                    })
            }
            Journal::Mem(m) => m.save(state),
        }
    }
    fn clear(&mut self) -> store::Result<()> {
        match self {
            Journal::Lic(part) => part.clear_resume().map_err(|e| StoreError::Journal {
                what: e.to_string(),
            }),
            Journal::Mem(m) => m.clear(),
        }
    }
}

/// The journal to use: the LIC partition when attached.
fn journal(lic: &mut Option<(LicPart<Box<dyn Device>>, licpart::Record)>) -> Journal<'_> {
    match lic.as_mut() {
        Some((part, _)) => Journal::Lic(part),
        None => Journal::Mem(MemJournal::default()),
    }
}

/// The temporary ASP (ASP 0) and its root library QTEMP.
pub struct Temp {
    /// The in-memory store.
    pub store: Store,
    /// QTEMP.
    pub qtemp: ObjectId,
}

/// The store `QTEMP` is in now and the library: a job's in ASP 1
/// (`stgsvc::jobs::make_qtemp`), else the temporary ASP's root.
pub fn qtemp_store<'a>(
    storage: Option<&'a mut Storage>,
    temp: Option<&'a mut Temp>,
) -> Result<(&'a mut Store, ObjectId), String> {
    let t = temp.ok_or("QTEMP is not available")?;
    if t.qtemp.asp == 0 {
        return Ok((&mut t.store, t.qtemp));
    }
    let s = storage.ok_or("object store not open")?;
    Ok((&mut s.store, t.qtemp))
}

/// The store's tunables.
pub fn config() -> StoreConfig {
    StoreConfig::default()
}

/// A new temporary ASP in memory with its root library QTEMP.
pub fn fresh_temp() -> store::Result<Temp> {
    let dev: Box<dyn BlockDev> = Box::new(Arc::new(MemBlockDev::new(TEMP_PAGES)));
    let params = FormatParams {
        asp_number: 0,
        asp_uuid: random_bytes(),
        unit_uuids: vec![random_bytes()],
        unit_serials: Vec::new(),
        wal_pages: 256,
        now: now_unix(),
    };
    let mut store = Store::format(vec![dev], &params, config())?;
    let qtemp = {
        let mut t = store.begin()?;
        let q = ops::bootstrap_root(
            &mut t,
            now_unix(),
            "QS400",
            Name::parse("QTEMP").expect("valid"),
        )?;
        t.commit()?;
        q
    };
    Ok(Temp { store, qtemp })
}

/// Random bytes from `getrandom(2)`, which on the pinned kernel waits for
/// the CRNG and does not fail; if it ever did, stop rather than make an
/// identity or a service tools salt of zeros.
fn random_bytes<const N: usize>() -> [u8; N] {
    sec::random::bytes().expect("getrandom(2) failed")
}

/// C1001070 and C1001080: find the ASP 1 partitions, open them, or
/// format a single blank one. Without a unit, a D IPL continues without
/// a store; any other IPL halts.
pub fn locate_and_open(system: &mut System) -> Result<(), &'static src::Src> {
    let paths = unit_candidates();
    if paths.is_empty() {
        if system.boot.ipl_d {
            system
                .out
                .serial("slic: no ASP 1 unit; IPL type D continues without an object store\n");
            return Ok(());
        }
        system.out.serial("slic: no ASP 1 unit found\n");
        return Err(&src::ASP_NOT_FOUND);
    }
    let mut devs: Vec<Box<dyn BlockDev>> = Vec::new();
    let mut opened: Vec<PathBuf> = Vec::new();
    for path in &paths {
        match LinuxBlockDev::open(path) {
            Ok(d) => {
                system.out.serial(&format!(
                    "slic: ASP 1 unit {} ({} MiB{})\n",
                    path.display(),
                    d.blocks() * 4096 / (1024 * 1024),
                    if d.is_direct() { "" } else { ", buffered" }
                ));
                devs.push(Box::new(d));
                opened.push(path.clone());
            }
            Err(e) => system
                .out
                .serial(&format!("slic: open {}: {e}\n", path.display())),
        }
    }
    if devs.is_empty() {
        return Err(&src::ASP_NOT_FOUND);
    }
    system.emit(&src::ASP_LOCATED);

    let blank = devs.len() == 1 && {
        let mut page = blockdev::AlignedBuf::new(1);
        devs[0].read(0, &mut page).is_ok() && page.iter().all(|&b| b == 0)
    };
    let (store, recovery, fresh) = if blank {
        system.out.serial("slic: ASP 1 unit is blank; formatting\n");
        let (model, serial) = diskimg::locate::identity(&opened[0]);
        system
            .out
            .serial(&format!("slic: unit 0 is {model} serial {serial}\n"));
        match Store::format(devs, &format_params(now_unix(), &serial), config()) {
            Ok(s) => (s, Recovery::default(), true),
            Err(e) => {
                system.out.serial(&format!("slic: format ASP 1: {e}\n"));
                system.emit(&src::RECOVERY_FAILED);
                return Err(&src::ASP_UNUSABLE);
            }
        }
    } else {
        match Store::open(devs, config()) {
            Ok((s, r)) => (s, r, false),
            Err(StoreError::ReleaseMismatch { store, running }) => {
                if let Ok(mut g) = MISMATCH.lock() {
                    *g = store.parse().ok();
                }
                system.out.serial(&format!(
                    "slic: ASP 1 was created by {store}; this is {running}\n"
                ));
                system.emit(&src::RELEASE_MISMATCH);
                return Err(&src::ASP_WRONG_RELEASE);
            }
            Err(StoreError::UnitMissing { unit, what }) => {
                system.out.serial(&format!(
                    "slic: ASP 1 disk unit {unit} is missing: {what}\n"
                ));
                return Err(&src::ASP_NOT_FOUND);
            }
            Err(e) => {
                system.out.serial(&format!("slic: ASP 1 recovery: {e}\n"));
                system.emit(&src::RECOVERY_FAILED);
                return Err(&src::ASP_UNUSABLE);
            }
        }
    };
    system.out.serial(&format!(
        "slic: storage management recovery: {} transaction(s) replayed, generation {}\n",
        recovery.replayed,
        store.asp().superblock().generation
    ));
    system.emit(&src::RECOVERY);
    let mut store = store;
    report_events(system, &mut store, &recovery.events)?;
    let sb = store.asp().superblock();
    let qsys = (!fresh && !sb.qsys.is_none()).then_some(sb.qsys);
    system.storage = Some(Storage {
        store,
        qsys,
        fresh,
        recovery,
        devices: opened,
        resume: None,
    });
    use_hot_spares(system);
    database_recovery(system);
    Ok(())
}

/// C1001082: commit cycles an abnormal end left open in any journal are
/// rolled back from their before images.
fn database_recovery(system: &mut System) {
    let Some(s) = system.storage.as_mut() else {
        return;
    };
    let Some(qsys) = s.qsys else {
        return;
    };
    let now = crate::ipl::system::now_unix();
    let result =
        s.store.begin().map_err(|e| e.to_string()).and_then(
            |mut txn| match db::journal::recover_all(&mut txn, qsys, now) {
                Ok(r) => txn.commit().map(|()| r).map_err(|e| e.to_string()),
                Err(e) => {
                    txn.abort();
                    Err(e.to_string())
                }
            },
        );
    match result {
        Ok(r) if r.cycles_rolled_back > 0 => {
            system.out.serial(&format!(
                "slic: database recovery: {} cycle(s) rolled back, {} record change(s) undone in {} journal(s)\n",
                r.cycles_rolled_back, r.records_undone, r.journals
            ));
            system.emit(&src::DB_RECOVERY);
        }
        Ok(r) => {
            if r.journals > 0 {
                system.out.serial(&format!(
                    "slic: database recovery: {} journal(s), no open cycles\n",
                    r.journals
                ));
            }
        }
        Err(e) => {
            system
                .out
                .serial(&format!("slic: database recovery: {e}\n"));
            system.emit(&src::RECOVERY_FAILED);
        }
    }
}

/// Halves found resuming when the store was opened this IPL.
static RESUMING_AT_OPEN: Mutex<Vec<[u8; 16]>> = Mutex::new(Vec::new());

fn resuming_at_open() -> std::sync::MutexGuard<'static, Vec<[u8; 16]>> {
    RESUMING_AT_OPEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Set in the storage service: a resuming half with no copy running is
/// picked up by the next tick.
static PICK_UP_RESUMES: AtomicBool = AtomicBool::new(false);
/// Set when a pick-up failed: not tried again this IPL.
static RESUME_STALLED: AtomicBool = AtomicBool::new(false);

/// The storage service carries on the copies of resuming halves.
pub fn pick_up_resumes() {
    PICK_UP_RESUMES.store(true, Ordering::Relaxed);
}

/// What `open` found out about the units: a missing half is an
/// attention code, a stale half a note, a resuming half a copy that
/// goes on in the background (an operator's resume) or a
/// synchronization before the store is used (start mirrored protection).
fn report_events(
    system: &mut System,
    store: &mut Store,
    events: &[UnitEvent],
) -> Result<(), &'static src::Src> {
    for e in events {
        match *e {
            UnitEvent::Missing { unit } => {
                system.out.serial(&format!(
                    "slic: disk unit {unit} missing; its pair runs on one half
"
                ));
                system.emit(&src::MIRROR_MISSING);
            }
            UnitEvent::Stale { unit } => system.out.serial(&format!(
                "slic: disk unit {unit} is back with stale data; suspended until resumed
"
            )),
            UnitEvent::ParityExposed { unit } => {
                system.out.serial(&format!(
                    "slic: disk unit {unit} of a device parity set missing; the set runs exposed\n"
                ));
                system.emit(&src::PARITY_EXPOSED);
            }
            UnitEvent::ParityStale { unit } => system.out.serial(&format!(
                "slic: disk unit {unit} is back with stale data; rebuilt from its parity set\n"
            )),
            UnitEvent::Resuming { unit } => {
                // An operator's resume cut short by a power down or a
                // crash goes on in the background from its journal; the
                // synchronization start mirrored protection began stays
                // the IPL's (C1001075), as IBM's does.
                if store.resume_in_background(unit, &mut journal(&mut system.lic)) {
                    if let Some(u) = store.units().iter().find(|u| u.unit == unit) {
                        resuming_at_open().push(u.entry.unit_uuid);
                    }
                    system.out.serial(&format!(
                        "slic: disk unit {unit} is resuming; the copy goes on in the background\n"
                    ));
                } else if let Err(e) = synchronize(system, store, unit) {
                    system
                        .out
                        .serial(&format!("slic: synchronizing unit {unit}: {e}\n"));
                    system.emit(&src::RECOVERY_FAILED);
                    return Err(&src::ASP_UNUSABLE);
                }
            }
        }
    }
    Ok(())
}

/// C1001075: copy a resuming half from its partner before the store is
/// used, continuing from the journal after a crash.
fn synchronize(system: &mut System, store: &mut Store, unit: u16) -> store::Result<()> {
    system.emit(&src::MIRROR_SYNC);
    let name = system.system_name();
    let console = system.console.clone();
    let mut journal = journal(&mut system.lic);
    let mut resume = store.resume_unit(unit, &mut journal)?;
    let start = resume.progress();
    system.out.serial(&format!(
        "slic: synchronizing unit {unit}: {} of {} chunks already copied\n",
        start.chunks_done, start.chunks
    ));
    let mut shown = start.percent / 5;
    sync_screen(console.as_ref(), &name, unit, start.percent);
    loop {
        let p = store.resume_step(&mut resume, &mut journal, SYNC_BUDGET)?;
        if p.percent / 5 > shown || p.complete {
            shown = p.percent / 5;
            if p.percent.is_multiple_of(10) || p.complete {
                system.out.serial(&format!(
                    "slic: synchronizing unit {unit}: {}%\n",
                    p.percent
                ));
            }
            sync_screen(console.as_ref(), &name, unit, p.percent);
        }
        if p.complete {
            return Ok(());
        }
    }
}

/// The `Mirrored Protection Synchronization` display with its bar.
fn sync_screen(
    console: Option<&std::sync::mpsc::Sender<crate::ipl::display::Command>>,
    name: &str,
    unit: u16,
    percent: u8,
) {
    let screen = svctools::ui::text(
        "Mirrored Protection Synchronization",
        name,
        &[
            format!("Disk unit {} is being copied from its partner.", unit + 1),
            "The IPL continues when the copy is complete.".to_string(),
        ],
        Some(percent),
        "",
    );
    if let Some(tx) = console {
        let _ = tx.send(crate::ipl::display::Command::ShowScreen(screen));
    }
}

/// Why a resume did not start.
#[derive(Debug)]
pub enum ResumeRefused {
    /// No store is open.
    NotOpen,
    /// One already runs.
    Running,
    /// The store refused.
    Store(store::StoreError),
}

impl std::fmt::Display for ResumeRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotOpen => f.write_str("object store not open"),
            Self::Running => f.write_str("a resume is already running"),
            Self::Store(e) => e.fmt(f),
        }
    }
}

/// Start copying a half in the background; `tick` carries on.
pub fn start_resume(system: &mut System, unit: u16) -> Result<String, ResumeRefused> {
    let System { storage, lic, .. } = system;
    let Some(s) = storage.as_mut() else {
        return Err(ResumeRefused::NotOpen);
    };
    if let Some(r) = &s.resume {
        // Asked again for the half already copying (a start-mirror pairs
        // and starts it): its progress, not a refusal.
        let p = r.progress();
        if p.unit == unit {
            return Ok(format!(
                "unit {unit} already resuming in the background, {} of {} chunks done\n",
                p.chunks_done, p.chunks
            ));
        }
        return Err(ResumeRefused::Running);
    }
    let mut journal = journal(lic);
    let mut resume = s
        .store
        .resume_unit(unit, &mut journal)
        .map_err(ResumeRefused::Store)?;
    resume
        .set_background(&mut journal)
        .map_err(ResumeRefused::Store)?;
    let p = resume.progress();
    s.resume = Some(resume);
    Ok(format!(
        "unit {unit} resuming in the background, {} of {} chunks done\n",
        p.chunks_done, p.chunks
    ))
}

/// Progress of the background resume, if one runs.
pub fn resume_progress(system: &System) -> Option<store::ResumeProgress> {
    system
        .storage
        .as_ref()?
        .resume
        .as_ref()
        .map(Resume::progress)
}

/// A resuming half with no copy running, when the service picks them up.
fn resume_waiting(s: &Storage) -> Option<u16> {
    if !PICK_UP_RESUMES.load(Ordering::Relaxed)
        || RESUME_STALLED.load(Ordering::Relaxed)
        || s.resume.is_some()
    {
        return None;
    }
    s.store
        .units()
        .iter()
        .find(|u| u.attached && u.entry.state == store::asp::unit::UnitState::Resuming)
        .map(|u| u.unit)
}

/// One step of the background resume. Returns whether one is running.
fn resume_step(system: &mut System) -> bool {
    let System {
        storage, lic, out, ..
    } = system;
    let Some(s) = storage.as_mut() else {
        return false;
    };
    if let Some(unit) = resume_waiting(s) {
        match s.store.resume_unit(unit, &mut journal(lic)) {
            Ok(r) => {
                let p = r.progress();
                out.serial(&format!(
                    "slic: unit {unit} resuming in the background, {} of {} chunks done\n",
                    p.chunks_done, p.chunks
                ));
                s.resume = Some(r);
            }
            Err(e) => {
                out.serial(&format!("slic: resume of unit {unit}: {e}\n"));
                RESUME_STALLED.store(true, Ordering::Relaxed);
            }
        }
    }
    let Some(resume) = s.resume.as_mut() else {
        return false;
    };
    let mut journal = journal(lic);
    match s.store.resume_step(resume, &mut journal, RESUME_BUDGET) {
        Ok(p) if p.complete => {
            out.serial(&format!("slic: unit {} resumed\n", p.unit));
            s.resume = None;
            false
        }
        Ok(_) => true,
        Err(e) => {
            out.serial(&format!("slic: resume: {e}\n"));
            s.resume = None;
            false
        }
    }
}

/// Report what the I/O layer did on its own. True when a unit failed.
fn report_io_events(system: &mut System) -> bool {
    let events = match system.storage.as_mut() {
        Some(s) => s.store.drain_io_events(),
        None => return false,
    };
    let mut failed = false;
    for e in events {
        match e {
            IoEvent::Healed { page, unit } => system.out.serial(&format!(
                "slic: page {page} rewritten on unit {unit} from its mirror\n"
            )),
            IoEvent::UnitFailed { unit, what } => {
                failed = true;
                system.out.serial(&format!(
                    "slic: disk unit {unit} taken out of service: {what}\n"
                ));
                let parity = system
                    .storage
                    .as_ref()
                    .is_some_and(|s| s.store.parity_set_of(unit).is_some());
                system.emit(if parity {
                    &src::PARITY_EXPOSED
                } else {
                    &src::MIRROR_FAILED
                });
            }
        }
    }
    failed
}

/// Put a hot spare in the place of each failed unit one fits
/// (`docs/STORE_FORMAT.md` §4, hot spares). A parity member is rebuilt by
/// the parity work; a mirrored half resumes in the background.
pub fn use_hot_spares(system: &mut System) {
    let Some(s) = system.storage.as_mut() else {
        return;
    };
    if s.store.hot_spares().iter().all(|h| !h.attached) {
        return;
    }
    let paths = s.devices.clone();
    let serial_of = |uuid: &[u8; 16]| {
        paths
            .iter()
            .find(|p| unit_uuid_of(p) == Some(*uuid))
            .map(|p| diskimg::locate::identity(p).1)
            .unwrap_or_default()
    };
    let used = match s.store.use_hot_spares(&serial_of) {
        Ok(u) => u,
        Err(e) => {
            system.out.serial(&format!("slic: hot spare: {e}\n"));
            return;
        }
    };
    for u in used {
        system.out.serial(&format!(
            "slic: a hot spare took the place of disk unit {}; it is {}\n",
            u.unit,
            if u.parity {
                "rebuilt from its parity set"
            } else {
                "resumed from its partner"
            }
        ));
        if !u.parity
            && let Err(e) = start_resume(system, u.unit)
        {
            system
                .out
                .serial(&format!("slic: resume of unit {}: {e}\n", u.unit));
        }
    }
}

/// Before the store changes hands. Halves paired by start mirrored
/// protection in DST this IPL are copied now, as IBM synchronizes them
/// during the IPL (C1001075). A resume under way, or one the open found
/// cut short, goes on in the storage service from its journal.
pub fn finish_resume(system: &mut System) {
    if system.storage.as_ref().is_some_and(|s| s.resume.is_some()) {
        system
            .out
            .serial("slic: the resume continues in the background\n");
    }
    let resuming: Vec<u16> = system.storage.as_ref().map_or_else(Vec::new, |s| {
        let at_open = resuming_at_open();
        let running = s.resume.as_ref().map(|r| r.progress().unit);
        s.store
            .units()
            .iter()
            .filter(|u| {
                u.attached
                    && u.entry.state == store::asp::unit::UnitState::Resuming
                    && Some(u.unit) != running
                    && !at_open.contains(&u.entry.unit_uuid)
            })
            .map(|u| u.unit)
            .collect()
    });
    if !resuming.is_empty()
        && let Some(mut s) = system.storage.take()
    {
        for unit in resuming {
            if let Err(e) = synchronize(system, &mut s.store, unit) {
                system
                    .out
                    .serial(&format!("slic: synchronizing unit {unit}: {e}\n"));
            }
        }
        system.storage = Some(s);
    }
    // Device parity synchronization and rebuild go on in the storage
    // service, as IBM's controllers do them with the system up.
    if parity_busy(system) {
        system
            .out
            .serial("slic: device parity work continues in the background\n");
    }
}

/// Whether the run loop should come back soon: a resume or device
/// parity work is running.
pub fn busy(system: &System) -> bool {
    system
        .storage
        .as_ref()
        .is_some_and(|s| s.resume.is_some() || resume_waiting(s).is_some())
        || parity_busy(system)
}

/// Blocks per step of the background device parity work while
/// requests wait.
const PARITY_BUDGET: u64 = 16;
/// Pages a step reads over all members while nothing waits (16 MiB).
/// Each step flushes every member, so small steps spend their time in
/// flushes, which on terabyte units adds up to many hours.
const PARITY_IDLE_PAGES: u64 = 4096;
/// How long one turn of the device parity work may run while nothing
/// waits.
pub const PARITY_SLICE: Duration = Duration::from_millis(40);
/// The turn while requests wait.
pub const PARITY_SLICE_BUSY: Duration = Duration::from_millis(5);

/// Set when the parity work failed: not retried this IPL.
static PARITY_STALLED: AtomicBool = AtomicBool::new(false);

/// Whether the device parity work failed and stopped for this IPL.
pub fn parity_stalled() -> bool {
    PARITY_STALLED.load(Ordering::Relaxed)
}

/// Whether a set is being synchronized or a unit rebuilt.
fn parity_busy(system: &System) -> bool {
    !PARITY_STALLED.load(Ordering::Relaxed)
        && system.storage.as_ref().is_some_and(|s| {
            s.store.parity_sets().iter().any(|set| {
                set.sync_percent.is_some()
                    || set
                        .members
                        .iter()
                        .any(|m| m.rebuild_percent.is_some() && m.attached)
            })
        })
}

/// Steps of the device parity synchronization or rebuild for up to
/// `slice`. Returns whether more may follow.
fn parity_turn(system: &mut System, slice: Duration) -> bool {
    let start = Instant::now();
    let budget = if slice >= PARITY_SLICE {
        parity_idle_budget(system)
    } else {
        PARITY_BUDGET
    };
    loop {
        if !parity_step(system, budget) {
            return false;
        }
        if start.elapsed() >= slice {
            return true;
        }
    }
}

/// Blocks per step while nothing waits: [`PARITY_IDLE_PAGES`] over the
/// members of the set being worked on (rows of every member are read).
fn parity_idle_budget(system: &System) -> u64 {
    let pages_per_block = system
        .storage
        .as_ref()
        .and_then(|s| {
            s.store
                .parity_sets()
                .iter()
                .find(|set| {
                    set.sync_percent.is_some()
                        || set.members.iter().any(|m| m.rebuild_percent.is_some())
                })
                .map(|set| (set.geometry.n * set.geometry.w()) as u64)
        })
        .unwrap_or(1)
        .max(1);
    (PARITY_IDLE_PAGES / pages_per_block).max(PARITY_BUDGET)
}

/// One step of `budget` blocks of the device parity synchronization or
/// rebuild. Returns whether more may follow.
fn parity_step(system: &mut System, budget: u64) -> bool {
    if !parity_busy(system) {
        return false;
    }
    let System { storage, out, .. } = system;
    let Some(s) = storage.as_mut() else {
        return false;
    };
    match s.store.parity_step(budget) {
        Ok(Some(p)) => {
            if p.complete {
                let what = match p.unit {
                    Some(u) => format!("unit {u} rebuilt"),
                    None => "synchronized".to_string(),
                };
                out.serial(&format!("slic: device parity set {}: {what}\n", p.set));
            }
            true
        }
        Ok(None) => false,
        Err(e) => {
            out.serial(&format!("slic: device parity: {e}\n"));
            PARITY_STALLED.store(true, Ordering::Relaxed);
            false
        }
    }
}

/// C6001005, C6001007, C6001008: the object layer. On a fresh store,
/// create QSYS and the system libraries.
pub fn open_objects(system: &mut System) -> Result<(), &'static src::Src> {
    let now = now_unix();
    let system_name = "QS400".to_string();
    // Work on the store first; the codes go out once the borrow ends.
    let outcome = {
        let Some(storage) = system.storage.as_mut() else {
            return Ok(());
        };
        if storage.fresh {
            match bootstrap(&mut storage.store, now, &system_name) {
                Ok(qsys) => {
                    storage.qsys = Some(qsys);
                    storage.fresh = false;
                    Ok(true)
                }
                Err(e) => Err(format!("initializing ASP 1: {e}")),
            }
        } else if storage.qsys.is_none() {
            Err("ASP 1 has no QSYS; the store is unusable".to_string())
        } else {
            Ok(false)
        }
    };
    let initialized = match outcome {
        Ok(i) => i,
        Err(msg) => {
            system.out.serial(&format!(
                "slic: {msg}
"
            ));
            return Err(&src::ASP_UNUSABLE);
        }
    };
    system.emit(&src::STORE_OPENED);
    if initialized {
        system.emit(&src::ASP_INITIALIZED);
    }
    let (rclstg, line) = {
        let storage = system.storage.as_ref().expect("checked above");
        let asp = storage.store.asp();
        (
            asp.superblock().flag(FLAG_RCLSTG_REQUIRED),
            format!(
                "slic: object store: {} free pages of {}, next serial {}
",
                asp.total_free(),
                asp.layout().total_pages(),
                asp.superblock().next_serial
            ),
        )
    };
    if rclstg {
        system.emit(&src::RCLSTG_REQUIRED);
    }
    system.out.serial(&line);
    Ok(())
}

/// Device nodes that may be units: the ASP 1 partition on the LIC
/// partition's disk, any other ASP 1 partition that starts with a unit
/// header, and every whole disk that starts with one (a unit added as a
/// whole disk through the service tools). A blank ASP 1 partition left
/// on another disk by an earlier install is not a unit.
pub fn unit_candidates() -> Vec<PathBuf> {
    let home = licpart::locate()
        .ok()
        .and_then(|p| diskimg::locate::disk_of(&p));
    let mut paths: Vec<PathBuf> = diskimg::locate::partitions_of_type(diskimg::ASP1_TYPE_GUID)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| (home.is_some() && diskimg::locate::disk_of(p) == home) || has_unit_header(p))
        .collect();
    for disk in diskimg::locate::whole_disks().unwrap_or_default() {
        if disk.has_qs400 {
            continue; // its units are partitions, listed above
        }
        if has_unit_header(&disk.dev) {
            paths.push(disk.dev);
        }
    }
    paths
}

/// Whether a device's first page is a verifiable unit header.
pub fn has_unit_header(path: &std::path::Path) -> bool {
    unit_uuid_of(path).is_some()
}

/// The unit UUID a device's header carries, if it has one.
pub fn unit_uuid_of(path: &std::path::Path) -> Option<[u8; 16]> {
    let dev = LinuxBlockDev::open(path).ok()?;
    let mut page = store::Page::zeroed();
    dev.read(0, page.bytes_mut()).ok()?;
    page.verify_type(0, store::PageType::UnitHeader).ok()?;
    store::asp::unit::UnitHeader::decode(page.body(), 0)
        .ok()
        .map(|h| h.unit_uuid)
}

/// Format parameters for a new ASP 1 with one unit.
pub fn format_params(now: u64, serial: &str) -> FormatParams {
    FormatParams {
        asp_number: 1,
        asp_uuid: random_bytes(),
        unit_uuids: vec![random_bytes()],
        unit_serials: vec![serial.to_string()],
        wal_pages: WAL_PAGES,
        now,
    }
}

/// QSYS plus the system libraries, then a checkpoint.
pub fn bootstrap(store: &mut Store, now: u64, system_name: &str) -> store::Result<ObjectId> {
    let qsys = {
        let mut t = store.begin()?;
        let qsys = ops::bootstrap(&mut t, now, system_name)?;
        for lib in SYSTEM_LIBRARIES {
            ops::create(
                &mut t,
                &CreateParams {
                    library: qsys,
                    name: Name::parse(lib).expect("valid"),
                    type_code: types::LIB,
                    attribute: String::new(),
                    text: format!("System library {lib}"),
                    owner: "QSYS".into(),
                    system: system_name.into(),
                    now,
                    by_system: true,
                },
            )?;
        }
        let ctx = msgf::store::Ctx {
            now,
            owner: "QSYS".into(),
            system: system_name.into(),
        };
        if let Err(e) = msgf::store::install_builtin(&mut t, &ctx, qsys) {
            return Err(store::StoreError::Broken {
                op: Box::leak(format!("installing the message files: {e}").into_boxed_str()),
            });
        }
        t.commit()?;
        qsys
    };
    store.asp_superblock_set_qsys(qsys);
    store.checkpoint()?;
    Ok(qsys)
}

/// The release of an ASP 1 this release could not open, for the
/// installer's release rule.
static MISMATCH: std::sync::Mutex<Option<release::Release>> = std::sync::Mutex::new(None);

/// The release recorded by an ASP 1 that was refused as another
/// release's, if one was.
pub fn refused_release() -> Option<release::Release> {
    MISMATCH.lock().ok().and_then(|g| *g)
}

/// The temporary ASP with QTEMP, fresh every IPL. The storage service
/// gives every job a `QTEMP` of its own in it.
pub fn open_temp(system: &mut System) {
    match fresh_temp() {
        Ok(temp) => {
            system.out.serial(&format!(
                "slic: QTEMP in ASP 0 ({} MiB)\n",
                (TEMP_PAGES * 4096) >> 20
            ));
            system.temp = Some(temp);
        }
        Err(e) => system.out.serial(&format!("slic: temporary ASP: {e}\n")),
    }
}

/// From the run loop: a step of any background resume, the I/O layer's
/// events, and time-based checkpoints.
pub fn tick(system: &mut System) {
    tick_with(system, PARITY_SLICE);
}

/// [`tick`] with the device parity work held to `slice`.
pub fn tick_with(system: &mut System, slice: Duration) {
    resume_step(system);
    parity_turn(system, slice);
    if report_io_events(system) {
        use_hot_spares(system);
    }
    let now = now_unix();
    if let Some(s) = system.storage.as_mut()
        && let Err(e) = s.store.tick(now)
    {
        system.out.serial(&format!("slic: checkpoint: {e}\n"));
    }
}

/// Random bytes from the kernel, for new unit identities.
pub fn fresh_uuid() -> [u8; 16] {
    random_bytes()
}

/// A D IPL next to an installed disk has that disk's LIC partition open,
/// and the kernel will not re-read a partition table while a partition
/// on the disk is open. Keep the record in memory instead.
pub fn release_lic_on(system: &mut System, disk: &str) {
    let on_disk = licpart::locate()
        .ok()
        .and_then(|p| diskimg::locate::disk_of(&p))
        .is_some_and(|d| d == disk);
    if !on_disk {
        return;
    }
    if let Some((part, record)) = system.lic.take() {
        drop(part);
        let memory: Box<dyn Device> =
            Box::new(std::io::Cursor::new(vec![0u8; 2 * licpart::SLOT_BYTES]));
        system.lic = Some((LicPart::open(memory), record));
        system
            .out
            .serial("slic: LIC partition on the target disk released\n");
    }
}

/// D1001010: checkpoint and close the store, release the unit.
pub fn close(system: &mut System) {
    if let Some(storage) = system.storage.take() {
        match storage.store.close() {
            Ok(()) => system.emit(&src::STORE_CLOSED),
            Err(e) => system.out.serial(&format!("slic: close store: {e}\n")),
        }
    }
    system.temp = None;
}
