// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! HOST-RESOURCES-MIB (RFC 2790): `hrSystem` and `hrStorage` here,
//! devices and software in the files beside.

pub mod device;
pub mod software;

use super::{i32v, i32v_u32};
use crate::mib::host::{Snapshot, StorageArea};
use crate::mib::index::Index;
use crate::mib::{Capability, Instances, Module, Obj, Syntax};
use crate::oid::Oid;
use crate::value::Value;

/// `host` (`mib-2.25`).
pub const HOST: &[u32] = &[1, 3, 6, 1, 2, 1, 25];
const HR_SYSTEM: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 1];
const HR_STORAGE: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 2];
const STORAGE_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 2, 3, 1];
/// `hrStorageTypes`.
pub const STORAGE_TYPES: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 2, 1];
/// `hostResourcesMibModule`.
pub const HR_MODULE: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 7, 1];

use Syntax::{Integer as Int, OctetString as Str};

static OBJS: &[Obj] = &[
    Obj::ro("hrSystemUptime", HR_SYSTEM, 1, Syntax::TimeTicks),
    // The three read-write objects of hrSystem are read-only: the clock
    // and the IPL source are set with CHGSYSVAL and the panel.
    Obj::ro("hrSystemDate", HR_SYSTEM, 2, Str),
    Obj::ro("hrSystemInitialLoadDevice", HR_SYSTEM, 3, Int),
    Obj::ro("hrSystemInitialLoadParameters", HR_SYSTEM, 4, Str),
    Obj::ro("hrSystemNumUsers", HR_SYSTEM, 5, Syntax::Gauge32),
    Obj::ro("hrSystemProcesses", HR_SYSTEM, 6, Syntax::Gauge32),
    Obj::ro("hrSystemMaxProcesses", HR_SYSTEM, 7, Int),
    Obj::ro("hrMemorySize", HR_STORAGE, 2, Int),
    Obj::ro("hrStorageIndex", STORAGE_ENTRY, 1, Int),
    Obj::ro("hrStorageType", STORAGE_ENTRY, 2, Syntax::ObjectId),
    Obj::ro("hrStorageDescr", STORAGE_ENTRY, 3, Str),
    Obj::ro("hrStorageAllocationUnits", STORAGE_ENTRY, 4, Int),
    // read-write in RFC 2790: an ASP's size is its disk units'.
    Obj::ro("hrStorageSize", STORAGE_ENTRY, 5, Int),
    Obj::ro("hrStorageUsed", STORAGE_ENTRY, 6, Int),
    Obj::ro(
        "hrStorageAllocationFailures",
        STORAGE_ENTRY,
        7,
        Syntax::Counter32,
    ),
];

/// `hrSystem` and `hrStorage`.
pub struct HrSystem;

impl Module for HrSystem {
    fn name(&self) -> &'static str {
        "HOST-RESOURCES-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn capability(&self) -> Option<Capability> {
        Some(Capability {
            id: HR_MODULE,
            descr: "The host resources MIB (RFC 2790)",
        })
    }

    fn fill(&self, snap: &Snapshot, out: &mut Instances) {
        let Some(r) = &snap.resources else { return };
        out.scalar(HR_SYSTEM, 1, Value::TimeTicks(r.uptime));
        out.scalar_opt(HR_SYSTEM, 2, r.date.clone().map(Value::OctetString));
        out.scalar_opt(HR_SYSTEM, 3, r.load_device.map(i32v_u32));
        out.scalar_opt(HR_SYSTEM, 4, r.load_parameters.as_deref().map(Value::text));
        out.scalar(HR_SYSTEM, 5, Value::Gauge32(r.users));
        out.scalar(HR_SYSTEM, 6, Value::Gauge32(r.processes));
        out.scalar(HR_SYSTEM, 7, i32v_u32(r.max_processes));
        out.scalar(HR_STORAGE, 2, i32v(r.memory_kb));
        for s in &r.storage {
            storage_row(out, s);
        }
    }
}

/// The largest `Integer32`.
const I32_MAX: u64 = 0x7fff_ffff;

/// The allocation unit and the size and use in units: the unit doubles
/// until the size fits an `Integer32` (RFC 2790 caps both at 2^31-1).
#[must_use]
pub fn scaled(s: &StorageArea) -> (u64, u64, u64) {
    let mut unit = u64::from(s.unit.max(1));
    while s.size / unit > I32_MAX && unit < (1 << 40) {
        unit *= 2;
    }
    (unit, s.size / unit, s.used.div_ceil(unit))
}

fn storage_row(out: &mut Instances, s: &StorageArea) {
    let (unit, size, used) = scaled(s);
    let idx = Index::new().int(s.index);
    out.row(STORAGE_ENTRY, idx.arcs())
        .col(1, i32v_u32(s.index))
        .col(
            2,
            Value::ObjectId(Oid::from_slice(STORAGE_TYPES).child(&[s.kind as u32])),
        )
        .col(3, Value::text(&s.descr))
        .col(4, i32v(unit))
        .col(5, i32v(size))
        .col(6, i32v(used))
        .opt(7, s.failures.map(Value::Counter32));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mib::host::StorageKind;

    #[test]
    fn units_scale_until_the_size_fits() {
        let s = StorageArea {
            index: 1,
            kind: StorageKind::FixedDisk,
            descr: String::new(),
            unit: 4096,
            size: 40 << 40,
            used: (10 << 40) + 1,
            failures: None,
        };
        let (unit, size, used) = scaled(&s);
        assert_eq!(unit, 32768);
        assert!(size <= I32_MAX);
        assert_eq!(size * unit, 40 << 40);
        assert_eq!(used, (10u64 << 40) / unit + 1);
    }
}
