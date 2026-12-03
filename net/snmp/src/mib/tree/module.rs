// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A MIB module: its objects and the instances it makes from a
//! snapshot, with the table helper.

use super::object::Obj;
use crate::mib::host::Snapshot;
use crate::oid::Oid;
use crate::value::Value;

/// A `sysORTable` row (RFC 3418): what a module adds to the agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capability {
    /// `sysORID`: the MIB module's identity.
    pub id: &'static [u32],
    /// `sysORDescr`.
    pub descr: &'static str,
}

/// One MIB module (or a part of one) in the tree.
pub trait Module: Send + Sync {
    /// The MIB's name (`IF-MIB`).
    fn name(&self) -> &'static str;

    /// Every leaf object it knows, served or not.
    fn objects(&self) -> &'static [Obj];

    /// Tables and groups of its MIB it does not serve (`noSuchObject`),
    /// named for docs/SNMP.md §10.
    fn absent_subtrees(&self) -> &'static [(&'static str, &'static [u32])] {
        &[]
    }

    /// Its `sysORTable` row, when it has one.
    fn capability(&self) -> Option<Capability> {
        None
    }

    /// Its instances from `snap`. Order does not matter; the tree sorts.
    fn fill(&self, snap: &Snapshot, out: &mut Instances);

    /// A live instance's value now (see [`Instances::live`]).
    fn live(&self, _key: u32) -> Value {
        Value::NoSuchInstance
    }
}

/// An instance's value: fixed at the refresh, or read when asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Taken at the refresh.
    Fixed(Value),
    /// Read from the module at each request ([`Module::live`]).
    Live(u32),
}

/// The instances a module makes, in any order.
#[derive(Debug, Default)]
pub struct Instances {
    pub(crate) items: Vec<(Oid, Cell)>,
}

impl Instances {
    /// An empty list.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A scalar: `base.arc.0`.
    pub fn scalar(&mut self, base: &[u32], arc: u32, v: Value) {
        self.items.push((instance(base, arc, &[0]), Cell::Fixed(v)));
    }

    /// A scalar when there is a value; none (`noSuchInstance`) otherwise.
    pub fn scalar_opt(&mut self, base: &[u32], arc: u32, v: Option<Value>) {
        if let Some(v) = v {
            self.scalar(base, arc, v);
        }
    }

    /// A scalar read from the module at each request.
    pub fn live(&mut self, base: &[u32], arc: u32, key: u32) {
        self.items
            .push((instance(base, arc, &[0]), Cell::Live(key)));
    }

    /// A row of a table under `entry` with `index`.
    pub fn row<'a>(&'a mut self, entry: &'a [u32], index: &'a [u32]) -> Row<'a> {
        Row {
            out: self,
            entry,
            index,
        }
    }

    /// The number of instances.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// One row of a table: columns by arc. A column left out is a hole
/// (`noSuchInstance`), and `GetNext` passes over it.
pub struct Row<'a> {
    out: &'a mut Instances,
    entry: &'a [u32],
    index: &'a [u32],
}

impl Row<'_> {
    /// Column `col`.
    pub fn col(&mut self, col: u32, v: Value) -> &mut Self {
        self.out
            .items
            .push((instance(self.entry, col, self.index), Cell::Fixed(v)));
        self
    }

    /// Column `col` when there is a value.
    pub fn opt(&mut self, col: u32, v: Option<Value>) -> &mut Self {
        if let Some(v) = v {
            self.col(col, v);
        }
        self
    }

    /// Column `col` read at each request.
    pub fn live(&mut self, col: u32, key: u32) -> &mut Self {
        self.out
            .items
            .push((instance(self.entry, col, self.index), Cell::Live(key)));
        self
    }
}

fn instance(base: &[u32], arc: u32, index: &[u32]) -> Oid {
    let mut v = Vec::with_capacity(base.len() + 1 + index.len());
    v.extend_from_slice(base);
    v.push(arc);
    v.extend_from_slice(index);
    Oid::from_slice(&v)
}
