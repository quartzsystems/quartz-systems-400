// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! IBM's CLIENT-MIB (`enterprises.2.6.50`, `QSYS/QANMMIB(IBMCLTM)`):
//! the objects QS/400 has data for; the rest answer `noSuchObject`.
//!
//! The names and arcs are the oracle's (`tools/conformance/oracle/snmp/
//! mibs.txt`); the member's SYNTAX clauses were not captured, so the
//! syntaxes here mirror HOST-RESOURCES-MIB's objects of the same name
//! (`NEEDS-CODY` 7 in docs/SNMP.md). Objects whose syntax or units the
//! names leave open are not served.

use super::hr::STORAGE_TYPES;
use super::hr::device::DEVICE_TYPES;
use super::{i32v, i32v_u32, truth};
use crate::mib::host::{DeviceDetail, Snapshot};
use crate::mib::index::Index;
use crate::mib::{Instances, Module, Obj, Syntax};
use crate::oid::Oid;
use crate::value::Value;

const SYSTEM_ENTRY: &[u32] = &[1, 3, 6, 1, 4, 1, 2, 6, 50, 1, 1, 1];
const STORAGE_ENTRY: &[u32] = &[1, 3, 6, 1, 4, 1, 2, 6, 50, 2, 1, 1];
const DEVICE_ENTRY: &[u32] = &[1, 3, 6, 1, 4, 1, 2, 6, 50, 2, 2, 1];
const PROC_ENTRY: &[u32] = &[1, 3, 6, 1, 4, 1, 2, 6, 50, 2, 3, 1];
const NET_ENTRY: &[u32] = &[1, 3, 6, 1, 4, 1, 2, 6, 50, 2, 4, 1];
const PRINTER_ENTRY: &[u32] = &[1, 3, 6, 1, 4, 1, 2, 6, 50, 2, 5, 1];
const DISK_ENTRY: &[u32] = &[1, 3, 6, 1, 4, 1, 2, 6, 50, 2, 6, 1];
const PART_ENTRY: &[u32] = &[1, 3, 6, 1, 4, 1, 2, 6, 50, 2, 7, 1];
const FS_ENTRY: &[u32] = &[1, 3, 6, 1, 4, 1, 2, 6, 50, 2, 8, 1];
const SW_ENTRY: &[u32] = &[1, 3, 6, 1, 4, 1, 2, 6, 50, 3, 1, 1];
const FIX_ENTRY: &[u32] = &[1, 3, 6, 1, 4, 1, 2, 6, 50, 3, 3, 1];

use Syntax::{Counter32 as C32, Integer as Int, ObjectId as Id, OctetString as Str};

static OBJS: &[Obj] = &[
    Obj::ro("clntSystemIndex", SYSTEM_ENTRY, 1, Int),
    Obj::ro("clntSysName", SYSTEM_ENTRY, 2, Str),
    Obj::ro("clntSysDescr", SYSTEM_ENTRY, 3, Str),
    // Never served: a community is a password.
    Obj::absent("clntCommunity", SYSTEM_ENTRY, 4, Str),
    Obj::absent("clntIpAddress", SYSTEM_ENTRY, 5, Syntax::IpAddress),
    Obj::absent("clntAppnCpNetId", SYSTEM_ENTRY, 6, Str),
    Obj::absent("clntMemorySize", SYSTEM_ENTRY, 7, Int),
    Obj::ro("clntSystemUpTime", SYSTEM_ENTRY, 8, Syntax::TimeTicks),
    Obj::absent("clntSystemStatus", SYSTEM_ENTRY, 9, Int),
    Obj::absent("clntSupportMibII", SYSTEM_ENTRY, 10, Int),
    Obj::absent("clntSupportHostMib", SYSTEM_ENTRY, 11, Int),
    Obj::absent("clntSupportAppnMib", SYSTEM_ENTRY, 12, Int),
    Obj::absent("clntSupportDmiMib", SYSTEM_ENTRY, 13, Int),
    Obj::absent("clntLastHwRefresh", SYSTEM_ENTRY, 14, Str),
    Obj::absent("clntLastSwRefresh", SYSTEM_ENTRY, 15, Str),
    Obj::ro("clntSysContact", SYSTEM_ENTRY, 16, Str),
    Obj::ro("clntSysLocation", SYSTEM_ENTRY, 17, Str),
    Obj::absent("clntMachineType", SYSTEM_ENTRY, 18, Str),
    Obj::ro("clntMachineModel", SYSTEM_ENTRY, 19, Str),
    Obj::absent("clntUserProfile", SYSTEM_ENTRY, 20, Str),
    Obj::absent("clntOwner", SYSTEM_ENTRY, 21, Str),
    Obj::absent("clntOwnerPhone", SYSTEM_ENTRY, 22, Str),
    Obj::absent("clntOwnerOffice", SYSTEM_ENTRY, 23, Str),
    Obj::ro("clntStorageIndex", STORAGE_ENTRY, 1, Int),
    Obj::ro("clntStorageType", STORAGE_ENTRY, 2, Id),
    Obj::ro("clntStorageDescr", STORAGE_ENTRY, 3, Str),
    Obj::ro("clntStorageAllocationUnits", STORAGE_ENTRY, 4, Int),
    Obj::ro("clntStorageSize", STORAGE_ENTRY, 5, Int),
    Obj::ro("clntStorageUsed", STORAGE_ENTRY, 6, Int),
    Obj::ro("clntStorageAllocationFailures", STORAGE_ENTRY, 7, C32),
    Obj::ro("clntDeviceIndex", DEVICE_ENTRY, 1, Int),
    Obj::ro("clntDeviceType", DEVICE_ENTRY, 2, Id),
    Obj::ro("clntDeviceDescr", DEVICE_ENTRY, 3, Str),
    Obj::ro("clntDeviceID", DEVICE_ENTRY, 4, Id),
    Obj::ro("clntDeviceStatus", DEVICE_ENTRY, 5, Int),
    Obj::ro("clntDeviceErrors", DEVICE_ENTRY, 6, C32),
    Obj::ro("clntProcessorFrwID", PROC_ENTRY, 1, Id),
    Obj::ro("clntProcessorLoad", PROC_ENTRY, 2, Int),
    Obj::ro("clntNetworkIfIndex", NET_ENTRY, 1, Int),
    Obj::ro("clntPrinterStatus", PRINTER_ENTRY, 1, Int),
    Obj::ro("clntPrinterDetectedErrorState", PRINTER_ENTRY, 2, Str),
    Obj::ro("clntDiskStorageAccess", DISK_ENTRY, 1, Int),
    Obj::ro("clntDiskStorageMedia", DISK_ENTRY, 2, Int),
    Obj::ro("clntDiskStorageRemoveble", DISK_ENTRY, 3, Int),
    Obj::ro("clntDiskStorageCapacity", DISK_ENTRY, 4, Int),
    Obj::absent("clntPartitionIndex", PART_ENTRY, 1, Int),
    Obj::absent("clntPartitionLabel", PART_ENTRY, 2, Str),
    Obj::absent("clntPartitionID", PART_ENTRY, 3, Str),
    Obj::absent("clntPartitionSize", PART_ENTRY, 4, Int),
    Obj::absent("clntPartitionFSIndex", PART_ENTRY, 5, Int),
    Obj::absent("clntFSIndex", FS_ENTRY, 1, Int),
    Obj::absent("clntFSMountPoint", FS_ENTRY, 2, Str),
    Obj::absent("clntFSRemoteMountPoint", FS_ENTRY, 3, Str),
    Obj::absent("clntFSType", FS_ENTRY, 4, Id),
    Obj::absent("clntFSAccess", FS_ENTRY, 5, Int),
    Obj::absent("clntFSBootable", FS_ENTRY, 6, Int),
    Obj::absent("clntFSStorageIndex", FS_ENTRY, 7, Int),
    Obj::absent("clntFSLastFullBackupDate", FS_ENTRY, 8, Str),
    Obj::absent("clntFSLastPartialBackupDate", FS_ENTRY, 9, Str),
    Obj::ro("clntSWInstalledIndex", SW_ENTRY, 1, Int),
    Obj::absent("clntSWInstalledManf", SW_ENTRY, 2, Str),
    Obj::absent("clntSWInstalledID", SW_ENTRY, 3, Str),
    Obj::ro("clntSWInstalledVersion", SW_ENTRY, 4, Str),
    Obj::absent("clntSWInstalledDateTime", SW_ENTRY, 5, Str),
    Obj::ro("clntSWInstalledType", SW_ENTRY, 6, Int),
    Obj::absent("clntSWInstalledPath", SW_ENTRY, 7, Str),
    Obj::absent("clntSWInstalledOption", SW_ENTRY, 8, Str),
    Obj::absent("clntSWInstalledLoad", SW_ENTRY, 9, Str),
    Obj::absent("clntSWInstalledStatus", SW_ENTRY, 10, Int),
    Obj::ro("clntSWInstalledSoftwareName", SW_ENTRY, 11, Str),
    Obj::absent("clntSWInstalledSerialNumber", SW_ENTRY, 12, Str),
    Obj::ro("clntSWFixIndex", FIX_ENTRY, 1, Int),
    Obj::ro("clntSWFixID", FIX_ENTRY, 2, Str),
];

/// CLIENT-MIB.
pub struct ClientMib;

impl Module for ClientMib {
    fn name(&self) -> &'static str {
        "CLIENT-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn fill(&self, snap: &Snapshot, out: &mut Instances) {
        system(out, snap);
        let Some(r) = &snap.resources else { return };
        for s in &r.storage {
            let (unit, size, used) = super::hr::scaled(s);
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
        for d in &r.devices {
            let idx = Index::new().int(d.index);
            out.row(DEVICE_ENTRY, idx.arcs())
                .col(1, i32v_u32(d.index))
                .col(
                    2,
                    Value::ObjectId(Oid::from_slice(DEVICE_TYPES).child(&[d.kind as u32])),
                )
                .col(3, Value::text(&d.descr))
                .col(4, Value::ObjectId(Oid::from_slice(&[0, 0])))
                .col(5, Value::Integer(d.status as i32))
                .opt(6, d.errors.map(Value::Counter32));
            detail(out, idx.arcs(), &d.detail);
        }
        let mut fix = 0u32;
        for i in &r.installed {
            if let Some(id) = &i.ptf {
                fix += 1;
                let idx = Index::new().int(fix);
                out.row(FIX_ENTRY, idx.arcs())
                    .col(1, i32v_u32(fix))
                    .col(2, Value::text(id));
                continue;
            }
            let idx = Index::new().int(i.index);
            out.row(SW_ENTRY, idx.arcs())
                .col(1, i32v_u32(i.index))
                .col(4, Value::text(&i.release))
                .col(6, Value::Integer(i.kind as i32))
                .col(11, Value::text(&i.name));
        }
    }
}

fn system(out: &mut Instances, snap: &Snapshot) {
    let (Some(s), Some(r)) = (&snap.system, &snap.resources) else {
        return;
    };
    let name = snap
        .qs400
        .as_ref()
        .map_or(s.name.as_str(), |q| q.sysname.as_str());
    let mut row = out.row(SYSTEM_ENTRY, &[1]);
    row.col(1, Value::Integer(1))
        .col(2, Value::text(name))
        .col(3, Value::text(&s.descr))
        .col(8, Value::TimeTicks(r.uptime))
        .col(16, Value::text(&s.contact))
        .col(17, Value::text(&s.location))
        .opt(19, snap.qs400.as_ref().map(|q| Value::text(&q.model)));
}

fn detail(out: &mut Instances, idx: &[u32], d: &DeviceDetail) {
    match d {
        DeviceDetail::None => {}
        DeviceDetail::Processor { load } => {
            out.row(PROC_ENTRY, idx)
                .col(1, Value::ObjectId(Oid::from_slice(&[0, 0])))
                .opt(2, load.map(Value::Integer));
        }
        DeviceDetail::Network { if_index } => {
            out.row(NET_ENTRY, idx).col(1, i32v_u32(*if_index));
        }
        DeviceDetail::Printer { status, errors } => {
            out.row(PRINTER_ENTRY, idx)
                .col(1, Value::Integer(*status as i32))
                .col(2, Value::OctetString(errors.clone()));
        }
        DeviceDetail::Disk {
            read_only,
            media,
            removable,
            capacity_kb,
        } => {
            out.row(DISK_ENTRY, idx)
                .col(1, Value::Integer(if *read_only { 2 } else { 1 }))
                .col(2, Value::Integer(*media as i32))
                .col(3, truth(*removable))
                .col(4, i32v(*capacity_kb));
        }
    }
}
