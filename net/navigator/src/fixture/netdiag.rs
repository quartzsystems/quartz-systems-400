// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The sample system's network diagnostics: `netdiag`'s canned runs
//! (`router.example` answers, `slow.example` runs until cancelled,
//! `nowhere.example` is unknown), its connections, two lines' neighbours
//! and one stopped trace; `*SERVICE` as the sample's profiles have it.

use netdiag::mem::MemDiag;

use super::has_special;

/// The sample diagnostics.
#[must_use]
pub fn sample() -> MemDiag {
    MemDiag::new(Box::new(|u| has_special(u, "*SERVICE")))
}
