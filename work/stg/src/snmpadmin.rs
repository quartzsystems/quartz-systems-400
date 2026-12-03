// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SNMP's administration over the link (docs/SNMP.md sections 3.5 and
//! 8, request 1585 `snmp_admin`): one [`SnmpAdminOp`] answered by a
//! [`SnmpAdminReply`]. The job sets the signed-on profile before it
//! asks, so no request names a user; the service answers as the job's
//! current user, with the commands' authority and messages.
//!
//! [`Remote`] is a [`snmp::admin::SnmpAdmin`] that sends each call
//! through a [`Sender`] (the job's side; Navigator's on the job's main
//! thread, QAP's on a thread's own link).

use ipc::wire_enum;
use snmp::admin::{
    AdminError, Change, Command, Done, ErrorKind, Result, Server, SnmpAdmin, Status, View,
};
use snmp::config::record;

/// One request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SnmpAdminOp {
    /// The configuration and the jobs.
    Read,
    /// Run a configuration command.
    Run {
        /// The command.
        command: Command,
    },
    /// Start a server.
    Start {
        /// Which.
        server: Server,
        /// The trap manager's `FWDTRP`.
        forward: bool,
    },
    /// End a server.
    End {
        /// Which.
        server: Server,
    },
}

wire_enum!(SnmpAdminOp {
    0 => Read,
    1 => Run { command },
    2 => Start { server, forward },
    3 => End { server },
});

/// The answer to an [`SnmpAdminOp`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SnmpAdminReply {
    /// Refused.
    Refused {
        /// Why.
        error: AdminError,
    },
    /// Done.
    Done {
        /// Its messages.
        done: Done,
    },
    /// The configuration and the jobs.
    View {
        /// `QATOSCFG`'s records, every user's keys left out.
        records: Vec<Vec<u8>>,
        /// The jobs and the engine.
        status: Status,
    },
}

wire_enum!(SnmpAdminReply {
    0 => Refused { error },
    1 => Done { done },
    2 => View { records, status },
});

/// Sends one request as a user and gives its answer.
pub trait Sender {
    /// Send `op` as `user`.
    fn send(&self, user: &str, op: SnmpAdminOp) -> SnmpAdminReply;
}

/// An [`SnmpAdmin`] whose every call is a request through `S`.
pub struct Remote<S>(pub S);

fn unexpected() -> AdminError {
    AdminError::new(
        ErrorKind::Failed,
        "CPF9898",
        "The storage service gave an answer of another kind.",
    )
}

fn done(r: SnmpAdminReply) -> Result<Done> {
    match r {
        SnmpAdminReply::Done { done } => Ok(done),
        SnmpAdminReply::Refused { error } => Err(error),
        SnmpAdminReply::View { .. } => Err(unexpected()),
    }
}

impl<S: Sender> SnmpAdmin for Remote<S> {
    fn read(&self, user: &str) -> Result<View> {
        match self.0.send(user, SnmpAdminOp::Read) {
            SnmpAdminReply::View { records, status } => {
                let config = record::decode(&records)
                    .map_err(|e| AdminError::new(ErrorKind::Failed, "TCP4001", &e.to_string()))?;
                Ok(View { config, status })
            }
            SnmpAdminReply::Refused { error } => Err(error),
            SnmpAdminReply::Done { .. } => Err(unexpected()),
        }
    }

    fn change(&self, user: &str, change: &Change) -> Result<Done> {
        done(self.0.send(
            user,
            SnmpAdminOp::Run {
                command: change.command(),
            },
        ))
    }

    fn start(&self, user: &str, server: Server, forward: bool) -> Result<Done> {
        done(self.0.send(user, SnmpAdminOp::Start { server, forward }))
    }

    fn end(&self, user: &str, server: Server) -> Result<Done> {
        done(self.0.send(user, SnmpAdminOp::End { server }))
    }
}

/// Answer `op` from `a` as `user` (a service over memory, for tests).
pub fn serve(a: &dyn SnmpAdmin, user: &str, op: &SnmpAdminOp) -> SnmpAdminReply {
    let refused = |error| SnmpAdminReply::Refused { error };
    let ok = |r: Result<Done>| r.map_or_else(refused, |done| SnmpAdminReply::Done { done });
    match op {
        SnmpAdminOp::Read => match a.read(user) {
            Ok(v) => match record::encode(&v.config) {
                Ok(records) => SnmpAdminReply::View {
                    records,
                    status: v.status,
                },
                Err(e) => refused(AdminError::new(
                    ErrorKind::Failed,
                    "TCP4001",
                    &e.to_string(),
                )),
            },
            Err(e) => refused(e),
        },
        SnmpAdminOp::Run { .. } => refused(AdminError::new(
            ErrorKind::Failed,
            "CPF9898",
            "Only the storage service runs configuration commands.",
        )),
        SnmpAdminOp::Start { server, forward } => ok(a.start(user, *server, *forward)),
        SnmpAdminOp::End { server } => ok(a.end(user, *server)),
    }
}

#[cfg(test)]
mod tests {
    use snmp::admin::MemAdmin;
    use snmp::config::Config;

    use super::*;

    struct Loop(MemAdmin);

    impl Sender for Loop {
        fn send(&self, user: &str, op: SnmpAdminOp) -> SnmpAdminReply {
            let mut b = Vec::new();
            ipc::Wire::put(&op, &mut b);
            let op = <SnmpAdminOp as ipc::Wire>::get(&mut ipc::Dec::new(&b)).unwrap();
            serve(&self.0, user, &op)
        }
    }

    #[test]
    fn reads_and_starts_cross() {
        let r = Remote(Loop(MemAdmin::new(
            Config::default(),
            vec![1, 2, 3, 4, 5],
            Vec::new(),
            Box::new(|u, _| u == "QSECOFR"),
            0,
        )));
        let v = r.read("QSECOFR").unwrap();
        assert_eq!(v.config.communities[0].name, "public");
        assert_eq!(v.status.engine_id, vec![1, 2, 3, 4, 5]);
        assert_eq!(r.read("WEBUSER").unwrap_err().note.msgid, "CPF222E");
        r.start("QSECOFR", Server::Agent, false).unwrap();
        assert!(r.read("QSECOFR").unwrap().status.agent_active());
    }
}
