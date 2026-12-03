// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `QTOMEAPI`: the SNMP manager API for ILE programs (docs/SNMP.md
//! §14), bound as `*SYSTEM` imports like `QGLDCLNT`'s, over the `snmp`
//! crate's client; and `QTOSSAPI`, the DPI subagent API, every function
//! refused (§15).
//!
//! [`api`] holds the functions as Rust over the job ([`state`] keeps a
//! job's control blocks; [`mem`] reads and writes the program's
//! structures); [`abi`] gives each its C-linkage entry; [`header`] the
//! shipped `QSYSINC` members the entries are held to. What a function
//! asks the system (the versions `CHGSNMPA` allows, an SNMP user's keys)
//! comes through [`source`], which the job sets.

#![deny(missing_docs)]
#![allow(
    clippy::too_many_arguments,
    clippy::similar_names,
    clippy::many_single_char_names,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::wildcard_imports
)]

pub mod abi;
pub mod api;
pub mod consts;
pub mod header;
pub mod mem;
pub mod source;
pub mod state;

pub use source::{Allowed, Source, UserAnswer, UserKeys, set_source};

/// The manager API's service program.
pub const SRVPGM: &str = "QTOMEAPI";
/// The DPI subagent API's service program.
pub const DPI_SRVPGM: &str = "QTOSSAPI";

/// Every procedure by export name, with its code address.
#[must_use]
pub fn procedures() -> Vec<(&'static str, usize)> {
    abi::procedures()
}

/// Installs the procedures into a job.
pub fn install(job: &mut mi::Job) {
    for (name, addr) in procedures() {
        job.act.system.insert(name.to_string(), addr);
        // RPG upper-cases an EXTPROC name it was not given quoted.
        job.act.system.insert(name.to_ascii_uppercase(), addr);
    }
}

/// Sets the job's CCSID, the code page OIDs, hosts and users cross in.
pub fn configure(job: &mi::Job, ccsid: u16) {
    state::set_ccsid(job, ccsid);
}

/// Forgets a job's control blocks as the job goes away.
pub fn uninstall(job: &mut mi::Job) {
    state::forget(job);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_procedure_is_bound_from_its_service_program() {
        let ours: HashSet<&str> = procedures().iter().map(|(n, _)| *n).collect();
        assert_eq!(ours.len(), procedures().len(), "a name twice");
        let listed: HashSet<&str> = ile::SNMP_PROCS.iter().map(|(n, _)| *n).collect();
        assert_eq!(ours, listed);
        for (n, _, _) in abi::table() {
            assert_eq!(ile::system_srvpgm(n), Some(SRVPGM), "{n}");
        }
        for (n, _) in abi::dpi_table() {
            assert_eq!(ile::system_srvpgm(n), Some(DPI_SRVPGM), "{n}");
        }
    }
}
