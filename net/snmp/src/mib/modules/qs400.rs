// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! QS400-MIB, Quartz's own (`net/snmp/mibs/QS400-MIB.txt`, under
//! `oid::arcs::QS400`): the release, PTF level, IPL, the last reference
//! code, the system values naming the system, ASPs and disk units.
//! `tests/qs400_mib.rs` holds this file and the MIB text to each other.

use super::{g32, i32v_u32};
use crate::mib::host::{Asp, DiskUnit, Snapshot};
use crate::mib::index::Index;
use crate::mib::{Capability, Instances, Module, Obj, Syntax};
use crate::oid::arcs::QS400;
use crate::value::Value;

const SYSTEM: &[u32] = &[1, 3, 6, 1, 4, 1, crate::oid::QUARTZ_PEN, 400, 1, 1];
const ASP_ENTRY: &[u32] = &[1, 3, 6, 1, 4, 1, crate::oid::QUARTZ_PEN, 400, 1, 2, 1];
const DISK_ENTRY: &[u32] = &[1, 3, 6, 1, 4, 1, crate::oid::QUARTZ_PEN, 400, 1, 3, 1];
/// `qs400MessageInfo`: the objects of `qs400MessageTrap`.
pub const MESSAGE: &[u32] = &[1, 3, 6, 1, 4, 1, crate::oid::QUARTZ_PEN, 400, 1, 4];
/// `qs400MessageTrap`, `qs400Notifications.0.1`.
pub const MESSAGE_TRAP: &[u32] = &[1, 3, 6, 1, 4, 1, crate::oid::QUARTZ_PEN, 400, 2, 0, 1];

use Syntax::{Gauge32 as G32, Integer as Int, OctetString as Str};

static OBJS: &[Obj] = &[
    Obj::ro("qs400Release", SYSTEM, 1, Str),
    Obj::ro("qs400PtfLevel", SYSTEM, 2, Str),
    Obj::ro("qs400IplSource", SYSTEM, 3, Int),
    Obj::ro("qs400IplMode", SYSTEM, 4, Int),
    Obj::ro("qs400LastSrc", SYSTEM, 5, Str),
    Obj::ro("qs400SerialNumber", SYSTEM, 6, Str),
    Obj::ro("qs400Model", SYSTEM, 7, Str),
    Obj::ro("qs400SystemName", SYSTEM, 8, Str),
    Obj::index("qs400AspNumber", ASP_ENTRY, 1, Int),
    Obj::ro("qs400AspType", ASP_ENTRY, 2, Int),
    Obj::ro("qs400AspCapacity", ASP_ENTRY, 3, G32),
    Obj::ro("qs400AspUsed", ASP_ENTRY, 4, G32),
    Obj::ro("qs400AspPercentUsed", ASP_ENTRY, 5, G32),
    Obj::ro("qs400AspThreshold", ASP_ENTRY, 6, Int),
    Obj::ro("qs400AspUnits", ASP_ENTRY, 7, G32),
    Obj::ro("qs400AspProtection", ASP_ENTRY, 8, Int),
    Obj::index("qs400DiskIndex", DISK_ENTRY, 1, Int),
    Obj::ro("qs400DiskUnit", DISK_ENTRY, 2, Int),
    Obj::ro("qs400DiskAsp", DISK_ENTRY, 3, Int),
    Obj::ro("qs400DiskResource", DISK_ENTRY, 4, Str),
    Obj::ro("qs400DiskType", DISK_ENTRY, 5, Str),
    Obj::ro("qs400DiskSerial", DISK_ENTRY, 6, Str),
    Obj::ro("qs400DiskCapacity", DISK_ENTRY, 7, G32),
    Obj::ro("qs400DiskUsed", DISK_ENTRY, 8, G32),
    Obj::ro("qs400DiskProtection", DISK_ENTRY, 9, Int),
    Obj::ro("qs400DiskStatus", DISK_ENTRY, 10, Int),
    Obj::notify("qs400MsgId", MESSAGE, 1, Str),
    Obj::notify("qs400MsgSeverity", MESSAGE, 2, Int),
    Obj::notify("qs400MsgText", MESSAGE, 3, Str),
];

/// QS400-MIB.
pub struct Qs400Mib;

impl Module for Qs400Mib {
    fn name(&self) -> &'static str {
        "QS400-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn capability(&self) -> Option<Capability> {
        Some(Capability {
            id: QS400,
            descr: "QS/400's own MIB (QS400-MIB)",
        })
    }

    fn fill(&self, snap: &Snapshot, out: &mut Instances) {
        let Some(q) = &snap.qs400 else { return };
        out.scalar(SYSTEM, 1, Value::text(&q.release));
        out.scalar_opt(SYSTEM, 2, q.ptf_level.as_deref().map(Value::text));
        let source = match q.ipl_source {
            'A' => Some(1),
            'B' => Some(2),
            'D' => Some(3),
            _ => None,
        };
        out.scalar_opt(SYSTEM, 3, source.map(Value::Integer));
        out.scalar(SYSTEM, 4, Value::Integer(q.ipl_mode as i32));
        out.scalar_opt(SYSTEM, 5, q.last_src.as_deref().map(Value::text));
        out.scalar(SYSTEM, 6, Value::text(&q.serial));
        out.scalar(SYSTEM, 7, Value::text(&q.model));
        out.scalar(SYSTEM, 8, Value::text(&q.sysname));
        for a in &q.asps {
            asp_row(out, a);
        }
        for d in &q.units {
            disk_row(out, d);
        }
    }
}

fn asp_row(out: &mut Instances, a: &Asp) {
    let pct = (a.used_mb * 100).checked_div(a.capacity_mb).unwrap_or(0);
    let idx = Index::new().int(a.number);
    out.row(ASP_ENTRY, idx.arcs())
        .col(2, Value::Integer(a.kind as i32))
        .col(3, g32(a.capacity_mb))
        .col(4, g32(a.used_mb))
        .col(5, g32(pct))
        .col(6, i32v_u32(a.threshold))
        .col(7, Value::Gauge32(a.units))
        .col(8, Value::Integer(a.protection as i32));
}

fn disk_row(out: &mut Instances, d: &DiskUnit) {
    let idx = Index::new().int(d.index);
    out.row(DISK_ENTRY, idx.arcs())
        .col(2, i32v_u32(d.number))
        .col(3, i32v_u32(d.asp))
        .col(4, Value::text(&d.resource))
        .col(5, Value::text(&d.kind))
        .col(6, Value::text(&d.serial))
        .col(7, g32(d.capacity_mb))
        .col(8, g32(d.used_mb))
        .col(9, Value::Integer(d.protection as i32))
        .col(10, Value::Integer(d.status as i32));
}
