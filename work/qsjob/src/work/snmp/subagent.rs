// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `QSNMPSA`: the subagent. It connects to the agent's channel (again
//! after a disconnection) and answers from the storage service's data
//! (request 1584), with the processors' load, main storage and the
//! uptime read here. The channel runs on a thread; the job's link stays
//! on this one, which fetches the data when the thread asks and watches
//! for the end.

use std::os::unix::net::UnixStream;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use ipc::chan::Chan;
use snmp::agent::sub::{self, Subagent};
use snmp::mib::host::{DeviceDetail, DeviceKind, Host, Snapshot};
use snmp::mib::linux::proc::{CpuTimes, load};
use stg::snmp_host::SnmpHostData;
use stg::{Client, Shared};
use wm::ctl::{FromJob, Start};

use crate::work::netsvc::Ender;

/// How long the thread waits for the job's answer.
const ASK: Duration = Duration::from_secs(10);
/// Between connection attempts.
const RETRY: Duration = Duration::from_secs(2);
/// How long the job waits for a question before looking at its end.
const TURN: Duration = Duration::from_millis(500);

/// A question from the channel's thread: where to put the data.
type Ask = Sender<Result<SnmpHostData, String>>;

/// The subagent's host: the job's data, asked for over a channel.
struct Asked {
    ask: Mutex<Sender<Ask>>,
    cpus: Mutex<Vec<CpuTimes>>,
}

impl Asked {
    fn fetch(&self) -> Option<SnmpHostData> {
        let (tx, rx) = mpsc::channel();
        self.ask.lock().ok()?.send(tx).ok()?;
        match rx.recv_timeout(ASK) {
            Ok(Ok(d)) => Some(d),
            Ok(Err(e)) => {
                eprintln!("qsjob: QSNMPSA: the storage service: {e}");
                None
            }
            Err(_) => None,
        }
    }

    /// Each processor's load since the previous read.
    fn loads(&self) -> Vec<Option<i32>> {
        let now = snmp::mib::linux::cpu_times().unwrap_or_default();
        let Ok(mut then) = self.cpus.lock() else {
            return Vec::new();
        };
        let out = now
            .iter()
            .enumerate()
            .map(|(i, n)| then.get(i).and_then(|t| load(*t, *n)))
            .collect();
        *then = now;
        out
    }
}

impl Host for Asked {
    fn snapshot(&self) -> Snapshot {
        let Some(d) = self.fetch() else {
            return Snapshot::default();
        };
        let mut resources = d.resources;
        if let Some(r) = resources.as_mut() {
            if let Ok(kb) = snmp::mib::linux::memory_kb() {
                r.memory_kb = kb;
            }
            if let Ok(up) = snmp::mib::linux::uptime() {
                r.uptime = up;
            }
            let mut loads = self.loads().into_iter();
            for dev in r
                .devices
                .iter_mut()
                .filter(|d| d.kind == DeviceKind::Processor)
            {
                dev.detail = DeviceDetail::Processor {
                    load: loads.next().flatten(),
                };
            }
        }
        Snapshot {
            system: d.system,
            network: None,
            resources,
            entities: d.entities,
            qs400: d.qs400,
        }
    }
}

/// Connect and serve, again and again.
fn channel(mut subagent: Subagent) {
    // Each different failure said once: the agent may not be up yet.
    let mut told = String::new();
    loop {
        match UnixStream::connect(sub::SOCKET) {
            Ok(s) => {
                told.clear();
                eprintln!("qsjob: QSNMPSA: connected to {}", sub::SOCKET);
                match subagent.serve(s, 0) {
                    Ok(_) => eprintln!("qsjob: QSNMPSA: the agent closed the channel"),
                    Err(e) => eprintln!("qsjob: QSNMPSA: {e}"),
                }
            }
            Err(e) => {
                let why = format!("{}: {e}", sub::SOCKET);
                if why != told {
                    eprintln!("qsjob: QSNMPSA: {why}");
                    told = why;
                }
            }
        }
        std::thread::sleep(RETRY);
    }
}

/// Run `QSNMPSA`. Never returns.
pub fn run(mut ctl: Chan, link: &Shared, start: &Start) -> ! {
    super::log_to_console();
    let (tx, rx): (Sender<Ask>, Receiver<Ask>) = mpsc::channel();
    let host = Asked {
        ask: Mutex::new(tx),
        cpus: Mutex::new(Vec::new()),
    };
    let subagent = match Subagent::new(Box::new(host)) {
        Ok(s) => s,
        Err(e) => crate::start::end(&mut ctl, &format!("QSNMPSA: {e}")),
    };
    std::thread::spawn(move || channel(subagent));
    let ender = Ender::new(&ctl, start.number);
    stg::remote::status(link, wm::job::Status::Selw, "");
    loop {
        if let Ok(reply) = rx.recv_timeout(TURN) {
            let d = link.borrow_mut().with(Client::snmp_host);
            let _ = reply.send(d);
        }
        if ender.ended(link, Duration::ZERO) {
            break;
        }
    }
    let _ = ctl.send(&FromJob::Ending {
        reason: "ENDTCPSVR".into(),
    });
    std::process::exit(0)
}
