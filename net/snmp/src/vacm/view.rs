// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A view tree family entry and its mask.

use crate::oid::Oid;

/// One `vacmViewTreeFamilyEntry`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewEntry {
    /// `vacmViewTreeFamilyViewName`.
    pub name: Vec<u8>,
    /// `vacmViewTreeFamilySubtree`.
    pub subtree: Oid,
    /// `vacmViewTreeFamilyMask`: one bit an arc, the first arc in the
    /// first byte's top bit; a 0 bit is a wildcard; missing bits are 1.
    pub mask: Vec<u8>,
    /// `vacmViewTreeFamilyType`: `included(1)` or `excluded(2)`.
    pub included: bool,
}

impl ViewEntry {
    /// An entry for a whole subtree, no wildcards.
    #[must_use]
    pub fn new(name: &[u8], subtree: Oid, included: bool) -> Self {
        Self {
            name: name.to_vec(),
            subtree,
            mask: Vec::new(),
            included,
        }
    }

    /// Whether `oid` is in this entry's family: as many arcs at least,
    /// and the same arcs where the mask has a 1.
    #[must_use]
    pub fn covers(&self, oid: &Oid) -> bool {
        let s = self.subtree.arcs();
        let o = oid.arcs();
        o.len() >= s.len()
            && s.iter().zip(o).enumerate().all(|(i, (a, b))| {
                let bit = self
                    .mask
                    .get(i / 8)
                    .is_none_or(|m| m & (0x80 >> (i % 8)) != 0);
                !bit || a == b
            })
    }
}
