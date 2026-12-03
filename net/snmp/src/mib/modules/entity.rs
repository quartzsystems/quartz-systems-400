// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! ENTITY-MIB (RFC 6933): the physical table, from the hardware
//! resource service's packaging tree.

use super::{i32v_u32, truth};
use crate::mib::host::{Entity, Snapshot};
use crate::mib::index::Index;
use crate::mib::{Capability, Instances, Module, Obj, Syntax};
use crate::oid::Oid;
use crate::value::Value;

const PHYS_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 47, 1, 1, 1];
const GENERAL: &[u32] = &[1, 3, 6, 1, 2, 1, 47, 1, 4];
/// `entityMIB`.
pub const ENTITY_MIB: &[u32] = &[1, 3, 6, 1, 2, 1, 47];

use Syntax::{Integer as Int, OctetString as Str};

static OBJS: &[Obj] = &[
    Obj::index("entPhysicalIndex", PHYS_ENTRY, 1, Int),
    Obj::ro("entPhysicalDescr", PHYS_ENTRY, 2, Str),
    Obj::ro("entPhysicalVendorType", PHYS_ENTRY, 3, Syntax::ObjectId),
    Obj::ro("entPhysicalContainedIn", PHYS_ENTRY, 4, Int),
    Obj::ro("entPhysicalClass", PHYS_ENTRY, 5, Int),
    Obj::ro("entPhysicalParentRelPos", PHYS_ENTRY, 6, Int),
    Obj::ro("entPhysicalName", PHYS_ENTRY, 7, Str),
    Obj::ro("entPhysicalHardwareRev", PHYS_ENTRY, 8, Str),
    Obj::ro("entPhysicalFirmwareRev", PHYS_ENTRY, 9, Str),
    Obj::ro("entPhysicalSoftwareRev", PHYS_ENTRY, 10, Str),
    // read-write in RFC 6933: the serial number is the hardware's.
    Obj::ro("entPhysicalSerialNum", PHYS_ENTRY, 11, Str),
    Obj::ro("entPhysicalMfgName", PHYS_ENTRY, 12, Str),
    Obj::ro("entPhysicalModelName", PHYS_ENTRY, 13, Str),
    // read-write in RFC 6933; QS/400 keeps no alias or asset ID.
    Obj::ro("entPhysicalAlias", PHYS_ENTRY, 14, Str),
    Obj::ro("entPhysicalAssetID", PHYS_ENTRY, 15, Str),
    Obj::ro("entPhysicalIsFRU", PHYS_ENTRY, 16, Int),
    Obj::ro("entPhysicalMfgDate", PHYS_ENTRY, 17, Str),
    Obj::ro("entPhysicalUris", PHYS_ENTRY, 18, Str),
    Obj::absent("entPhysicalUUID", PHYS_ENTRY, 19, Str),
    Obj::ro("entLastChangeTime", GENERAL, 1, Syntax::TimeTicks),
];

static ABSENT: &[(&str, &[u32])] = &[
    ("entLogicalTable", &[1, 3, 6, 1, 2, 1, 47, 1, 2]),
    ("entityMapping", &[1, 3, 6, 1, 2, 1, 47, 1, 3]),
];

/// ENTITY-MIB's physical table.
pub struct EntityMib;

impl Module for EntityMib {
    fn name(&self) -> &'static str {
        "ENTITY-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn absent_subtrees(&self) -> &'static [(&'static str, &'static [u32])] {
        ABSENT
    }

    fn capability(&self) -> Option<Capability> {
        Some(Capability {
            id: ENTITY_MIB,
            descr: "The entity MIB, physical table (RFC 6933)",
        })
    }

    fn fill(&self, snap: &Snapshot, out: &mut Instances) {
        let Some(list) = &snap.entities else { return };
        // The table is read whole at each refresh.
        out.scalar(GENERAL, 1, Value::TimeTicks(0));
        for e in list {
            row(out, e);
        }
    }
}

fn row(out: &mut Instances, e: &Entity) {
    let idx = Index::new().int(e.index);
    out.row(PHYS_ENTRY, idx.arcs())
        .col(2, Value::text(&e.descr))
        // RFC 6933: { 0 0 } when no vendor type is registered.
        .col(3, Value::ObjectId(Oid::from_slice(&[0, 0])))
        .col(4, i32v_u32(e.contained_in))
        .col(5, Value::Integer(e.class as i32))
        .col(6, Value::Integer(e.rel_pos))
        .col(7, Value::text(&e.name))
        .col(8, Value::text(&e.hw_rev))
        .col(9, Value::text(&e.fw_rev))
        .col(10, Value::text(&e.sw_rev))
        .col(11, Value::text(&e.serial))
        .col(12, Value::text(&e.mfg))
        .col(13, Value::text(&e.model))
        .col(14, Value::text(""))
        .col(15, Value::text(""))
        .col(16, truth(e.fru))
        // RFC 6933: '0000000000000000'H when the date is not known.
        .col(17, Value::OctetString(vec![0; 8]))
        .col(18, Value::text(""));
}
