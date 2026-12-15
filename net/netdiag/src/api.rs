// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! [`Diag`]: the diagnostics as a page or a client has them, every call
//! as the signed-on user. The runs are [`crate::jobs::Jobs`]'; the lists
//! are what `NETSTAT` and the neighbour APIs show; the communications
//! trace is its commands (`STRCMNTRC`, `ENDCMNTRC`, `DLTCMNTRC`,
//! `CHKCMNTRC`, `DMPCMNTRC`), so their authority (`*SERVICE`) and their
//! messages are the commands' own.

use crate::model::{
    Answer, ConnFilter, Connection, Neighbour, Refusal, Run, Tool, Trace, TraceStart,
};

/// The diagnostics.
pub trait Diag {
    /// Start `tool` for `user`: the run's number.
    fn start(&self, user: &str, tool: &Tool) -> Result<u32, Refusal>;
    /// Run `id` as it stands.
    fn get(&self, user: &str, id: u32) -> Result<Run, Refusal>;
    /// Cancel run `id`.
    fn cancel(&self, user: &str, id: u32) -> Result<Run, Refusal>;
    /// The user's runs, newest first.
    fn runs(&self, user: &str) -> Vec<Run>;
    /// The connections and listeners `NETSTAT` lists, filtered.
    fn connections(&self, user: &str, filter: &ConnFilter) -> Result<Vec<Connection>, Refusal>;
    /// The line descriptions (for the neighbour list and the trace).
    fn lines(&self, user: &str) -> Result<Vec<String>, Refusal>;
    /// The neighbour cache of `line` (`*ALL` for every line).
    fn neighbours(&self, user: &str, line: &str) -> Result<Vec<Neighbour>, Refusal>;
    /// The communications traces (`CHKCMNTRC`).
    fn traces(&self, user: &str) -> Result<Vec<Trace>, Refusal>;
    /// `STRCMNTRC`.
    fn start_trace(&self, user: &str, t: &TraceStart) -> Answer;
    /// `ENDCMNTRC`.
    fn end_trace(&self, user: &str, line: &str) -> Answer;
    /// `DLTCMNTRC`.
    fn delete_trace(&self, user: &str, line: &str) -> Answer;
    /// `DMPCMNTRC ... FORMAT(*PCAP)` into stream file `path`.
    fn dump_trace(&self, user: &str, line: &str, path: &str) -> Answer;
    /// The stream file `path` a dump wrote, then removed.
    fn take_dump(&self, user: &str, path: &str) -> Result<Vec<u8>, Refusal>;
}

/// Where a page puts `user`'s dump of `line` before handing it over.
pub fn dump_path(user: &str, line: &str) -> String {
    format!(
        "/tmp/qsdiag-{}-{}.pcap",
        user.to_ascii_lowercase(),
        line.to_ascii_lowercase()
    )
}
