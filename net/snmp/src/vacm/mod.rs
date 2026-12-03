// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The view-based access control model (RFC 3415): contexts, groups,
//! access entries and view families, and `isAccessAllowed`. [`ibm`]
//! builds the tables from IBM's configuration model.

pub mod ibm;
mod view;

use std::collections::{BTreeMap, BTreeSet};

pub use view::ViewEntry;

use crate::oid::Oid;
use crate::usm::SecurityLevel;

/// A security model as VACM names it (RFC 3411 `SnmpSecurityModel`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SecurityModel {
    /// `any(0)`: an access entry for every model.
    Any = 0,
    /// `SNMPv1(1)`, a community.
    V1 = 1,
    /// `SNMPv2c(2)`, a community.
    V2c = 2,
    /// `USM(3)`.
    Usm = 3,
}

/// Which view an access asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ViewType {
    /// Get, GetNext, GetBulk.
    Read,
    /// Set.
    Write,
    /// Notifications.
    Notify,
}

/// How an access entry's context prefix matches (`vacmAccessContextMatch`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContextMatch {
    /// `exact(1)`.
    Exact,
    /// `prefix(2)`.
    Prefix,
}

/// `isAccessAllowed`'s refusals (RFC 3415 §3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum AccessError {
    /// `notInView`.
    #[error("the object is not in the view")]
    NotInView,
    /// `noSuchView`.
    #[error("there is no such view")]
    NoSuchView,
    /// `noSuchContext`.
    #[error("there is no such context")]
    NoSuchContext,
    /// `noGroupName`.
    #[error("the principal is in no group")]
    NoGroupName,
    /// `noAccessEntry`.
    #[error("no access entry applies")]
    NoAccessEntry,
    /// `otherError`.
    #[error("access could not be decided")]
    OtherError,
}

/// One `vacmAccessEntry`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessEntry {
    /// `vacmGroupName`.
    pub group: Vec<u8>,
    /// `vacmAccessContextPrefix`.
    pub context_prefix: Vec<u8>,
    /// `vacmAccessSecurityModel`.
    pub model: SecurityModel,
    /// `vacmAccessSecurityLevel`: the lowest level it serves.
    pub level: SecurityLevel,
    /// `vacmAccessContextMatch`.
    pub context_match: ContextMatch,
    /// `vacmAccessReadViewName` (empty: none).
    pub read_view: Vec<u8>,
    /// `vacmAccessWriteViewName`.
    pub write_view: Vec<u8>,
    /// `vacmAccessNotifyViewName`.
    pub notify_view: Vec<u8>,
}

impl AccessEntry {
    fn view(&self, t: ViewType) -> &[u8] {
        match t {
            ViewType::Read => &self.read_view,
            ViewType::Write => &self.write_view,
            ViewType::Notify => &self.notify_view,
        }
    }

    fn matches_context(&self, ctx: &[u8]) -> bool {
        match self.context_match {
            ContextMatch::Exact => self.context_prefix == ctx,
            ContextMatch::Prefix => ctx.starts_with(&self.context_prefix),
        }
    }
}

/// The VACM tables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vacm {
    /// `vacmContextTable`.
    pub contexts: BTreeSet<Vec<u8>>,
    /// `vacmSecurityToGroupTable`: (model, security name) to group.
    pub groups: BTreeMap<(SecurityModel, Vec<u8>), Vec<u8>>,
    /// `vacmAccessTable`.
    pub access: Vec<AccessEntry>,
    /// `vacmViewTreeFamilyTable`.
    pub views: Vec<ViewEntry>,
}

impl Vacm {
    /// Tables with the default context `""` only.
    #[must_use]
    pub fn new() -> Self {
        let mut v = Self::default();
        v.contexts.insert(Vec::new());
        v
    }

    /// Whether `principal` (a security name under `model`) may reach
    /// `oid` through the `view_type` view in `context` at `level`
    /// (RFC 3415 §3.2).
    ///
    /// # Errors
    /// [`AccessError`].
    pub fn is_access_allowed(
        &self,
        model: SecurityModel,
        principal: &[u8],
        level: SecurityLevel,
        view_type: ViewType,
        context: &[u8],
        oid: &Oid,
    ) -> Result<(), AccessError> {
        let view = self.view_for(model, principal, level, view_type, context)?;
        if self.in_view(view, oid)? {
            Ok(())
        } else {
            Err(AccessError::NotInView)
        }
    }

    /// The view name `isAccessAllowed` would check, steps 1 to 4: what
    /// an agent asks once per request before checking each binding.
    ///
    /// # Errors
    /// [`AccessError`] but [`AccessError::NotInView`].
    pub fn view_for(
        &self,
        model: SecurityModel,
        principal: &[u8],
        level: SecurityLevel,
        view_type: ViewType,
        context: &[u8],
    ) -> Result<&[u8], AccessError> {
        if model == SecurityModel::Any {
            return Err(AccessError::OtherError);
        }
        if !self.contexts.contains(context) {
            return Err(AccessError::NoSuchContext);
        }
        let group = self
            .groups
            .get(&(model, principal.to_vec()))
            .ok_or(AccessError::NoGroupName)?;
        let entry = self
            .access
            .iter()
            .filter(|e| {
                &e.group == group
                    && e.matches_context(context)
                    && (e.model == model || e.model == SecurityModel::Any)
                    && e.level <= level
            })
            // RFC 3415's preferences in order: the model exactly, the
            // context exactly, the longest prefix, the highest level.
            .max_by_key(|e| {
                (
                    e.model == model,
                    e.context_prefix == context,
                    e.context_prefix.len(),
                    e.level,
                )
            })
            .ok_or(AccessError::NoAccessEntry)?;
        let name = entry.view(view_type);
        if name.is_empty() || !self.views.iter().any(|v| v.name == name) {
            return Err(AccessError::NoSuchView);
        }
        Ok(name)
    }

    /// Whether `oid` is in the view family `name`: the entry with the
    /// longest matching subtree decides (the greater subtree on a tie).
    ///
    /// # Errors
    /// [`AccessError::NoSuchView`] when no entry has the name.
    pub fn in_view(&self, name: &[u8], oid: &Oid) -> Result<bool, AccessError> {
        let mut any = false;
        let mut best: Option<&ViewEntry> = None;
        for v in self.views.iter().filter(|v| v.name == name) {
            any = true;
            if v.covers(oid)
                && best
                    .is_none_or(|b| (v.subtree.len(), &v.subtree) > (b.subtree.len(), &b.subtree))
            {
                best = Some(v);
            }
        }
        if !any {
            return Err(AccessError::NoSuchView);
        }
        Ok(best.is_some_and(|b| b.included))
    }
}

#[cfg(test)]
mod tests;
