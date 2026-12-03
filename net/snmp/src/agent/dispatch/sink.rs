// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Where a `SET` goes: `sysContact` and `sysLocation` to `CHGSNMPA`'s
//! `SYSCONTACT` and `SYSLOC` through [`Persist`], `snmpSetSerialNo` on
//! by one. All or none: a later failure puts the earlier ones back.

use crate::agent::config::Attributes;
use crate::mib::modules::snmp::AgentStats;
use crate::mib::{Change, ErrorStatus, SetError, SetSink};
use crate::value::Value;

/// `CHGSNMPA`'s text attributes a `SET` changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAttr {
    /// `SYSCONTACT`.
    Contact,
    /// `SYSLOC`.
    Location,
}

/// Keeps a `SET`'s change in the configuration, so `CHGSNMPA`'s prompt
/// shows it and the next start keeps it.
pub trait Persist: Send {
    /// Store `value` as `attr`.
    ///
    /// # Errors
    /// Why it could not be stored.
    fn set_text(&mut self, attr: TextAttr, value: &str) -> Result<(), String>;
}

/// Keeps nothing beyond the agent's run.
#[derive(Debug, Default)]
pub struct NoPersist;

impl Persist for NoPersist {
    fn set_text(&mut self, _: TextAttr, _: &str) -> Result<(), String> {
        Ok(())
    }
}

/// The agent's [`SetSink`].
pub struct AgentSink<'a> {
    /// The store.
    pub persist: &'a mut dyn Persist,
    /// The attributes the agent serves (changed in place).
    pub attrs: &'a mut Attributes,
    /// `snmpSetSerialNo`'s keeper.
    pub stats: &'a AgentStats,
}

impl AgentSink<'_> {
    fn field(&mut self, a: TextAttr) -> &mut String {
        match a {
            TextAttr::Contact => &mut self.attrs.contact,
            TextAttr::Location => &mut self.attrs.location,
        }
    }
}

impl SetSink for AgentSink<'_> {
    fn commit(&mut self, changes: &[Change<'_>]) -> Result<(), SetError> {
        let mut done: Vec<(TextAttr, String)> = Vec::new();
        let mut serial = false;
        for (index, c) in changes.iter().enumerate() {
            let attr = match c.name {
                "sysContact" => TextAttr::Contact,
                "sysLocation" => TextAttr::Location,
                "snmpSetSerialNo" => {
                    serial = true;
                    continue;
                }
                _ => {
                    return Err(undo(self, done, index, ErrorStatus::CommitFailed));
                }
            };
            let Value::OctetString(b) = c.value else {
                return Err(undo(self, done, index, ErrorStatus::CommitFailed));
            };
            let text = String::from_utf8_lossy(b).into_owned();
            if let Err(e) = self.persist.set_text(attr, &text) {
                tracing::warn!("SET of {} not kept: {e}", c.name);
                return Err(undo(self, done, index, ErrorStatus::CommitFailed));
            }
            let old = std::mem::replace(self.field(attr), text);
            done.push((attr, old));
        }
        if serial {
            self.stats.next_serial();
        }
        Ok(())
    }
}

/// Put back what was changed before binding `index` failed.
fn undo(
    sink: &mut AgentSink<'_>,
    done: Vec<(TextAttr, String)>,
    index: usize,
    status: ErrorStatus,
) -> SetError {
    let mut status = status;
    for (attr, old) in done.into_iter().rev() {
        if sink.persist.set_text(attr, &old).is_err() {
            status = ErrorStatus::UndoFailed;
        }
        *sink.field(attr) = old;
    }
    SetError { status, index }
}
