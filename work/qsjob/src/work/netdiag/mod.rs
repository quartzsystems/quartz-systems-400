// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The network diagnostics as the running system answers them, for
//! Navigator's Diagnostics page (`httpnav`) and QAP's `NetDiag` service
//! (`qap`): `netdiag::Diag` over a [`Source`], what the job asks of the
//! storage service and its commands as the signed-on user.
//!
//! - The runs (ping, trace route, the connection test) are the job's
//!   threads in one table ([`jobs`]); names resolve from the TCP/IP
//!   configuration, read again at each start ([`HostNames`]).
//! - The connections and the neighbour cache are `NETSTAT`'s views
//!   (`CNN`, `CNN6`, `CNN8`, `NBR`).
//! - The communications trace is its commands, run as the user
//!   (`STRCMNTRC`, `ENDCMNTRC`, `DLTCMNTRC`, `CHKCMNTRC`, `DMPCMNTRC`),
//!   so the authority is the commands' own; the dump is read from the
//!   stream file and removed.

mod parse;

use std::net::IpAddr;
use std::sync::{Arc, OnceLock, RwLock};

use netdiag::engines::{Live, Names};
use netdiag::jobs::Jobs;
use netdiag::model::{
    Answer, ConnFilter, Connection, Line, Neighbour, Refusal, Run, Tool, Trace, TraceStart, Why,
};
use netdiag::{Diag, mem};
use stg::tcp::PanelData;
use tcpcfg::resolver::HostConfig;

/// What the diagnostics ask of the job, as `user`.
pub trait Source {
    /// The TCP/IP configuration names resolve by.
    fn host_config(&self, user: &str) -> Option<HostConfig>;
    /// A `NETSTAT` view.
    fn netstat(&self, user: &str, what: &str, args: Vec<String>) -> Result<PanelData, Refusal>;
    /// Run CL `line`: its completion and output text, or its escape.
    fn command(&self, user: &str, line: &str) -> Result<(Line, String), Line>;
    /// Stream file `path`'s bytes; the file is removed.
    fn take_file(&self, user: &str, path: &str) -> Result<Vec<u8>, Refusal>;
}

/// Names from the TCP/IP configuration last read.
#[derive(Default)]
pub struct HostNames {
    cfg: RwLock<HostConfig>,
}

impl HostNames {
    fn set(&self, hc: HostConfig) {
        *self
            .cfg
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = hc;
    }

    fn cfg(&self) -> HostConfig {
        self.cfg
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl Names for HostNames {
    fn addrs(&self, name: &str, v6: Option<bool>) -> Vec<IpAddr> {
        crate::command::nettools::resolve(&self.cfg(), name, v6)
    }

    fn name_of(&self, addr: IpAddr) -> Option<String> {
        self.cfg().name_of(addr).map(str::to_string)
    }
}

/// The job's names and runs, one of each per job.
fn shared() -> &'static (Arc<HostNames>, Jobs) {
    static S: OnceLock<(Arc<HostNames>, Jobs)> = OnceLock::new();
    S.get_or_init(|| {
        let names = Arc::new(HostNames::default());
        // BLOCKED(netdiag): DNS lookups wait for nettools::dns (agent
        // nd-dns); until then a lookup answers that it is not available.
        let live = Live {
            names: names.clone(),
            lookups: None,
        };
        (names, Jobs::new(Arc::new(live)))
    })
}

/// The diagnostics over `src`.
pub struct LiveDiag<S> {
    /// What the job is asked.
    pub src: S,
}

fn unavailable(what: &str) -> Refusal {
    Refusal::new(
        Why::Unavailable,
        "CPF9898",
        &[what],
        format!("{what} could not be read."),
    )
}

impl<S: Source> LiveDiag<S> {
    /// The lines there are, from the neighbour view's answer.
    fn nbr(&self, user: &str, line: &str) -> Result<PanelData, Refusal> {
        self.src.netstat(user, "NBR", vec![line.to_string()])
    }

    /// The jobs of connection `key`, `number/user/name` of the first.
    fn job_of(&self, user: &str, key: &str) -> String {
        self.src
            .netstat(user, "CNN8", vec![key.to_string()])
            .ok()
            .and_then(|d| parse::first_job(&d))
            .unwrap_or_default()
    }
}

/// Connections whose jobs are looked up, at most.
const JOB_LOOKUPS: usize = 64;

impl<S: Source> Diag for LiveDiag<S> {
    fn start(&self, user: &str, tool: &Tool) -> Result<u32, Refusal> {
        let (names, jobs) = shared();
        if let Some(hc) = self.src.host_config(user) {
            names.set(hc);
        }
        jobs.start(user, tool)
    }

    fn get(&self, user: &str, id: u32) -> Result<Run, Refusal> {
        shared().1.get(user, id)
    }

    fn cancel(&self, user: &str, id: u32) -> Result<Run, Refusal> {
        shared().1.cancel(user, id)
    }

    fn runs(&self, user: &str) -> Vec<Run> {
        shared().1.list(user)
    }

    fn connections(&self, user: &str, f: &ConnFilter) -> Result<Vec<Connection>, Refusal> {
        let mut all = Vec::new();
        for (what, prefix) in [("CNN", 'C'), ("CNN6", 'Z')] {
            let d = self.src.netstat(user, what, Vec::new())?;
            all.extend(parse::connections(&d, prefix));
        }
        let mut list = mem::filtered(all.iter().map(|(c, _)| c.clone()).collect(), f);
        // The jobs of the rows shown, from option 8's view.
        for c in list.iter_mut().take(JOB_LOOKUPS) {
            if let Some((_, key)) = all.iter().find(|(a, _)| a == c) {
                c.job = self.job_of(user, key);
            }
        }
        Ok(list)
    }

    fn lines(&self, user: &str) -> Result<Vec<String>, Refusal> {
        let d = self.nbr(user, "*ALL")?;
        Ok(parse::lines(&d))
    }

    fn neighbours(&self, user: &str, line: &str) -> Result<Vec<Neighbour>, Refusal> {
        let d = self.nbr(user, line)?;
        if !parse::line_ok(&d) {
            return Err(Refusal::new(
                Why::NotFound,
                "TCP9509",
                &[line],
                format!("Line {line} does not exist."),
            ));
        }
        Ok(parse::neighbours(&d, line))
    }

    fn traces(&self, user: &str) -> Result<Vec<Trace>, Refusal> {
        match self
            .src
            .command(user, "CHKCMNTRC CFGOBJ(*ALL) CFGTYPE(*ALL)")
        {
            Ok((_, text)) => Ok(parse::traces(&text)),
            // No trace at all is not a failure of the list.
            Err(l) if l.id == "CPF39B1" => Ok(Vec::new()),
            Err(l) => Err(refused(&l)),
        }
    }

    fn start_trace(&self, user: &str, t: &TraceStart) -> Answer {
        run(&self.src, user, &t.command())
    }

    fn end_trace(&self, user: &str, line: &str) -> Answer {
        run(
            &self.src,
            user,
            &format!("ENDCMNTRC CFGOBJ({line}) CFGTYPE(*LIN)"),
        )
    }

    fn delete_trace(&self, user: &str, line: &str) -> Answer {
        run(
            &self.src,
            user,
            &format!("DLTCMNTRC CFGOBJ({line}) CFGTYPE(*LIN)"),
        )
    }

    fn dump_trace(&self, user: &str, line: &str, path: &str) -> Answer {
        // BLOCKED(netdiag): DMPCMNTRC comes with nettools::trace (agent
        // nd-trace); until it is on main the command is not found.
        run(
            &self.src,
            user,
            &format!(
                "DMPCMNTRC CFGOBJ({line}) CFGTYPE(*LIN) TOSTMF('{path}') REPLACE(*YES) FORMAT(*PCAP)"
            ),
        )
    }

    fn take_dump(&self, user: &str, path: &str) -> Result<Vec<u8>, Refusal> {
        self.src.take_file(user, path)
    }
}

/// A command's escape as a refusal, its kind by the message.
fn refused(l: &Line) -> Refusal {
    let why = match l.id.as_str() {
        "CPF39A8" | "CPF2207" | "CPF9802" => Why::NotAuthorized,
        "CPF39B1" | "TCP9509" | "CPF9801" => Why::NotFound,
        "CPD0015" | "CPD0074" | "CPD0078" | "CPD0084" | "CPD0093" => Why::Invalid,
        "CPF0001" | "CPD0030" => Why::Unavailable,
        _ => Why::Failed,
    };
    Refusal::of_line(why, l)
}

/// Run `line` as `user`: its completion, or its escape as a refusal.
fn run<S: Source>(src: &S, user: &str, line: &str) -> Answer {
    src.command(user, line)
        .map(|(l, _)| l)
        .map_err(|l| refused(&l))
}

#[cfg(test)]
mod tests;

/// A `NETSTAT` view's refusal.
#[must_use]
pub fn netstat_refused(msgid: &str, text: &str) -> Refusal {
    if msgid.is_empty() {
        return unavailable("The network status");
    }
    Refusal::new(Why::Failed, msgid, &[], text)
}
