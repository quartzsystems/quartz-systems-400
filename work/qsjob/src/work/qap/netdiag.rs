// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The `NetDiag` service's source on a secondary thread, which runs as
//! the session's profile already: the `NETSTAT` views and TCP/IP
//! configuration over the thread's link, the trace's commands through
//! the analyzer to the service (`manage::analyze`, `manage::service`),
//! the dump read from the IFS (`crate::work::netdiag`).

use std::rc::Rc;

use ifs::client::{IfsClient as _, read_all};
use ifs::ops::OpenArgs;
use ifs::ops::flags::O_RDONLY;
use netdiag::model::{Line, Refusal, Why};
use stg::remote::RemoteIfs;
use stg::tcp::{PanelData, TcpOp, TcpReply};
use stg::{Client as _, Shared};
use tcpcfg::resolver::HostConfig;

use super::manage;
use crate::work::netdiag::{Source, netstat_refused};

/// The thread's link.
pub struct ThreadSource(pub Shared);

impl Source for ThreadSource {
    fn host_config(&self, _user: &str) -> Option<HostConfig> {
        match self.0.borrow_mut().with(|l| l.tcp(TcpOp::HostConfig)) {
            TcpReply::HostConfig { cfg } => Some(cfg),
            _ => None,
        }
    }

    fn netstat(&self, _user: &str, what: &str, args: Vec<String>) -> Result<PanelData, Refusal> {
        let op = TcpOp::Netstat {
            what: what.into(),
            args,
        };
        match self.0.borrow_mut().with(|l| l.tcp(op)) {
            TcpReply::Panel { data } => Ok(data),
            TcpReply::Failed { note } => Err(netstat_refused(&note.msgid, &note.text)),
            _ => Err(netstat_refused("", "")),
        }
    }

    fn command(&self, _user: &str, line: &str) -> Result<(Line, String), Line> {
        let cx = manage::Ctx { shared: &self.0 };
        let reply = manage::analyze(&cx, line)
            .and_then(|r| manage::service(&cx, &r))
            .map_err(|r| Line::new(&r.message.id, r.message.text))?;
        let done = match crate::httpenv::reply::outcome(&reply.text, None) {
            Ok(m) | Err(m) => Line::new(&m.id, m.text),
        };
        Ok((done, reply.text))
    }

    fn take_file(&self, _user: &str, path: &str) -> Result<Vec<u8>, Refusal> {
        let c = RemoteIfs::new(Rc::clone(&self.0));
        let fail = |e: ifs::Errno| Refusal::new(Why::NotFound, &e.message_id(), &[path], e.text());
        let fd = c.open(path, OpenArgs::new(O_RDONLY)).map_err(fail)?;
        let r = read_all(&c, fd).map_err(fail);
        let _ = c.close(fd);
        let _ = c.unlink(path);
        r
    }
}
