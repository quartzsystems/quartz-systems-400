// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Starting: who the job is, the link to the storage service, then the
//! job's role.

use std::path::Path;

use ipc::chan::Chan;
use stg::{Client, JobInfo, Link};
use wm::ctl::{FromJob, ToJob};

/// Run the job. Never returns.
pub fn run() -> ! {
    crate::platform::stack::install();
    let mut ctl = match Chan::from_stdin() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("qsjob: no control channel: {e}");
            std::process::exit(1);
        }
    };
    let start = match ctl.recv::<ToJob>() {
        Ok(ToJob::Start { start }) => start,
        Ok(other) => end(&mut ctl, &format!("expected the start, got {other:?}")),
        Err(e) => end(&mut ctl, &format!("control channel: {e}")),
    };
    crate::platform::sfwerr::install(start.number);
    let link = match Chan::connect(Path::new(stg::SOCKET)) {
        Ok(c) => Link::over(c),
        Err(e) => end(&mut ctl, &format!("storage service: {e}")),
    };
    let link = link.shared();
    let hello = link.borrow_mut().hello(JobInfo {
        name: start.name.clone(),
        user: start.user.clone(),
        number: start.number,
        kind: start.kind,
        // A prestart job is PJ, a child job batch immediate (BCI).
        subtype: if start.role == "PRESTART" {
            'J'
        } else if start.role == crate::qsh::child::ROLE {
            'D'
        } else {
            ' '
        },
        subsystem: start.subsystem.clone(),
        pid: std::process::id(),
        handle: start.handle,
        jobd: start.jobd.clone(),
        class: start.class.clone(),
        pool: start.pool.clone(),
        ..JobInfo::default()
    });
    match hello {
        Ok(Ok(())) => {}
        Ok(Err(e)) => end(&mut ctl, &format!("storage service: {e}")),
        Err(e) => end(&mut ctl, &format!("storage service: {e}")),
    }
    crate::work::dirsrv::names::install(start.number);
    let _ = ctl.send(&FromJob::Ready {
        pid: std::process::id(),
    });
    match start.role.as_str() {
        "QSVCJOB" => crate::console::serve(ctl, &link, &start),
        "MONITOR" => crate::work::monitor::run(ctl, &link, &start),
        "BATCH" => crate::work::batch::run(ctl, &link, &start),
        "INTER" => crate::work::inter::run(ctl, &link, &start),
        "SYSTEM" => crate::work::sysjob::run(ctl, &link, &start),
        "TELNET" => crate::work::telnet::run(ctl, &link, &start),
        "CONSOLE" => crate::work::consdev::run(ctl, &link, &start),
        "HTTPADM" => crate::work::httpadm::run(ctl, &link, &start),
        "HTTPNAV" => crate::work::httpnav::run(ctl, &link, &start),
        "HTTPAFW" => crate::work::httpafw::run(ctl, &link, &start),
        "HOSTSVRD" => crate::work::hostsvr::daemon::run(ctl, &link, &start),
        crate::work::ddm::ROLE => crate::work::ddm::listener::run(ctl, &link, &start),
        servers::framework::HTTP_ROLE => crate::work::httpsvr::run(ctl, &link, &start),
        "PRESTART" => crate::work::hostsvr::prestart::run(ctl, &link, &start),
        "NTP" => crate::work::ntp::run(ctl, &link, &start),
        crate::work::snmp::AGENT_ROLE => crate::work::snmp::agent::run(ctl, &link, &start),
        crate::work::snmp::SUBAGENT_ROLE => crate::work::snmp::subagent::run(ctl, &link, &start),
        crate::work::snmp::TRAP_ROLE => crate::work::snmp::trapmgr::run(ctl, &link, &start),
        "LPD" => crate::work::lpd::run(ctl, &link, &start),
        "FTP" => crate::work::ftp::run(ctl, &link, &start),
        "FTPSESS" => crate::work::ftp::session(ctl, &link, &start),
        "QAP" => crate::work::qap::listener::run(ctl, &link, &start),
        "QSI" => crate::work::qsi::listener::run(ctl, &link, &start),
        crate::work::netsvr::ROLE => crate::work::netsvr::server::role(ctl, &link, &start),
        crate::work::dirsrv::instance::ROLE => {
            crate::work::dirsrv::instance::run(ctl, &link, &start)
        }
        crate::work::dirsrv::publish::ROLE => crate::work::dirsrv::publish::run(ctl, &link, &start),
        "QAPCNN" => crate::work::qap::conn::run(ctl, &link, &start),
        crate::qsh::child::ROLE => crate::qsh::child::run(ctl, &link, &start),
        other => end(&mut ctl, &format!("no role {other}")),
    }
}

/// Tell the parent why, and exit.
pub fn end(ctl: &mut Chan, reason: &str) -> ! {
    let _ = ctl.send(&FromJob::Ending {
        reason: reason.to_string(),
    });
    std::process::exit(1)
}
