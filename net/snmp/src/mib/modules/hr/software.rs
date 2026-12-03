// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! HOST-RESOURCES-MIB's software: `hrSWRun` and `hrSWRunPerf` (one row
//! a job, as `WRKACTJOB` lists them) and `hrSWInstalled` (licensed
//! program options and PTFs).

use super::super::{i32v, i32v_u32};
use crate::mib::host::{Installed, Snapshot, SwKind, SwRun};
use crate::mib::index::Index;
use crate::mib::{Instances, Module, Obj, Syntax};
use crate::oid::Oid;
use crate::value::Value;

const SW_RUN: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 4];
const RUN_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 4, 2, 1];
const PERF_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 5, 1, 1];
const SW_INSTALLED: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 6];
const INSTALLED_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 6, 3, 1];

use Syntax::{Integer as Int, ObjectId as Id, OctetString as Str};

static OBJS: &[Obj] = &[
    Obj::ro("hrSWOSIndex", SW_RUN, 1, Int),
    Obj::ro("hrSWRunIndex", RUN_ENTRY, 1, Int),
    Obj::ro("hrSWRunName", RUN_ENTRY, 2, Str),
    Obj::ro("hrSWRunID", RUN_ENTRY, 3, Id),
    Obj::ro("hrSWRunPath", RUN_ENTRY, 4, Str),
    Obj::ro("hrSWRunParameters", RUN_ENTRY, 5, Str),
    Obj::ro("hrSWRunType", RUN_ENTRY, 6, Int),
    // read-write in RFC 2790 (invalid(4) ends it): ENDJOB ends a job.
    Obj::ro("hrSWRunStatus", RUN_ENTRY, 7, Int),
    Obj::ro("hrSWRunPerfCPU", PERF_ENTRY, 1, Int),
    Obj::ro("hrSWRunPerfMem", PERF_ENTRY, 2, Int),
    Obj::ro(
        "hrSWInstalledLastChange",
        SW_INSTALLED,
        1,
        Syntax::TimeTicks,
    ),
    Obj::ro(
        "hrSWInstalledLastUpdateTime",
        SW_INSTALLED,
        2,
        Syntax::TimeTicks,
    ),
    Obj::ro("hrSWInstalledIndex", INSTALLED_ENTRY, 1, Int),
    Obj::ro("hrSWInstalledName", INSTALLED_ENTRY, 2, Str),
    Obj::ro("hrSWInstalledID", INSTALLED_ENTRY, 3, Id),
    Obj::ro("hrSWInstalledType", INSTALLED_ENTRY, 4, Int),
    Obj::ro("hrSWInstalledDate", INSTALLED_ENTRY, 5, Str),
];

/// Text cut to an `InternationalDisplayString`'s size.
fn text(s: &str, max: usize) -> Value {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    Value::text(&s[..end])
}

fn unknown() -> Value {
    Value::ObjectId(Oid::from_slice(&[0, 0]))
}

/// The software groups.
pub struct HrSoftware;

impl Module for HrSoftware {
    fn name(&self) -> &'static str {
        "HOST-RESOURCES-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn fill(&self, snap: &Snapshot, out: &mut Instances) {
        let Some(r) = &snap.resources else { return };
        // The operating system's row: the first system job (SCPF).
        let os = r.jobs.iter().find(|j| j.kind == SwKind::OperatingSystem);
        out.scalar_opt(SW_RUN, 1, os.map(|j| i32v_u32(j.index)));
        for j in &r.jobs {
            run_row(out, j);
        }
        out.scalar(SW_INSTALLED, 1, Value::TimeTicks(r.installed_change));
        out.scalar(SW_INSTALLED, 2, Value::TimeTicks(r.installed_read));
        for i in &r.installed {
            installed_row(out, i);
        }
    }
}

fn run_row(out: &mut Instances, j: &SwRun) {
    let idx = Index::new().int(j.index);
    out.row(RUN_ENTRY, idx.arcs())
        .col(1, i32v_u32(j.index))
        .col(2, text(&j.name, 64))
        .col(3, unknown())
        .col(4, text(&j.path, 128))
        .col(5, text(&j.parameters, 128))
        .col(6, Value::Integer(j.kind as i32))
        .col(7, Value::Integer(j.status as i32));
    out.row(PERF_ENTRY, idx.arcs())
        .col(1, i32v(j.cpu_centis))
        .col(2, i32v(j.mem_kb));
}

fn installed_row(out: &mut Instances, i: &Installed) {
    let idx = Index::new().int(i.index);
    out.row(INSTALLED_ENTRY, idx.arcs())
        .col(1, i32v_u32(i.index))
        .col(2, text(&i.name, 64))
        .col(3, unknown())
        .col(4, Value::Integer(i.kind as i32))
        .opt(5, i.date.clone().map(Value::OctetString));
}
