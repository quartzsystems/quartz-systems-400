// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The application trace's requests over the link (tags 1610 and
//! 1611): the servers of the jobs ask whether their application is
//! traced (`TRCTCPAPP`) and send their records. The service keeps the
//! traces (`stgsvc/nettrace.rs`) and applies their filters; a job only
//! buffers a session's records until its user is known.

use ipc::wire_struct;

/// One record a server sends for an application trace.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppRec {
    /// Microseconds since the epoch.
    pub time: u64,
    /// The job, `number/user/name`.
    pub job: String,
    /// The session's user; empty before sign-on or with none.
    pub user: String,
    /// The peer, `address:port`; empty for none.
    pub remote: String,
    /// The local end, `address:port`; empty for none.
    pub local: String,
    /// 0 received, 1 sent, 2 an event of the server.
    pub dir: u8,
    /// The line or the event.
    pub text: String,
}

wire_struct!(AppRec {
    time,
    job,
    user,
    remote,
    local,
    dir,
    text
});
