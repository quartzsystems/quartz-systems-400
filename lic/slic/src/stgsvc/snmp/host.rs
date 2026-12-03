// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Request 1584 (`snmp_host`): the subagent `QSNMPSA`'s data, read now
//! (docs/SNMP.md §5): storage (main storage, the system ASP, the IFS),
//! the hardware as devices and entities, the active jobs as `WRKACTJOB`
//! lists them, licensed programs and PTFs, ASPs and disk units, the
//! release, the IPL and the last reference code. The job adds the
//! processors' load and the memory figures it reads itself.

use hwrsrc::{Kind, Resource};
use snmp::mib::host::{
    Asp, AspKind, Device, DeviceDetail, DeviceKind, DeviceStatus, DiskMedia, DiskStatus, DiskUnit,
    Entity, EntityClass, Installed, IplMode, Protection, Qs400, Resources, StorageArea,
    StorageKind, SwKind, SwRun, SwStatus, date_and_time,
};
use stg::snmp_host::SnmpHostData;
use wm::table::JobInfo;

use crate::ipl::system::{System, now_unix};
use crate::stgsvc::security::sysval_text;
use crate::stgsvc::units::UnitView;

/// The subagent's job and its user.
const JOB: &str = "QSNMPSA";
const USER: &str = "QTCP";

/// Answer `snmp_host` for `job`: only the subagent asks.
///
/// # Errors
/// `CPF2189` for another job.
pub fn request(system: &mut System, job: &JobInfo) -> Result<SnmpHostData, String> {
    if !job.name.trim().eq_ignore_ascii_case(JOB) || !job.user.trim().eq_ignore_ascii_case(USER) {
        return Err(format!("CPF2189 {JOB}"));
    }
    let hw = system.hw();
    let units = crate::stgsvc::units::views(system);
    Ok(SnmpHostData {
        system: None,
        resources: Some(resources(system, &hw.resources, &units)),
        entities: Some(entities(&hw.resources)),
        qs400: Some(qs400(system, &units)),
    })
}

fn utc_offset_s(system: &System) -> i32 {
    let t = sysval_text(system, "QUTCOFFSET");
    let t = t.trim();
    let (sign, digits) = match t.strip_prefix('-') {
        Some(d) => (-1, d),
        None => (1, t.trim_start_matches('+')),
    };
    let h: i32 = digits.get(..2).and_then(|d| d.parse().ok()).unwrap_or(0);
    let m: i32 = digits.get(2..4).and_then(|d| d.parse().ok()).unwrap_or(0);
    sign * (h * 3600 + m * 60)
}

/// `DateAndTime` of `unix` at `offset_s` from UTC.
fn date(unix: u64, offset_s: i32) -> Vec<u8> {
    let t = sysval::LocalTime::from_unix(unix, offset_s);
    let n = |v: u32| u8::try_from(v).unwrap_or(0);
    date_and_time(
        (u16::try_from(t.year).unwrap_or(0), n(t.month), n(t.day)),
        (n(t.hour), n(t.minute), n(t.second), 0),
        i16::try_from(offset_s / 60).unwrap_or(0),
    )
}

fn resources(system: &mut System, hw: &[Resource], units: &[UnitView]) -> Resources {
    let mem_kb = meminfo("MemTotal");
    let jobs = system.jobs.all();
    let mut storage = vec![StorageArea {
        index: 1,
        kind: StorageKind::Ram,
        descr: "Main storage".into(),
        unit: 1024,
        size: mem_kb * 1024,
        used: mem_kb.saturating_sub(meminfo("MemAvailable")) * 1024,
        failures: None,
    }];
    let (asp_total, asp_used) = crate::stgsvc::stats::asp_bytes(system);
    if asp_total > 0 {
        storage.push(StorageArea {
            index: 2,
            kind: StorageKind::FixedDisk,
            descr: "ASP 1".into(),
            unit: 4096,
            size: asp_total,
            used: asp_used,
            failures: Some(0),
        });
    }
    if let Some((size, used)) = crate::stgsvc::ifs::partition_capacity(system) {
        storage.push(StorageArea {
            index: 3,
            kind: StorageKind::FixedDisk,
            descr: "/".into(),
            unit: 4096,
            size,
            used,
            failures: None,
        });
    }
    let sw = jobs.iter().map(|j| sw_run(system, j)).collect();
    let offset = utc_offset_s(system);
    let installed = installed(system);
    Resources {
        uptime: std::fs::read_to_string("/proc/uptime")
            .ok()
            .and_then(|t| snmp::mib::linux::proc::uptime(&t))
            .unwrap_or(0),
        date: Some(date(now_unix(), offset)),
        load_device: hw
            .iter()
            .filter(|r| device_kind(r.kind).is_some())
            .position(|r| r.kind == Kind::Disk)
            .and_then(|i| u32::try_from(i + 1).ok()),
        load_parameters: Some(format!("{} {}", ipl_source(system), mode_code(system))),
        users: count(jobs.iter().filter(|j| j.kind == 'I')),
        processes: count(jobs.iter()),
        max_processes: sysval_text(system, "QMAXJOB").trim().parse().unwrap_or(0),
        memory_kb: mem_kb,
        storage,
        devices: devices(hw, units),
        jobs: sw,
        installed_change: 0,
        installed_read: 0,
        installed,
    }
}

fn count<T>(it: impl Iterator<Item = T>) -> u32 {
    u32::try_from(it.count()).unwrap_or(u32::MAX)
}

/// A `/proc/meminfo` figure in KiB; 0 when it cannot be read.
fn meminfo(key: &str) -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|t| snmp::mib::linux::proc::meminfo(&t).get(key).copied())
        .unwrap_or(0)
}

fn sw_run(system: &System, j: &JobInfo) -> SwRun {
    let (cpu_ms, _, tmp_mb, _) = crate::stgsvc::stats::job_figures(system, j.number);
    SwRun {
        index: j.number,
        name: format!("{:06}/{}/{}", j.number, j.user.trim(), j.name.trim()),
        path: j.function.trim().to_string(),
        parameters: String::new(),
        kind: sw_kind(j.kind),
        status: sw_status(j.job_status().code()),
        cpu_centis: cpu_ms / 10,
        mem_kb: tmp_mb * 1024,
    }
}

/// System jobs, monitors, readers and writers are the operating
/// system's; the rest applications.
fn sw_kind(kind: char) -> SwKind {
    match kind {
        'S' | 'X' | 'M' | 'R' | 'W' => SwKind::OperatingSystem,
        _ => SwKind::Application,
    }
}

/// `WRKACTJOB`'s status as `hrSWRunStatus`: running, waiting for an
/// event (any `...W` and held), or ready.
fn sw_status(code: &str) -> SwStatus {
    let c = code.trim();
    if c == "RUN" {
        SwStatus::Running
    } else if c.ends_with('W') || c.starts_with("HLD") || c == "SRQ" {
        SwStatus::NotRunnable
    } else {
        SwStatus::Runnable
    }
}

fn installed(system: &mut System) -> Vec<Installed> {
    let mut out = Vec::new();
    for row in crate::cpp::lpcmd::installed_rows(system) {
        let [product, option, _status, text, release] = row.as_slice() else {
            continue;
        };
        out.push(Installed {
            index: u32::try_from(out.len() + 1).unwrap_or(u32::MAX),
            name: format!("{product} {release} {option} {text}")
                .trim()
                .to_string(),
            kind: product_kind(product),
            date: None,
            product: product.clone(),
            release: release.clone(),
            ptf: None,
        });
    }
    if let Ok(db) = crate::cpp::ptfcmd::load_db(system) {
        for p in db.ptfs.values().filter(|p| {
            matches!(
                p.status,
                ptf::status::Status::TempApplied | ptf::status::Status::PermApplied
            )
        }) {
            out.push(Installed {
                index: u32::try_from(out.len() + 1).unwrap_or(u32::MAX),
                name: format!("{} PTF for {} {}", p.ptf, p.product, p.release),
                kind: product_kind(&p.product),
                date: None,
                product: p.product.clone(),
                release: p.release.clone(),
                ptf: Some(p.ptf.clone()),
            });
        }
    }
    out
}

fn product_kind(product: &str) -> SwKind {
    if product == release::PRODUCT_ID {
        SwKind::OperatingSystem
    } else {
        SwKind::Application
    }
}

fn device_kind(k: Kind) -> Option<DeviceKind> {
    Some(match k {
        Kind::Processor => DeviceKind::Processor,
        Kind::Lan | Kind::Port => DeviceKind::Network,
        Kind::Disk | Kind::Optical => DeviceKind::DiskStorage,
        Kind::Tape | Kind::TapeLibrary => DeviceKind::Tape,
        _ => return None,
    })
}

fn if_index(name: &str) -> Option<u32> {
    std::fs::read_to_string(format!("/sys/class/net/{name}/ifindex"))
        .ok()
        .and_then(|t| t.trim().parse().ok())
}

fn devices(hw: &[Resource], units: &[UnitView]) -> Vec<Device> {
    let mut out = Vec::new();
    for r in hw {
        let Some(kind) = device_kind(r.kind) else {
            continue;
        };
        let status = match r.status {
            hwrsrc::Status::Operational => DeviceStatus::Running,
            hwrsrc::Status::NotDetected => DeviceStatus::Down,
        };
        let detail = match r.kind {
            Kind::Processor => DeviceDetail::Processor { load: None },
            Kind::Lan | Kind::Port => match r.port.as_ref().and_then(|p| if_index(&p.ifname)) {
                Some(if_index) => DeviceDetail::Network { if_index },
                None => DeviceDetail::None,
            },
            Kind::Disk => DeviceDetail::Disk {
                read_only: false,
                media: DiskMedia::HardDisk,
                removable: false,
                capacity_kb: units
                    .iter()
                    .find(|u| !r.serial.is_empty() && u.serial == r.serial)
                    .map_or(0, |u| u.pages * 4),
            },
            Kind::Optical => DeviceDetail::Disk {
                read_only: true,
                media: DiskMedia::OpticalRom,
                removable: true,
                capacity_kb: 0,
            },
            _ => DeviceDetail::None,
        };
        out.push(Device {
            index: u32::try_from(out.len() + 1).unwrap_or(u32::MAX),
            kind,
            descr: format!("{} {}", r.name, r.description).trim().to_string(),
            status,
            errors: Some(0),
            detail,
        });
    }
    out
}

fn entity_class(k: Kind) -> EntityClass {
    match k {
        Kind::Bridge | Kind::Channel => EntityClass::Container,
        Kind::Lan | Kind::Storage | Kind::Comm | Kind::Memory => EntityClass::Module,
        Kind::Port => EntityClass::Port,
        Kind::Disk | Kind::Optical | Kind::Tape | Kind::TapeLibrary => EntityClass::StorageDrive,
        Kind::Processor => EntityClass::Cpu,
        Kind::Keyboard | Kind::Other => EntityClass::Other,
    }
}

/// The hardware resources as ENTITY-MIB's tree: each under its parent
/// resource, numbered among its siblings.
fn entities(hw: &[Resource]) -> Vec<Entity> {
    let index_of = |name: &str| {
        hw.iter()
            .position(|r| !name.is_empty() && r.name == name)
            .and_then(|i| u32::try_from(i + 1).ok())
            .unwrap_or(0)
    };
    let mut out: Vec<Entity> = Vec::with_capacity(hw.len());
    for (i, r) in hw.iter().enumerate() {
        let contained_in = index_of(&r.parent);
        let rel_pos = if contained_in == 0 {
            -1
        } else {
            let before = out
                .iter()
                .filter(|e| e.contained_in == contained_in)
                .count();
            i32::try_from(before + 1).unwrap_or(i32::MAX)
        };
        let model = r
            .type_model
            .as_ref()
            .map(|(t, m)| format!("{t}-{m}"))
            .unwrap_or_default();
        out.push(Entity {
            index: u32::try_from(i + 1).unwrap_or(u32::MAX),
            descr: r.description.clone(),
            contained_in,
            class: entity_class(r.kind),
            rel_pos,
            name: r.name.clone(),
            hw_rev: String::new(),
            fw_rev: String::new(),
            sw_rev: String::new(),
            serial: r.serial.clone(),
            mfg: String::new(),
            model,
            fru: !matches!(r.kind, Kind::Bridge | Kind::Channel | Kind::Processor),
        });
    }
    out
}

fn ipl_source(system: &System) -> char {
    if system.boot.ipl_d {
        'D'
    } else if system.boot.slot == licpart::Slot::B {
        'B'
    } else {
        'A'
    }
}

fn mode_code(system: &System) -> char {
    if system.mode == licpart::IplMode::Manual {
        'M'
    } else {
        'N'
    }
}

/// A unit's protection from its view's text (`None`, `Mirrored (A)`,
/// `Device parity (RAID 5)`).
fn protection(text: &str) -> Protection {
    let t = text.to_ascii_lowercase();
    if t.starts_with("mirror") {
        Protection::Mirrored
    } else if t.contains("parity") {
        Protection::Parity
    } else {
        Protection::Unprotected
    }
}

/// The ASP's protection from its units': all alike, or partial.
fn asp_protection(units: &[Protection]) -> Protection {
    match units.first() {
        None => Protection::Unprotected,
        Some(&p) if units.iter().all(|&u| u == p) => p,
        Some(_) => Protection::Partial,
    }
}

/// A unit's status from its view's text (`Active`, `Suspended`,
/// `Synchronizing 37%`, ...).
fn disk_status(text: &str) -> DiskStatus {
    let t = text.to_ascii_lowercase();
    if t.starts_with("active") || t.starts_with("operational") {
        DiskStatus::Operational
    } else if t.starts_with("suspend") {
        DiskStatus::Suspended
    } else if t.starts_with("synchron") || t.starts_with("resum") {
        DiskStatus::Resuming
    } else if t.starts_with("rebuild") {
        DiskStatus::Rebuilding
    } else if t.starts_with("missing") || t.contains("not detected") {
        DiskStatus::Missing
    } else {
        DiskStatus::NotOperational
    }
}

fn qs400(system: &mut System, units: &[UnitView]) -> Qs400 {
    let mb = |pages: u64| (pages * 4096) >> 20;
    let disk: Vec<DiskUnit> = units
        .iter()
        .map(|u| DiskUnit {
            index: u32::from(u.unit) + 1,
            number: u32::from(u.unit) + 1,
            asp: 1,
            resource: String::new(),
            kind: u.type_code.clone(),
            serial: u.serial.clone(),
            capacity_mb: mb(u.usable),
            used_mb: mb(u.used),
            protection: protection(&u.protection),
            status: disk_status(&u.status),
        })
        .collect();
    let (total, used) = crate::stgsvc::stats::asp_bytes(system);
    let threshold = system
        .storage
        .as_ref()
        .map_or(store::asp::superblock::DEFAULT_THRESHOLD, |s| {
            s.store.asp_threshold()
        });
    let prot: Vec<Protection> = disk.iter().map(|d| d.protection).collect();
    let fix = if system.fix_level.is_empty() {
        crate::cpp::ptfcmd::fix_level(system)
    } else {
        system.fix_level.clone()
    };
    let last_src = system
        .raised
        .last()
        .copied()
        .or_else(|| system.log.entries().last().map(|e| e.src))
        .map(|s| s.code.to_string());
    Qs400 {
        release: crate::cpp::ptfcmd::release_text(),
        ptf_level: (!fix.is_empty()).then_some(fix),
        ipl_source: ipl_source(system),
        ipl_mode: if system.mode == licpart::IplMode::Manual {
            IplMode::Manual
        } else {
            IplMode::Normal
        },
        last_src,
        serial: sysval_text(system, "QSRLNBR").trim().to_string(),
        model: sysval_text(system, "QMODEL").trim().to_string(),
        sysname: system.system_name().trim().to_string(),
        asps: vec![Asp {
            number: 1,
            kind: AspKind::System,
            capacity_mb: total >> 20,
            used_mb: used >> 20,
            threshold: u32::from(threshold),
            units: u32::try_from(disk.len()).unwrap_or(u32::MAX),
            protection: asp_protection(&prot),
        }],
        units: disk,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_statuses() {
        assert_eq!(sw_status("RUN"), SwStatus::Running);
        assert_eq!(sw_status("DEQW"), SwStatus::NotRunnable);
        assert_eq!(sw_status("HLD"), SwStatus::NotRunnable);
        assert_eq!(sw_status("CNDW"), SwStatus::NotRunnable);
        assert_eq!(sw_status("DSC"), SwStatus::Runnable);
        assert_eq!(sw_kind('S'), SwKind::OperatingSystem);
        assert_eq!(sw_kind('B'), SwKind::Application);
    }

    #[test]
    fn unit_texts() {
        assert_eq!(protection("None"), Protection::Unprotected);
        assert_eq!(protection("Mirrored (A)"), Protection::Mirrored);
        assert_eq!(protection("Device parity (RAID 5)"), Protection::Parity);
        assert_eq!(disk_status("Active"), DiskStatus::Operational);
        assert_eq!(disk_status("Synchronizing 37%"), DiskStatus::Resuming);
        assert_eq!(disk_status("Suspended"), DiskStatus::Suspended);
        assert_eq!(
            asp_protection(&[Protection::Mirrored, Protection::Unprotected]),
            Protection::Partial
        );
        assert_eq!(
            asp_protection(&[Protection::Mirrored, Protection::Mirrored]),
            Protection::Mirrored
        );
    }

    #[test]
    fn dates_are_local() {
        // 2026-12-03 14:05:09 UTC, five hours behind.
        let d = date(1_796_306_709, -18_000);
        assert_eq!(&d[..2], &2026u16.to_be_bytes());
        assert_eq!((d[2], d[3], d[4]), (12, 3, 9));
        assert_eq!((d[8], d[9], d[10]), (b'-', 5, 0));
    }

    #[test]
    fn entity_tree() {
        let r = |name: &str, kind, parent: &str| {
            let mut x = Resource::new(name.into(), kind, String::new(), name.into(), String::new());
            x.parent = parent.into();
            x
        };
        let hw = vec![
            r("BUS01", Kind::Bridge, ""),
            r("DC01", Kind::Storage, "BUS01"),
            r("DD001", Kind::Disk, "DC01"),
            r("DD002", Kind::Disk, "DC01"),
        ];
        let e = entities(&hw);
        assert_eq!(e[0].contained_in, 0);
        assert_eq!(e[0].rel_pos, -1);
        assert_eq!((e[2].contained_in, e[2].rel_pos), (2, 1));
        assert_eq!((e[3].contained_in, e[3].rel_pos), (2, 2));
        assert_eq!(e[3].class, EntityClass::StorageDrive);
    }
}
