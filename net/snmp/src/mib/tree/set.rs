// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The two-phase `SET` (RFC 3416 §4.2.5): every binding is checked
//! before any is committed, and the commit goes to the agent's sink.

use super::Tree;
use super::object::{Access, Syntax, Write};
use super::status::ErrorStatus;
use crate::oid::Oid;
use crate::value::{Value, VarBind};

/// Why a `SET` failed: the status and the binding it names (0-based).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("binding {index} failed with {status:?}")]
pub struct SetError {
    /// The error status.
    pub status: ErrorStatus,
    /// The binding, counted from 0 (the PDU's `error-index` less one).
    pub index: usize,
}

/// One checked change.
#[derive(Clone, Copy, Debug)]
pub struct Change<'a> {
    /// The object's descriptor (`sysContact`).
    pub name: &'static str,
    /// The instance.
    pub oid: &'a Oid,
    /// The new value.
    pub value: &'a Value,
}

/// Where a `SET`'s changes go: the agent writes them, all or none:
/// `sysContact` and `sysLocation` to `CHGSNMPA`'s `SYSCONTACT` and
/// `SYSLOC`; `snmpSetSerialNo` by `AgentStats::next_serial`.
pub trait SetSink {
    /// Make every change, or none.
    ///
    /// # Errors
    /// [`SetError`] with `commitFailed` (nothing changed) or `undoFailed`.
    fn commit(&mut self, changes: &[Change<'_>]) -> Result<(), SetError>;
}

impl Tree {
    /// Check every binding of a `SET` without changing anything.
    ///
    /// # Errors
    /// [`SetError`] for the first binding that cannot be set.
    pub fn set_check(&self, binds: &[VarBind]) -> Result<(), SetError> {
        for (index, vb) in binds.iter().enumerate() {
            let fail = |status| Err(SetError { status, index });
            if self.remote_for(&vb.oid).is_some() {
                return fail(ErrorStatus::NotWritable);
            }
            let Some(obj) = self.served_def(&vb.oid) else {
                return fail(ErrorStatus::NotWritable);
            };
            let Access::ReadWrite(write) = obj.access else {
                return fail(ErrorStatus::NotWritable);
            };
            if !obj.syntax.matches(&vb.value) {
                return fail(ErrorStatus::WrongType);
            }
            if let (Write::Text(max), Value::OctetString(b)) = (write, &vb.value) {
                if b.len() > max {
                    return fail(ErrorStatus::WrongLength);
                }
                // CHGSNMPA's SYSCONTACT and SYSLOC take printable text only.
                if !b.iter().all(|c| (0x20..=0x7e).contains(c)) {
                    return fail(ErrorStatus::WrongValue);
                }
            }
            let Ok(at) = self.insts.binary_search_by(|i| i.oid.cmp(&vb.oid)) else {
                return fail(ErrorStatus::NoCreation);
            };
            if binds[..index].iter().any(|b| b.oid == vb.oid) {
                // One instance set twice in one request.
                return fail(ErrorStatus::InconsistentValue);
            }
            if write == Write::TestAndIncr {
                debug_assert_eq!(obj.syntax, Syntax::Integer);
                if self.value(&self.insts[at]) != vb.value {
                    return fail(ErrorStatus::InconsistentValue);
                }
            }
        }
        Ok(())
    }

    /// Check, then commit through `sink`. Fixed instances take the new
    /// values; live ones read the agent's.
    ///
    /// # Errors
    /// [`SetError`] from the check or the sink.
    pub fn set(&mut self, binds: &[VarBind], sink: &mut dyn SetSink) -> Result<(), SetError> {
        self.set_check(binds)?;
        let changes: Vec<Change<'_>> = binds
            .iter()
            .map(|vb| Change {
                name: self.object(&vb.oid).map_or("", |o| o.name),
                oid: &vb.oid,
                value: &vb.value,
            })
            .collect();
        sink.commit(&changes)?;
        for vb in binds {
            if let Some(v) = self.fixed_mut(&vb.oid) {
                v.clone_from(&vb.value);
            }
        }
        Ok(())
    }
}
