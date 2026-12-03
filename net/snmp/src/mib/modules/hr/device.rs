// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! HOST-RESOURCES-MIB's `hrDevice` group: `hrDeviceTable` and the
//! processor, network, printer and disk tables beside it.

use super::super::{i32v, i32v_u32, truth};
use crate::mib::host::{Device, DeviceDetail, Snapshot};
use crate::mib::index::Index;
use crate::mib::{Instances, Module, Obj, Syntax};
use crate::oid::Oid;
use crate::value::Value;

const DEVICE_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 3, 2, 1];
const PROC_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 3, 3, 1];
const NET_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 3, 4, 1];
const PRINTER_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 3, 5, 1];
const DISK_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 3, 6, 1];
/// `hrDeviceTypes`.
pub const DEVICE_TYPES: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 3, 1];

use Syntax::{Integer as Int, ObjectId as Id};

static OBJS: &[Obj] = &[
    Obj::ro("hrDeviceIndex", DEVICE_ENTRY, 1, Int),
    Obj::ro("hrDeviceType", DEVICE_ENTRY, 2, Id),
    Obj::ro("hrDeviceDescr", DEVICE_ENTRY, 3, Syntax::OctetString),
    Obj::ro("hrDeviceID", DEVICE_ENTRY, 4, Id),
    Obj::ro("hrDeviceStatus", DEVICE_ENTRY, 5, Int),
    Obj::ro("hrDeviceErrors", DEVICE_ENTRY, 6, Syntax::Counter32),
    Obj::ro("hrProcessorFrwID", PROC_ENTRY, 1, Id),
    Obj::ro("hrProcessorLoad", PROC_ENTRY, 2, Int),
    Obj::ro("hrNetworkIfIndex", NET_ENTRY, 1, Int),
    Obj::ro("hrPrinterStatus", PRINTER_ENTRY, 1, Int),
    Obj::ro(
        "hrPrinterDetectedErrorState",
        PRINTER_ENTRY,
        2,
        Syntax::OctetString,
    ),
    Obj::ro("hrDiskStorageAccess", DISK_ENTRY, 1, Int),
    Obj::ro("hrDiskStorageMedia", DISK_ENTRY, 2, Int),
    Obj::ro("hrDiskStorageRemoveble", DISK_ENTRY, 3, Int),
    Obj::ro("hrDiskStorageCapacity", DISK_ENTRY, 4, Int),
];

static ABSENT: &[(&str, &[u32])] = &[
    ("hrPartitionTable", &[1, 3, 6, 1, 2, 1, 25, 3, 7]),
    ("hrFSTable", &[1, 3, 6, 1, 2, 1, 25, 3, 8]),
];

/// RFC 2790's `unknownProduct`, `{ 0 0 }`: QS/400 registers no product
/// or firmware identifiers.
fn unknown() -> Value {
    Value::ObjectId(Oid::from_slice(&[0, 0]))
}

/// `hrDevice`.
pub struct HrDevices;

impl Module for HrDevices {
    fn name(&self) -> &'static str {
        "HOST-RESOURCES-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn absent_subtrees(&self) -> &'static [(&'static str, &'static [u32])] {
        ABSENT
    }

    fn fill(&self, snap: &Snapshot, out: &mut Instances) {
        let Some(r) = &snap.resources else { return };
        for d in &r.devices {
            device_row(out, d);
        }
    }
}

fn device_row(out: &mut Instances, d: &Device) {
    let idx = Index::new().int(d.index);
    out.row(DEVICE_ENTRY, idx.arcs())
        .col(1, i32v_u32(d.index))
        .col(
            2,
            Value::ObjectId(Oid::from_slice(DEVICE_TYPES).child(&[d.kind as u32])),
        )
        .col(3, Value::text(&d.descr))
        .col(4, unknown())
        .col(5, Value::Integer(d.status as i32))
        .opt(6, d.errors.map(Value::Counter32));
    match &d.detail {
        DeviceDetail::None => {}
        DeviceDetail::Processor { load } => {
            out.row(PROC_ENTRY, idx.arcs())
                .col(1, unknown())
                .opt(2, load.map(Value::Integer));
        }
        DeviceDetail::Network { if_index } => {
            out.row(NET_ENTRY, idx.arcs()).col(1, i32v_u32(*if_index));
        }
        DeviceDetail::Printer { status, errors } => {
            out.row(PRINTER_ENTRY, idx.arcs())
                .col(1, Value::Integer(*status as i32))
                .col(2, Value::OctetString(errors.clone()));
        }
        DeviceDetail::Disk {
            read_only,
            media,
            removable,
            capacity_kb,
        } => {
            out.row(DISK_ENTRY, idx.arcs())
                .col(1, Value::Integer(if *read_only { 2 } else { 1 }))
                .col(2, Value::Integer(*media as i32))
                .col(3, truth(*removable))
                .col(4, i32v(*capacity_kb));
        }
    }
}
