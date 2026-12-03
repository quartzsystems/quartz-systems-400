// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The MIB tree: modules' instances sorted once a refresh, remote
//! subtrees asked when a request reaches them, and the two-phase `SET`.
//!
//! `get` answers an instance or `noSuchObject`/`noSuchInstance`; `next`
//! the first instance after an OID across local and remote subtrees,
//! `endOfMibView` past the last. A local instance is a binary search
//! away; a remote subtree is asked only when it comes before the next
//! local instance.

pub mod module;
pub mod object;
pub mod remote;
mod set;
pub mod status;

use module::{Capability, Cell, Instances, Module};
use object::{Access, Obj, State};
use remote::{Remote, RemoteError};

use crate::mib::host::{Host, Snapshot};
use crate::oid::Oid;
use crate::value::{Value, VarBind};

pub use set::{Change, SetError, SetSink};

/// Why a module or remote subtree cannot join the tree.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TreeError {
    /// An object is defined twice.
    #[error("object {0} is defined twice")]
    Duplicate(String),
    /// A remote subtree overlaps another or a local object.
    #[error("subtree {0} overlaps one already in the tree")]
    Overlap(String),
}

struct Def {
    oid: Oid,
    obj: Obj,
}

struct Inst {
    oid: Oid,
    cell: Cell,
    module: usize,
}

struct Region {
    root: Oid,
    remote: Box<dyn Remote>,
}

/// The tree an agent answers from.
#[derive(Default)]
pub struct Tree {
    modules: Vec<Box<dyn Module>>,
    defs: Vec<Def>,
    insts: Vec<Inst>,
    remotes: Vec<Region>,
}

impl Tree {
    /// An empty tree.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a module. Its instances appear at the next refresh.
    ///
    /// # Errors
    /// [`TreeError`] when one of its objects is already defined or lies
    /// under a remote subtree.
    pub fn add(&mut self, m: Box<dyn Module>) -> Result<(), TreeError> {
        let mut defs: Vec<Def> = m
            .objects()
            .iter()
            .map(|o| Def {
                oid: o.oid(),
                obj: *o,
            })
            .collect();
        for d in &defs {
            if self.defs.binary_search_by(|x| x.oid.cmp(&d.oid)).is_ok() {
                return Err(TreeError::Duplicate(d.oid.to_string()));
            }
            if self.remotes.iter().any(|r| d.oid.starts_with(&r.root)) {
                return Err(TreeError::Overlap(d.oid.to_string()));
            }
        }
        self.defs.append(&mut defs);
        self.defs.sort_by(|a, b| a.oid.cmp(&b.oid));
        if let Some(w) = self.defs.windows(2).find(|w| w[0].oid == w[1].oid) {
            return Err(TreeError::Duplicate(w[0].oid.to_string()));
        }
        self.modules.push(m);
        Ok(())
    }

    /// Answer the subtree `root` from `remote`.
    ///
    /// # Errors
    /// [`TreeError::Overlap`] when `root` overlaps another remote subtree
    /// or a local object.
    pub fn add_remote(&mut self, root: Oid, remote: Box<dyn Remote>) -> Result<(), TreeError> {
        let clash = self
            .remotes
            .iter()
            .any(|r| r.root.starts_with(&root) || root.starts_with(&r.root))
            || self
                .defs
                .iter()
                .any(|d| d.oid.starts_with(&root) || root.starts_with(&d.oid));
        if clash {
            return Err(TreeError::Overlap(root.to_string()));
        }
        let at = self.remotes.partition_point(|r| r.root < root);
        self.remotes.insert(at, Region { root, remote });
        self.insts
            .retain(|i| !self.remotes.iter().any(|r| i.oid.starts_with(&r.root)));
        Ok(())
    }

    /// Stop answering the remote subtree `root`. Whether it was there.
    pub fn remove_remote(&mut self, root: &Oid) -> bool {
        let n = self.remotes.len();
        self.remotes.retain(|r| &r.root != root);
        n != self.remotes.len()
    }

    /// The remote subtrees' roots, in order.
    pub fn remote_roots(&self) -> impl Iterator<Item = &Oid> {
        self.remotes.iter().map(|r| &r.root)
    }

    /// Read `host` and remake every local instance.
    pub fn refresh(&mut self, host: &dyn Host) {
        self.refresh_with(&host.snapshot());
    }

    /// Remake every local instance from `snap`.
    pub fn refresh_with(&mut self, snap: &Snapshot) {
        let mut insts = Vec::with_capacity(self.insts.len());
        for (i, m) in self.modules.iter().enumerate() {
            let mut out = Instances::new();
            m.fill(snap, &mut out);
            insts.extend(out.items.into_iter().map(|(oid, cell)| Inst {
                oid,
                cell,
                module: i,
            }));
        }
        insts.retain(|i| !self.remotes.iter().any(|r| i.oid.starts_with(&r.root)));
        insts.sort_by(|a, b| a.oid.cmp(&b.oid));
        insts.dedup_by(|b, a| {
            let same = a.oid == b.oid;
            if same {
                tracing::warn!(oid = %a.oid, "an instance was made twice");
            }
            same
        });
        self.insts = insts;
    }

    /// The modules, in the order added.
    pub fn modules(&self) -> impl Iterator<Item = &dyn Module> {
        self.modules.iter().map(AsRef::as_ref)
    }

    /// Every module's `sysORTable` row.
    #[must_use]
    pub fn capabilities(&self) -> Vec<Capability> {
        self.modules.iter().filter_map(|m| m.capability()).collect()
    }

    /// The local instances' count.
    #[must_use]
    pub fn len(&self) -> usize {
        self.insts.len()
    }

    /// Whether there are no local instances.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.insts.is_empty()
    }

    /// The object `oid` is an instance of (or is), when a module defines it.
    #[must_use]
    pub fn object(&self, oid: &Oid) -> Option<&Obj> {
        let at = self.defs.partition_point(|d| d.oid <= *oid);
        let d = self.defs.get(at.checked_sub(1)?)?;
        oid.starts_with(&d.oid).then_some(&d.obj)
    }

    fn remote_for(&self, oid: &Oid) -> Option<&Region> {
        self.remotes.iter().find(|r| oid.starts_with(&r.root))
    }

    fn value(&self, i: &Inst) -> Value {
        match &i.cell {
            Cell::Fixed(v) => v.clone(),
            Cell::Live(k) => self.modules[i.module].live(*k),
        }
    }

    /// The instance `oid`'s value or the exception a `GET` answers.
    ///
    /// # Errors
    /// [`RemoteError`] when a remote subtree did not answer.
    pub fn get(&self, oid: &Oid) -> Result<Value, RemoteError> {
        if let Some(r) = self.remote_for(oid) {
            return r.remote.get(oid);
        }
        match self.object(oid) {
            Some(o) if o.readable() => {}
            _ => return Ok(Value::NoSuchObject),
        }
        Ok(match self.insts.binary_search_by(|i| i.oid.cmp(oid)) {
            Ok(at) => match self.value(&self.insts[at]) {
                // A live value the module no longer has.
                v if v.is_exception() => Value::NoSuchInstance,
                v => v,
            },
            Err(_) => Value::NoSuchInstance,
        })
    }

    /// The first instance after `oid`, or `endOfMibView` with `oid`.
    ///
    /// # Errors
    /// [`RemoteError`] when a remote subtree did not answer.
    pub fn next(&self, oid: &Oid) -> Result<VarBind, RemoteError> {
        let mut from = oid.clone();
        loop {
            let local = self.insts.partition_point(|i| i.oid <= from);
            let local = self.insts.get(local);
            // Remote subtrees not wholly before `from` and before the
            // local candidate.
            let first = self
                .remotes
                .partition_point(|r| r.root < from && !from.starts_with(&r.root));
            for r in &self.remotes[first..] {
                if local.is_some_and(|l| l.oid < r.root) {
                    break;
                }
                if let Some(vb) = r.remote.next(&from)? {
                    if vb.oid > from && vb.oid.starts_with(&r.root) {
                        return Ok(vb);
                    }
                    tracing::warn!(oid = %vb.oid, root = %r.root, "a remote subtree answered out of order");
                }
            }
            let Some(l) = local else {
                return Ok(VarBind::new(oid.clone(), Value::EndOfMibView));
            };
            match self.value(l) {
                v if v.is_exception() => from = l.oid.clone(),
                v => return Ok(VarBind::new(l.oid.clone(), v)),
            }
        }
    }

    /// The first instance after `oid` that `keep` accepts (a v1
    /// request passes over `Counter64`s; a view passes over what it
    /// excludes), or `endOfMibView`.
    ///
    /// # Errors
    /// [`RemoteError`] when a remote subtree did not answer.
    pub fn next_where(
        &self,
        oid: &Oid,
        mut keep: impl FnMut(&VarBind) -> bool,
    ) -> Result<VarBind, RemoteError> {
        let mut at = oid.clone();
        loop {
            let vb = self.next(&at)?;
            if vb.value == Value::EndOfMibView || keep(&vb) {
                return Ok(if vb.value == Value::EndOfMibView {
                    VarBind::new(oid.clone(), Value::EndOfMibView)
                } else {
                    vb
                });
            }
            at = vb.oid;
        }
    }

    fn fixed_mut(&mut self, oid: &Oid) -> Option<&mut Value> {
        let at = self.insts.binary_search_by(|i| i.oid.cmp(oid)).ok()?;
        match &mut self.insts[at].cell {
            Cell::Fixed(v) => Some(v),
            Cell::Live(_) => None,
        }
    }

    fn served_def(&self, oid: &Oid) -> Option<&Obj> {
        self.object(oid)
            .filter(|o| o.state == State::Served && matches!(o.access, Access::ReadWrite(_)))
    }
}
