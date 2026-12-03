// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! IBM's IBM-AS400-RWS-MIB (`enterprises.2.6.11.1`,
//! `QSYS/QANMMIB(IBMRWS)`): remote workstation controllers and their
//! devices. QS/400 has none: `rwsNumCtls` is 0 and both tables are
//! empty. Syntaxes as `client.rs` says of CLIENT-MIB's.

use crate::mib::host::Snapshot;
use crate::mib::{Instances, Module, Obj, Syntax};
use crate::value::Value;

const GENERAL: &[u32] = &[1, 3, 6, 1, 4, 1, 2, 6, 11, 1, 99];
const RWS_ENTRY: &[u32] = &[1, 3, 6, 1, 4, 1, 2, 6, 11, 1, 1, 1];
const DEV_ENTRY: &[u32] = &[1, 3, 6, 1, 4, 1, 2, 6, 11, 1, 2, 1];

use Syntax::{Integer as Int, OctetString as Str};

static OBJS: &[Obj] = &[
    Obj::ro("rwsNumCtls", GENERAL, 1, Int),
    Obj::ro("rwsCtlName", RWS_ENTRY, 1, Str),
    Obj::ro("rwsOperState", RWS_ENTRY, 2, Int),
    Obj::ro("rwsAppcDevName", RWS_ENTRY, 3, Str),
    Obj::ro("rwsAppcDevState", RWS_ENTRY, 4, Int),
    Obj::ro("rwsAppcCtlName", RWS_ENTRY, 5, Str),
    Obj::ro("rwsCpName", RWS_ENTRY, 6, Str),
    Obj::ro("rwsType", RWS_ENTRY, 7, Str),
    Obj::ro("rwsModel", RWS_ENTRY, 8, Str),
    Obj::ro("rwsSerial", RWS_ENTRY, 9, Str),
    Obj::ro("rwsRelease", RWS_ENTRY, 10, Str),
    Obj::ro("rwsDevCtlName", DEV_ENTRY, 1, Str),
    Obj::ro("rwsDevName", DEV_ENTRY, 2, Str),
    Obj::ro("rwsDevOperState", DEV_ENTRY, 3, Int),
    Obj::ro("rwsDevSerial", DEV_ENTRY, 4, Str),
];

/// IBM-AS400-RWS-MIB.
pub struct RwsMib;

impl Module for RwsMib {
    fn name(&self) -> &'static str {
        "IBM-AS400-RWS-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn fill(&self, _: &Snapshot, out: &mut Instances) {
        out.scalar(GENERAL, 1, Value::Integer(0));
    }
}
