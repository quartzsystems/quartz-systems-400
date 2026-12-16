// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The connection traces (`TRCCNN`) and application traces
//! (`TRCTCPAPP`) of the system, in the storage service. A connection
//! trace is a `nettools::trace::cnn::Table` with a thread reading every
//! link's frames (`AF_PACKET` with no link chosen) into it until
//! `SET(*OFF)` or `SET(*END)` takes it out. An application trace is a
//! `nettools::trace::app::Trace` the servers of the jobs fill through
//! the link (`apptrc_on`, `apptrc_emit`). Both live in memory and are
//! gone after an IPL, as the system's trace buffers are.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nettools::msg::Msg;
use nettools::sys::Capture;
use nettools::trace::app::{self, App, Dir};
use nettools::trace::cnn::{self, Entry, Status, Table};
use nettools::trace::msg as tmsg;

use crate::ipl::system::System;

fn cnn_registry() -> MutexGuard<'static, cnn::Registry> {
    static R: OnceLock<Mutex<cnn::Registry>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(cnn::Registry::default()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn app_registry() -> MutexGuard<'static, app::Registry> {
    static R: OnceLock<Mutex<app::Registry>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(app::Registry::default()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Microseconds since the epoch.
pub fn now_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_micros()).unwrap_or(u64::MAX))
}

/// `QTIMZON`'s offset from UTC at `at_us`, in seconds.
pub fn offset(system: &System, at_us: u64) -> i64 {
    system
        .sysvals
        .as_ref()
        .and_then(|v| v.get("QTIMZON").ok())
        .and_then(|v| sysval::tz::find(v.text().trim()))
        .map_or(0, |z| i64::from(z.offset_at(at_us / 1_000_000)))
}

// --- connection traces

/// `TRCCNN SET(*ON)`: the table made (its name), its capture started.
pub fn cnn_start(t: Table) -> Result<(String, Msg), Msg> {
    let (entry, done) = cnn_registry().start(t)?;
    let name = entry.lock().name.clone();
    let e = entry.clone();
    // Opened before the command ends, so frames sent at once are traced.
    let cap = Capture::open_all();
    if let Err(err) = std::thread::Builder::new()
        .name(format!("trccnn-{}", name.to_ascii_lowercase()))
        .spawn(move || capture(&e, cap))
    {
        let _ = cnn_registry().take(&name, now_us());
        return Err(tmsg::cnn_failed(&err.to_string()));
    }
    Ok((name, done))
}

/// `TRCCNN SET(*OFF)` and `SET(*END)`: the table taken out.
pub fn cnn_take(name: &str) -> Result<Table, Msg> {
    cnn_registry().take(name, now_us())
}

/// Each link's name and its line description, by interface index,
/// read again every few seconds.
struct Links {
    at: Option<Instant>,
    map: HashMap<i32, (String, Option<String>)>,
}

impl Links {
    fn get(&mut self, index: i32) -> (String, Option<String>) {
        let stale = self
            .at
            .is_none_or(|at| at.elapsed() > Duration::from_secs(5));
        if stale {
            self.map.clear();
            self.at = Some(Instant::now());
        }
        self.map
            .entry(index)
            .or_insert_with(|| {
                let ifname = nettools::sys::ifname(index).unwrap_or_default();
                let line = crate::stgsvc::cmn::lock()
                    .state
                    .lines()
                    .find(|l| !ifname.is_empty() && l.ifname == ifname)
                    .map(|l| l.name.clone());
                (ifname, line)
            })
            .clone()
    }
}

/// The capture thread: every link's frames into the table until it is
/// taken out or stops.
fn capture(e: &Entry, cap: std::io::Result<Capture>) {
    let mut cap = match cap {
        Ok(c) => c,
        Err(err) => {
            let mut t = e.lock();
            t.status = Status::Failed;
            t.failure = Some(err.to_string());
            return;
        }
    };
    let mut links = Links {
        at: None,
        map: HashMap::new(),
    };
    let mut buf = vec![0u8; 65_536];
    while !e.stop.load(Ordering::SeqCst) {
        match cap.next_on(&mut buf, Duration::from_millis(200)) {
            Ok(Some((n, sent, index))) => {
                let (ifname, line) = links.get(index);
                let kept = n.min(buf.len());
                let len = u32::try_from(n).unwrap_or(u32::MAX);
                if !e
                    .lock()
                    .frame(now_us(), sent, &ifname, line.as_deref(), &buf[..kept], len)
                {
                    return;
                }
            }
            Ok(None) => {}
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

// --- application traces

/// `TRCTCPAPP SET(*ON)`.
pub fn app_on(t: app::Trace) -> Result<Msg, Msg> {
    app_registry().on(t)
}

/// `TRCTCPAPP SET(*OFF)` and `SET(*END)`.
pub fn app_take(a: App) -> Result<app::Trace, Msg> {
    app_registry().take(a, now_us())
}

/// `TRCTCPAPP SET(*CHK)`.
pub fn app_check(a: App) -> Msg {
    app_registry().check(a)
}

/// The jobs a server of `a` runs in, by name: only they send its
/// records.
fn server_job(a: App, job: &str) -> bool {
    let j = job.trim().to_ascii_uppercase();
    match a {
        App::Ftp => j.starts_with("QTFTP"),
        App::Telnet => j.starts_with("QTVTELNET") || j.starts_with("QTVDEVICE"),
        App::Ntp => j.starts_with("QTOTNTP"),
        _ => false,
    }
}

/// `apptrc_on`: whether application `number` is traced and collecting,
/// asked by job `job`.
pub fn apptrc_on(number: u8, job: &str) -> bool {
    App::from_number(number)
        .filter(|a| server_job(*a, job))
        .is_some_and(|a| app_registry().watch(a).is_some())
}

/// `apptrc_emit`: a server's records; `false` once not traced.
pub fn apptrc_emit(number: u8, job: &str, recs: Vec<stg::trace::AppRec>) -> bool {
    let Some(a) = App::from_number(number).filter(|a| server_job(*a, job)) else {
        return false;
    };
    let addr = |s: &str| s.parse::<SocketAddr>().ok();
    let recs = recs
        .into_iter()
        .map(|r| app::Rec {
            time: r.time,
            remote: addr(&r.remote),
            local: addr(&r.local),
            job: r.job,
            user: r.user,
            dir: match r.dir {
                0 => Dir::In,
                1 => Dir::Out,
                _ => Dir::Event,
            },
            text: r.text,
        })
        .collect();
    app_registry().emit(a, recs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_servers_jobs_send() {
        assert!(server_job(App::Ftp, "QTFTP01234"));
        assert!(!server_job(App::Ftp, "QPADEV0001"));
        assert!(server_job(App::Ntp, "QTOTNTP"));
        assert!(!server_job(App::Ddm, "QRWTSRVR"));
        assert!(!apptrc_on(App::Ftp.number(), "QPADEV0001"));
    }
}
