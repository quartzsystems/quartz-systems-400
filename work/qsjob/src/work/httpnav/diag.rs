// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The Diagnostics page's source as the user: the storage service's
//! `NETSTAT` views and TCP/IP configuration on the job's thread, the
//! trace's commands through the analyzer, the dump read from the IFS
//! (`crate::work::netdiag`).

use ifs::client::{IfsClient as _, read_all};
use ifs::ops::OpenArgs;
use ifs::ops::flags::O_RDONLY;
use netdiag::model::{Line, Refusal, Why};
use stg::Client as _;
use stg::remote::RemoteIfs;
use stg::tcp::{PanelData, TcpOp, TcpReply};
use tcpcfg::resolver::HostConfig;

use super::Link;
use crate::work::netdiag::{Source, netstat_refused};
use crate::work::web::bridge::Main;

/// The job's thread, as the diagnostics ask it.
pub struct LiveSource {
    /// The job's thread.
    pub link: Link,
}

fn gone() -> Refusal {
    let g = super::gone();
    Refusal::new(Why::Unavailable, &g.id, &[], g.text)
}

/// Read `path` and remove it, as the job's user.
fn take(m: &Main, path: &str) -> Result<Vec<u8>, Refusal> {
    let c = RemoteIfs::new(m.link.clone());
    let fail = |e: ifs::Errno| Refusal::new(Why::NotFound, &e.message_id(), &[path], e.text());
    let fd = c.open(path, OpenArgs::new(O_RDONLY)).map_err(fail)?;
    let r = read_all(&c, fd).map_err(fail);
    let _ = c.close(fd);
    let _ = c.unlink(path);
    r
}

impl Source for LiveSource {
    fn host_config(&self, user: &str) -> Option<HostConfig> {
        self.link
            .read(user, |m| match m.ask(|l| l.tcp(TcpOp::HostConfig)) {
                TcpReply::HostConfig { cfg } => Some(cfg),
                _ => None,
            })
    }

    fn netstat(&self, user: &str, what: &str, args: Vec<String>) -> Result<PanelData, Refusal> {
        let what = what.to_string();
        let reply = self.link.read(user, move |m| {
            Some(m.ask(|l| l.tcp(TcpOp::Netstat { what, args })))
        });
        match reply {
            Some(TcpReply::Panel { data }) => Ok(data),
            Some(TcpReply::Failed { note }) => Err(netstat_refused(&note.msgid, &note.text)),
            Some(_) => Err(netstat_refused("", "")),
            None => Err(gone()),
        }
    }

    fn command(&self, user: &str, line: &str) -> Result<(Line, String), Line> {
        match self.link.run_text(user, line) {
            Ok((m, text)) => Ok((Line::new(&m.id, m.text), text)),
            Err(m) => Err(Line::new(&m.id, m.text)),
        }
    }

    fn take_file(&self, user: &str, path: &str) -> Result<Vec<u8>, Refusal> {
        let p = path.to_string();
        self.link
            .read(user, move |m| Some(take(m, &p)))
            .unwrap_or_else(|| Err(gone()))
    }
}
