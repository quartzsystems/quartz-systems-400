// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The IPL state machine: LIC phase, OS phase, then the run loop that
//! serves signals and the service console until power down.

pub mod clock;
pub mod cmdline;
pub mod display;
pub mod dst;
pub mod hwqual;
pub mod ifs;
pub mod install;
pub mod instdev;
pub mod lic;
pub mod link;
pub mod log;
pub mod media;
pub mod menu;
pub mod netrsp;
pub mod power;
pub mod storage;
pub mod system;
pub mod sysvals;

use std::panic;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use licpart::IplMode;

use crate::net;
use crate::platform::{console, mounts, serial, sys};
use crate::procs;
use crate::src;
use crate::svc;
use system::System;

/// What the run loop reacts to.
#[derive(Debug)]
pub enum Event {
    /// A handled signal arrived.
    Signal(i32),
    /// A line was typed on the serial port.
    Line(String),
    /// A message from the service console job.
    Job(wm::ctl::FromJob),
    /// The service console job's channel closed.
    JobGone,
    /// A message from the console job `QCONSOLE`.
    ConsoleJob(wm::ctl::FromJob),
    /// That job's channel closed.
    ConsoleGone(u32),
    /// The console's session ended; the link is made again.
    ConsoleLinkGone,
    /// The console's link could not be made (said once until it is).
    ConsoleLinkDown(String),
    /// Something from the local console's keyboard.
    Console(::console::Input),
    /// The partition service channel's daemon asks for something.
    Qsid(guestagent::qsid::Ask),
}

/// Run as PID 1. Never returns.
pub fn run() -> ! {
    install_panic_hook();
    if !sys::is_init() {
        eprintln!("slic: not PID 1, refusing to run");
        std::process::exit(1);
    }
    sys::block_signals();
    let files = sys::raise_file_limit();
    let mounted = mounts::mount_all();

    let mut system = System::new(console::Outputs::open(), cmdline::Boot::read());
    let (tx, rx) = mpsc::channel();
    // In a partition the service channel's daemon starts now, so the
    // first code it sends the hypervisor is the first one posted.
    system.qsvs = procs::qsid::is_partition();
    procs::qsid::start(&mut system, &tx);
    system.emit(&src::IPL_STARTED);
    system.out.both(&format!("{}\n", release::banner()));
    if release::development_signed() {
        system
            .out
            .both("This build is signed with development keys: not for production use\n");
    }
    if !files {
        system.out.serial("slic: open-file limit not raised\n");
    }
    for (target, result) in mounted {
        match result {
            Ok(mounts::Outcome::Mounted) => system.out.serial(&format!("slic: mounted {target}\n")),
            Ok(mounts::Outcome::AlreadyMounted) => {
                system
                    .out
                    .serial(&format!("slic: {target} already mounted\n"));
            }
            Err(e) => system
                .out
                .both(&format!("slic: mount {target} failed: {e}\n")),
        }
    }
    system.out.serial(&format!(
        "slic: slot {:?}{}, mode {:?}, svc {}\n",
        system.boot.slot,
        if system.boot.slot_from_cmdline {
            ""
        } else {
            " (default)"
        },
        system.boot.mode,
        if system.boot.svc { "on" } else { "off" }
    ));

    if system.boot.ipl_d {
        system.out.serial(&format!(
            "slic: IPL type D from installation media ({})\n",
            system.boot.media.as_deref().unwrap_or("unknown")
        ));
    }

    let rx = std::rc::Rc::new(rx);
    system.events = Some(std::rc::Rc::clone(&rx));
    spawn_signal_thread(tx.clone());
    if !serial::spawn_reader(tx.clone()) {
        system
            .out
            .serial("slic: serial port not readable; no service console\n");
    }

    if let Err(fatal) = lic_phase(&mut system, &rx, &tx) {
        system.fatal(fatal);
    }
    os_phase(&mut system, &rx, &tx);
    run_loop(&mut system, &rx, &tx)
}

/// `QIPLTYPE` 1 or 2 at a normal keylock: an attended IPL, which shows
/// the IPL menu as a manual one does. 2 (console in debug mode) is 1
/// here; the service console is the build's (`qs400.svc`).
fn attended(system: &System) -> bool {
    let Some((_, record)) = system.lic.as_ref() else {
        return false;
    };
    let host = crate::ipl::sysvals::host_info();
    sysval::SysVals::from_record(record, &host)
        .ok()
        .and_then(|v| v.get("QIPLTYPE").ok())
        .is_some_and(|v| matches!(v.text().trim(), "1" | "2"))
}

/// C1001000 through C1001060, plus the manual-mode menu.
fn lic_phase(
    system: &mut System,
    rx: &mpsc::Receiver<Event>,
    tx: &mpsc::Sender<Event>,
) -> Result<(), &'static src::Src> {
    lic::attach(system)?;

    // The one walk of sysfs: everything after asks the service.
    if let Err(e) = procs::hwr::start(system) {
        system.out.serial(&format!("slic: {e}\n"));
    }
    system.emit(&src::HW_ENUMERATED);

    // The display first, so a missing disk unit can be worked on in DST.
    display::attach(system, tx.clone());

    // A load source with the LIC but no operating system yet: install
    // it now, from the media or the disk alike.
    let installing = install::pending(system).is_some();
    if installing {
        pending_install(system, rx)?;
    }

    // An attended IPL after an abnormal end offers DST first; a manual
    // one has the IPL menu for that.
    if system.abnormal && !installing && system.mode != IplMode::Manual && attended(system) {
        abnormal_offer(system, rx);
    }

    // A D IPL may be about to install onto the disk, so its store opens
    // only after the menu.
    if !system.boot.ipl_d && !installing {
        open_or_service(system, rx)?;
    }

    match clock::set_from_rtc(system) {
        Ok(now) => {
            system.clock = Some(now);
            system
                .out
                .serial(&format!("slic: clock set to {now} UTC from RTC\n"));
        }
        Err(e) => system.out.serial(&format!("slic: clock not set: {e}\n")),
    }
    system.emit(&src::CLOCK_SET);

    // Media without an installed system has nothing to IPL: the menu
    // shows even in normal mode, and option 1 says so.
    let attended = system.mode == IplMode::Manual
        || attended(system)
        || system.boot.ipl_d && !menu::os_installed();
    if system.boot.ipl_d && !installing && automatic(system) {
        install::run_auto(system);
    }
    if attended && !installing {
        menu::run(system, rx);
    }
    if system.boot.ipl_d && system.storage.is_none() {
        storage::locate_and_open(system)?;
        // The OS phase, and so the sign-on, needs ASP 1.
        if system.storage.is_none() {
            return Err(&src::ASP_NOT_FOUND);
        }
    }

    enumerate_links(system);
    // PING and TRACEROUTE use ICMP datagram sockets, which the kernel
    // allows only to the groups in this range: every group may.
    if cfg!(target_os = "linux")
        && let Err(e) = std::fs::write("/proc/sys/net/ipv4/ping_group_range", "0 2147483647\n")
    {
        system.out.serial(&format!("slic: ping_group_range: {e}\n"));
    }
    system.emit(&src::NET_ENUMERATED);
    net_address(system);
    procs::device_dir();
    Ok(())
}

/// The network links, the loopback up (again when a network install
/// already asked).
pub(crate) fn enumerate_links(system: &mut System) {
    match net::links() {
        Ok(links) => {
            if let Some(lo) = links.iter().find(|l| l.name == "lo")
                && !lo.is_up()
                && let Err(e) = net::set_up(lo.index)
            {
                system.out.serial(&format!("slic: lo up: {e}\n"));
            }
            system.links = net::links().unwrap_or(links);
            system
                .out
                .serial(&format!("slic: {} network links\n", system.links.len()));
        }
        Err(e) => system.out.serial(&format!("slic: rtnetlink: {e}\n")),
    }
}

/// The first Ethernet link: its index and name.
pub(crate) fn first_ethernet(system: &mut System) -> Option<(i32, String)> {
    // A link with a device behind it: the kernel makes bond0 and dummy0
    // itself (bonding and dummy are built in), and neither reaches a wire.
    // The hardware resource service knows which links are ports.
    let ports: Vec<String> = system
        .hw()
        .resources
        .iter()
        .filter_map(|r| r.port.as_ref().map(|p| p.ifname.clone()))
        .collect();
    let device = |n: &str| ports.iter().any(|p| p == n);
    let link = system.links.iter().find(|l| device(&l.name)).or_else(|| {
        system.links.iter().find(|l| {
            l.name != "lo"
                && !["sit", "bond", "dummy"]
                    .iter()
                    .any(|p| l.name.starts_with(p))
        })
    })?;
    Some((link.index, link.name.clone()))
}

/// `qs400.ip=A.B.C.D/N` on the command line puts that address on the
/// first Ethernet link before TCP/IP starts; `qs400.ip=dhcp` asks a
/// DHCP server for one (the network install, PXE). Without it the IPL
/// adds none: a new system has the loopback only until an interface is
/// configured (`ADDTCPIFC`, `*IP4DHCP` for DHCP, which `STRTCP` starts),
/// as on IBM i.
pub(crate) fn net_address(system: &mut System) {
    use std::sync::atomic::{AtomicBool, Ordering};
    // Once an IPL: a network install asks before the links' step.
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::SeqCst) {
        return;
    }
    // A response file over the network needs an address, as does a D
    // IPL the firmware booted over the network: DHCP unless given.
    let net_rsp = system.boot.rsp.as_deref().is_some_and(|r| {
        matches!(
            instmedia::rsp::Source::of(r),
            instmedia::rsp::Source::Url(_) | instmedia::rsp::Source::Dhcp
        )
    });
    let pxe = system.boot.ipl_d && netrsp::network_boot();
    let Some(spec) = system
        .boot
        .ip
        .clone()
        .or_else(|| (net_rsp || pxe).then(|| "dhcp".to_string()))
    else {
        return;
    };
    let Some((index, name)) = first_ethernet(system) else {
        return;
    };
    if tcpcfg::install::is_dhcp(&spec) {
        dhcp_address(system, index, &name);
        return;
    }
    let Some((addr, prefix)) = spec.split_once('/') else {
        return;
    };
    let octets: Vec<u8> = addr.split('.').filter_map(|o| o.parse().ok()).collect();
    let Ok(prefix) = prefix.parse::<u8>() else {
        return;
    };
    if octets.len() != 4 {
        return;
    }
    let ip = [octets[0], octets[1], octets[2], octets[3]];
    let up = system.links.iter().any(|l| l.index == index && l.is_up());
    if !up && let Err(e) = net::set_up(index) {
        system.out.serial(&format!("slic: {name} up: {e}\n"));
    }
    match net::add_address(index, ip, prefix) {
        Ok(()) => system.out.serial(&format!("slic: {name} {spec}\n")),
        Err(e) => system.out.serial(&format!("slic: {name} {spec}: {e}\n")),
    }
}

/// The IPL's own DHCP lease on link `name`: its address and default
/// route, until TCP/IP configures the link (no renewal; a network
/// install ends well inside a lease).
fn dhcp_address(system: &mut System, index: i32, name: &str) {
    let up = system.links.iter().any(|l| l.index == index && l.is_up());
    if !up && let Err(e) = net::set_up(index) {
        system.out.serial(&format!("slic: {name} up: {e}\n"));
    }
    let mac = match dhcp::sys::mac_of(name) {
        Ok(m) => m,
        Err(e) => {
            system.out.serial(&format!("slic: {name} dhcp: {e}\n"));
            return;
        }
    };
    let lease = match dhcp::run::acquire(
        name,
        dhcp::Config::new(mac),
        std::time::Duration::from_secs(30),
    ) {
        Ok(l) => l,
        Err(e) => {
            system.out.serial(&format!("slic: {name} dhcp: {e}\n"));
            return;
        }
    };
    if let Err(e) = net::add_address(index, lease.addr.octets(), lease.prefix()) {
        system.out.serial(&format!(
            "slic: {name} {}/{}: {e}\n",
            lease.addr,
            lease.prefix()
        ));
        return;
    }
    if let Some(gw) = lease.router
        && let Ok(mut r) = netlink::route::Rtnl::open()
    {
        let mut rt = netlink::route::Route::new(
            netlink::Family::V4,
            None,
            0,
            tcpcfg::net::kernel::RTPROT_QS400,
        );
        rt.gateway = Some(std::net::IpAddr::V4(gw));
        rt.oif = u32::try_from(index).ok();
        if let Err(e) = r.add_route(&rt) {
            system
                .out
                .serial(&format!("slic: {name} default route via {gw}: {e}\n"));
        }
    }
    system.out.serial(&format!(
        "slic: {name} dhcp {}/{} from {}\n",
        lease.addr,
        lease.prefix(),
        lease.server
    ));
    *IPL_LEASE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(lease);
}

/// The lease the IPL got, when it asked a DHCP server.
static IPL_LEASE: std::sync::Mutex<Option<dhcp::Lease>> = std::sync::Mutex::new(None);

/// The IPL's DHCP lease (its boot file names a network install's answers).
pub(crate) fn ipl_lease() -> Option<dhcp::Lease> {
    IPL_LEASE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// A D IPL with a response file installs without the menu: onto a
/// system with no operating system yet, or over one when the answers
/// ask for option 1 or 3 and the media's release is not the installed one
/// (a slip install of the same release, or media left in the drive,
/// shows the menu instead of installing again).
fn automatic(system: &mut System) -> bool {
    let Ok(Some((_, rsp))) = media::response(system) else {
        return false;
    };
    if !menu::os_installed() {
        return true;
    }
    if !matches!(
        rsp.lic_option,
        instmedia::rsp::LicOption::Restore | instmedia::rsp::LicOption::Recover
    ) {
        return false;
    }
    let media_rel = media::locate()
        .ok()
        .and_then(|f| f.manifest.release.parse::<release::Release>().ok());
    if storage::locate_and_open(system).is_err() {
        return false;
    }
    let have = system.storage.as_ref().map(|s| s.store.asp_release());
    media_rel.is_some() && media_rel != have
}

/// C6004100: the operating system install the LIC install left
/// pending. Without prompts when the LIC install was automatic;
/// otherwise through DST, where option 2 installs and option 1 IPLs.
fn pending_install(
    system: &mut System,
    rx: &mpsc::Receiver<Event>,
) -> Result<(), &'static src::Src> {
    let mut auto = install::pending(system).unwrap_or(false);
    system.emit(&src::INSTALL_OS_PENDING);
    // The ASP as it is: a pair formed in DST synchronizes here, before
    // the service tools or the installer use it. A blank one is
    // formatted. Whatever fails is reported again by DST on demand.
    if system.storage.is_none()
        && let Err(code) = storage::locate_and_open(system)
    {
        system.out.serial(&format!(
            "slic: install: ASP 1 not opened yet: {}
",
            code.text
        ));
    }
    if !auto {
        instdev::scan(None, true);
        // Any disk outside the configuration, an earlier install's too.
        let taken = dst::reserved(system);
        let spare = diskimg::locate::whole_disks()
            .unwrap_or_default()
            .iter()
            .filter(|d| {
                let dev = d.dev.display().to_string();
                !taken
                    .iter()
                    .any(|t| svctools::dst::disk::delete::on_disk(t, &dev))
            })
            .count();
        if spare > 0 {
            system.emit(&src::DISK_NOT_CONFIGURED);
        }
    }
    loop {
        if auto {
            return match install::run_os_auto(system) {
                Ok(()) => Ok(()),
                Err(e) => {
                    system.out.serial(&format!("slic: install: {e}\n"));
                    Err(&src::ASP_UNUSABLE)
                }
            };
        }
        match dst::run(system, rx) {
            dst::Outcome::InstallOs => {
                if install::run_os(system, rx) {
                    return Ok(());
                }
            }
            dst::Outcome::AutoInstall => auto = true,
            dst::Outcome::PerformIpl => power::down(system, true),
            // F3 or F12 on the sign-on: back to the IPL or Install the
            // System menu, as IBM's does.
            dst::Outcome::Exit => match menu::pending(system, rx) {
                menu::Pending::Ipl => power::down(system, true),
                menu::Pending::InstallOs => {
                    if install::run_os(system, rx) {
                        return Ok(());
                    }
                }
                menu::Pending::Dst => {}
            },
            _ => {}
        }
    }
}

/// Open the store; on a missing disk unit, B1001030 and the service
/// tools, where option 1 re-IPLs once the operator has dealt with it.
fn open_or_service(
    system: &mut System,
    rx: &mpsc::Receiver<Event>,
) -> Result<(), &'static src::Src> {
    match storage::locate_and_open(system) {
        Ok(()) => Ok(()),
        Err(code) if std::ptr::eq(code, &src::ASP_NOT_FOUND) => {
            system.emit(&src::ASP_NOT_FOUND);
            lic::fail(system, &src::ASP_NOT_FOUND);
            system.mode = IplMode::Manual;
            loop {
                match dst::run(system, rx) {
                    dst::Outcome::PerformIpl => power::down(system, true),
                    dst::Outcome::Exit => {
                        system.out.both("slic: IPL halted; disk unit missing\n");
                        park();
                    }
                    _ => {}
                }
            }
        }
        Err(code) => Err(code),
    }
}

/// C6001000 through C6001090. A fresh install asks for the IPL options
/// once the system values exist.
fn os_phase(system: &mut System, rx: &mpsc::Receiver<Event>, tx: &mpsc::Sender<Event>) {
    system.emit(&src::OS_STARTED);
    reclaim_if_required(system);
    if let Err(fatal) = storage::open_objects(system) {
        system.fatal(fatal);
    }
    storage::open_temp(system);
    sysvals::load(system);
    system.emit(&src::SYSVALS_LOADED);
    let installed = install::pending(system).is_some();
    if let Some(auto) = install::pending(system) {
        if auto {
            install::apply_answers(system);
        } else {
            install::run_options(system, rx);
            install::partition_network(system);
        }
        install::finish(system);
    } else if system.mode == IplMode::Manual {
        // An attended IPL: IPL Options, then what they ask for
        // (major options, Define or Change the System at IPL).
        install::run_options(system, rx);
    }
    // The IFS volume in ASP 1, made when there is none; the storage
    // service serves and mounts it. A partition of an older install is
    // mounted here, before the service starts, so the service has it.
    ifs::prepare(system, installed);
    ifs::mount(system, installed);
    // The partition service channel reports the fix level; read while
    // the store is still this process's.
    if system.procs.qsid.is_some() {
        system.fix_level = crate::cpp::ptfcmd::fix_level(system);
    }
    // The storage service takes the store over; from here on the jobs
    // and the console reach it through the service.
    if system.storage.is_some()
        && let Err(e) = procs::stg::start(system)
    {
        system.out.serial(&format!("slic: {e}\n"));
        system.fatal(&src::STG_ENDED);
    }
    if system.procs.stg.is_some() {
        // The service has made /QOpenSys on a new IFS by now.
        ifs::mount_qopensys(system);
        start_work(system);
    } else {
        system.emit(&src::STRUP_SKIPPED);
    }
    lic::complete(system);
    system.emit(&src::IPL_COMPLETE);
    procs::guest::start(system);
    // The console becomes a 5250 display: QCONSOLE holds QSCONSOLE,
    // the console's terminal is its client.
    if system.procs.stg.is_some() {
        match procs::console::start(system, tx.clone()) {
            // A short wait: the prompt follows, and the sign-on may come later.
            Ok(()) => link::start(system, tx, Duration::from_secs(5)),
            Err(e) => system.out.serial(&format!("slic: {e}\n")),
        }
    }
    audit_lic(system);
    if system.procs.stg.is_some()
        && let Err(e) = procs::svcjob::start(system, tx.clone())
    {
        system.out.serial(&format!("slic: {e}\n"));
    }
    if system.boot.svc {
        // Development images sign the serial console on for the harness.
        system.svc_user = Some("*DEV".into());
        svc::banner(system);
    } else {
        system.out.serial(
            "Service console: sign on with a service tools user ID: signon USER PASSWORD\n",
        );
    }
}

/// The abnormal end offer: go on, or DST first.
fn abnormal_offer(system: &mut System, rx: &mpsc::Receiver<Event>) {
    let outcome =
        install::drive_panel(system, Box::new(svctools::install::define::AbnormalEnd), rx);
    if outcome == dst::Outcome::Dst {
        let o = dst::run(system, rx);
        system
            .out
            .serial(&format!("slic: DST after an abnormal end: {o:?}\n"));
    }
}

/// RCLSTG when the store is marked as needing it, with its screens.
fn reclaim_if_required(system: &mut System) {
    use store::asp::superblock::FLAG_RCLSTG_REQUIRED;
    let required = system
        .storage
        .as_ref()
        .is_some_and(|s| s.store.asp().superblock().flag(FLAG_RCLSTG_REQUIRED));
    if !required {
        return;
    }
    let name = system.system_name();
    menu::show(
        system,
        svctools::install::define::reclaim_screen(&name, None),
    );
    let (Ok(report) | Err(report)) = crate::svc::storage::rclstg(system, &[]);
    system
        .out
        .serial(&format!("slic: reclaim at IPL:\n{report}"));
    menu::show(
        system,
        svctools::install::define::reclaim_screen(&name, Some(&report)),
    );
    if !system.pace.is_zero() {
        std::thread::sleep(system.pace);
    }
}

/// Hand the service tools events of the IPL to the storage service for
/// the audit journal.
pub fn audit_lic(system: &mut System) {
    if system.audit_lic.is_empty() {
        return;
    }
    let events = std::mem::take(&mut system.audit_lic);
    if let Some(stg) = system.procs.stg.as_mut() {
        let _ = stg::Client::audit_lic(stg, events);
    }
}

/// `signon USER PASSWORD` on the serial console: a service tools user
/// ID, as DST checks it.
fn serial_sign_on(system: &mut System, line: &str) {
    use svctools::users::LicUsers as _;
    let mut w = line.split_whitespace();
    if w.next() != Some("signon") {
        system.out.serial("Sign on first: signon USER PASSWORD\n");
        return;
    }
    let user = w.next().unwrap_or("").to_ascii_uppercase();
    let password = w.next().unwrap_or("");
    let Some((part, record)) = system.lic.as_mut() else {
        system
            .out
            .serial("The service tools user IDs are not available.\n");
        return;
    };
    // SST may have changed the user IDs since this copy was read.
    part.refresh(record);
    let Some(mut users) = svctools::UserDb::load(record) else {
        system
            .out
            .serial("The service tools user IDs are not available.\n");
        return;
    };
    let r = users.sign_on(&user, password).map(|_| ());
    if users.store(record).is_ok() {
        let _ = part.write(record);
    }
    match r {
        Ok(()) => {
            system
                .audit_lic
                .push(("ST".into(), "SC".into(), user.clone()));
            system
                .out
                .serial(&format!("Service tools user {user} signed on.\n"));
            system.svc_user = Some(user);
            audit_lic(system);
            system.out.serial(svc::PROMPT);
        }
        Err(e) => {
            system.audit_lic.push(("PW".into(), "X".into(), user));
            audit_lic(system);
            system
                .out
                .serial(&format!("{}\n", svctools::dst::signon::message(&e)));
        }
    }
}

/// What `SCPF` starts before the IPL completes: the system jobs,
/// `QSYSWRK`, the controlling subsystem, and the startup program's job
/// run to its end.
fn start_work(system: &mut System) {
    let n = procs::sysjobs::start_system(system);
    system
        .out
        .serial(&format!("slic: {n} system jobs started\n"));
    system.emit(&src::SYSJOBS_STARTED);
    if let Err(e) = procs::sysjobs::start_subsystem(system, "QSYSWRK") {
        system.out.serial(&format!("slic: QSYSWRK: {e}\n"));
    }
    let ctl = procs::console::controlling(system);
    if let Err(e) = procs::sysjobs::start_subsystem(system, &ctl) {
        system.out.serial(&format!("slic: {ctl}: {e}\n"));
        system.emit(&src::STRUP_SKIPPED);
        return;
    }
    system.emit(&src::CTLSBS_STARTED);
    let none = system
        .sysvals
        .as_ref()
        .and_then(|v| v.get("QSTRUPPGM").ok())
        .is_some_and(|v| v.text().trim_start().starts_with("*NONE"));
    if none {
        system.emit(&src::STRUP_SKIPPED);
        return;
    }
    let ran = procs::sysjobs::wait_job(
        system,
        procs::sysjobs::STARTUP_JOB,
        std::time::Duration::from_secs(30),
        std::time::Duration::from_secs(120),
    );
    if !ran {
        system
            .out
            .serial("slic: the startup job did not run to its end\n");
    }
    system.emit(&src::STRUP_ENDED);
}

/// A line typed on the serial port: to the service console job, or
/// answered here when it is one of `slic`'s own commands or no job runs.
fn console_line(system: &mut System, line: &str) {
    match system.procs.svcjob.as_mut() {
        Some(j) if !j.is_local(line) => {
            if !j.line(line) {
                system.out.serial("slic: QSVCJOB is not answering\n");
            }
        }
        None if system.procs.stg.is_some() && !procs::svcjob::is_own(line) => {
            // The store is the service's now; only QSVCJOB can reach it.
            system
                .out
                .serial("slic: QSVCJOB is not running; only slic's own commands work\n");
            system.out.serial(svc::PROMPT);
        }
        _ => svc::handle(system, line),
    }
}

/// What the service console job sent.
fn job_message(system: &mut System, m: wm::ctl::FromJob) {
    use wm::ctl::FromJob;
    match m {
        FromJob::Output { text } => system.out.serial(&text),
        FromJob::Done {
            prompt,
            srcs,
            sysvals,
        } => {
            for code in srcs {
                if let Some(s) = src::lookup(&code) {
                    system.emit(s);
                }
            }
            if let Some(blob) = sysvals {
                sysvals::adopt(system, &blob);
            }
            if let Some(j) = system.procs.svcjob.as_mut() {
                j.busy = false;
                j.prompt.clone_from(&prompt);
            }
            system.out.serial(&prompt);
        }
        FromJob::Ending { reason } => {
            system
                .out
                .serial(&format!("slic: QSVCJOB ending: {reason}\n"));
        }
        FromJob::PowerDown {
            immediate,
            delay,
            restart,
            iplsrc,
        } => power::down_ending(system, restart, immediate, delay, iplsrc),
        FromJob::Ready { .. }
        | FromJob::Show { .. }
        | FromJob::Disconnect
        | FromJob::SecondaryJob
        | FromJob::GroupTransfer { .. }
        | FromJob::GroupStart { .. }
        | FromJob::GroupEnd { .. } => {}
    }
}

/// Children that exited: the storage service ending is fatal, the
/// service console job is started again.
fn reaped(system: &mut System, pids: &[(u32, String)], tx: &mpsc::Sender<Event>) {
    for (pid, how) in pids {
        let pid = *pid;
        if system
            .procs
            .stg
            .as_ref()
            .is_some_and(|p| p.pid == pid && !p.closing)
        {
            // How it ended is the first thing to know about a B1001060.
            system
                .out
                .serial(&format!("slic: storage service {pid} ended: {how}\n"));
            system.procs.stg = None;
            system.fatal(&src::STG_ENDED);
        }
        procs::console::gone(system, pid, tx);
        procs::hwr::reaped(system, pid);
        procs::guest::reaped(system, pid);
        procs::qsid::reaped(system, pid, tx);
        if system.procs.svcjob.as_ref().is_some_and(|j| j.pid == pid) {
            system.procs.svcjob = None;
            system
                .out
                .serial(&format!("slic: QSVCJOB ({pid}) ended; starting it again\n"));
            if let Err(e) = procs::svcjob::start(system, tx.clone()) {
                system.out.serial(&format!("slic: {e}\n"));
            }
            system.out.serial(svc::PROMPT);
        }
    }
}

/// Serve events forever. Power down leaves through `power::down`.
fn run_loop(system: &mut System, rx: &mpsc::Receiver<Event>, tx: &mpsc::Sender<Event>) -> ! {
    if system.boot.svc && system.svc_user.is_none() {
        system.svc_user = Some("*DEV".into());
    }
    loop {
        let wait = if storage::busy(system) {
            Duration::from_millis(20)
        } else {
            Duration::from_secs(5)
        };
        // What came while function 21's service tools ran goes first.
        let next = match system.deferred.pop_front() {
            Some(e) => Ok(e),
            None => rx.recv_timeout(wait),
        };
        match next {
            Err(mpsc::RecvTimeoutError::Timeout) => {
                storage::tick(system);
            }
            Ok(Event::Signal(s)) if s == libc_sigchld() => {
                let pids = sys::reap_with_status();
                reaped(system, &pids, tx);
            }
            Ok(Event::Signal(s)) if s == libc_sigusr1() => match procs::qsipanel::take() {
                // The QSI server asks for function 21; else a power down.
                Some(_) => panel_dst(system, rx, &mut |_, r| procs::qsipanel::answer(r)),
                None => power::requested(system),
            },
            // SIGTERM and SIGINT are ignored by PID 1; the reaper restarts
            // a job whose channel closed.
            Ok(
                Event::Signal(_)
                | Event::JobGone
                | Event::Qsid(guestagent::qsid::Ask::Flushed { .. }),
            ) => {}
            Ok(Event::Line(line)) => {
                if system.svc_user.is_some() {
                    console_line(system, &line);
                } else if system.complete {
                    serial_sign_on(system, &line);
                }
            }
            Ok(Event::Job(m)) => job_message(system, m),
            Ok(Event::Console(input)) => console_input(system, &input),
            Ok(Event::ConsoleJob(m)) => procs::console::from_job(system, m),
            Ok(Event::ConsoleGone(pid)) => procs::console::gone(system, pid, tx),
            Ok(Event::ConsoleLinkGone) => {
                system.out.serial("slic: console: the session ended\n");
            }
            Ok(Event::ConsoleLinkDown(e)) => {
                system
                    .out
                    .serial(&format!("slic: console: no session yet: {e}\n"));
            }
            Ok(Event::Qsid(guestagent::qsid::Ask::Dst { id })) => {
                panel_dst(system, rx, &mut |s, r| procs::qsid::answer(s, id, r));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => park(),
        }
    }
}

/// How function 21 is answered: to the partition service channel or to
/// the QSI server.
type PanelAnswer<'a> = dyn FnMut(&mut System, Option<(&str, &str)>) + 'a;

/// Control panel function 21 from the hypervisor: dedicated service
/// tools on the console, as the IPL menu offers them at a manual IPL.
/// The console's session waits behind them and comes back after; what
/// the service tools' screens do not take waits for the run loop.
fn panel_dst(system: &mut System, rx: &mpsc::Receiver<Event>, answer: &mut PanelAnswer<'_>) {
    use guestagent::qsid::text;
    use qsipart::service::msgid;
    if system.mode != IplMode::Manual {
        answer(system, Some((msgid::NOT_MANUAL, text::NOT_MANUAL)));
        return;
    }
    if !system.complete {
        answer(system, Some((msgid::DST_BUSY, text::DST_IPL)));
        return;
    }
    answer(system, None);
    system
        .out
        .serial("slic: control panel function 21: service tools on the console\n");
    system.show(::console::Command::Interrupt);
    system.panel_dst = true;
    let outcome = dst::run(system, rx);
    system.panel_dst = false;
    system.show(::console::Command::Resume);
    system.out.serial(&format!(
        "slic: function 21's service tools ended: {outcome:?}\n"
    ));
    if outcome == dst::Outcome::PerformIpl {
        power::down(system, true);
    }
}

fn spawn_signal_thread(tx: mpsc::Sender<Event>) {
    thread::spawn(move || {
        loop {
            let s = sys::wait_signal();
            if tx.send(Event::Signal(s)).is_err() {
                break;
            }
        }
    });
}

// Thin wrappers keep the libc constants inside platform::sys's scope of use.
fn libc_sigchld() -> i32 {
    sys::HANDLED[0]
}
fn libc_sigusr1() -> i32 {
    sys::HANDLED[1]
}

/// On panic: SRC and message to serial and console, then park forever.
fn install_panic_hook() {
    panic::set_hook(Box::new(|info| {
        let text = format!("{}slic panic: {info}\n", src::PANIC.line());
        console::emergency(&text);
        procs::qsid::emergency(&src::PANIC);
        park()
    }));
}

/// Sleep forever. PID 1 must not exit and a fatal SRC does not reboot.
pub fn park() -> ! {
    loop {
        thread::sleep(Duration::from_secs(3600));
    }
}

/// Input at the console's own screens once the IPL is complete: the
/// display's keys go to its session while the link is up, so this is
/// only noted.
fn console_input(system: &mut System, input: &::console::Input) {
    system.out.serial(&format!("slic: console {input:?}\n"));
}
