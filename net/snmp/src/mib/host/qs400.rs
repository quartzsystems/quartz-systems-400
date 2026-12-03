// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! QS/400's own data for QS400-MIB (`net/snmp/mibs/QS400-MIB.txt`).

/// `qs400IplMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IplMode {
    /// `normal(1)`.
    Normal = 1,
    /// `manual(2)`.
    Manual = 2,
}

/// `qs400AspType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AspKind {
    /// `system(1)`: ASP 1.
    System = 1,
    /// `basic(2)`: a user ASP 2 to 32.
    Basic = 2,
    /// `primary(3)`: an independent ASP.
    Primary = 3,
    /// `secondary(4)`.
    Secondary = 4,
    /// `udfs(5)`.
    Udfs = 5,
}

/// `Qs400Protection`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protection {
    /// `unprotected(1)`.
    Unprotected = 1,
    /// `mirrored(2)`.
    Mirrored = 2,
    /// `parity(3)`.
    Parity = 3,
    /// `partial(4)`: an ASP with protected and unprotected units.
    Partial = 4,
}

/// `qs400DiskStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskStatus {
    /// `operational(1)`.
    Operational = 1,
    /// `suspended(2)`: a mirrored half not written to.
    Suspended = 2,
    /// `resuming(3)`: a mirrored half being brought in step.
    Resuming = 3,
    /// `notOperational(4)`: failing I/O.
    NotOperational = 4,
    /// `missing(5)`: not found at IPL.
    Missing = 5,
    /// `rebuilding(6)`: a parity member being rebuilt.
    Rebuilding = 6,
}

/// One ASP.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asp {
    /// `qs400AspNumber`.
    pub number: u32,
    /// Its type.
    pub kind: AspKind,
    /// Capacity in MiB.
    pub capacity_mb: u64,
    /// MiB in use.
    pub used_mb: u64,
    /// The storage threshold in percent.
    pub threshold: u32,
    /// Its disk units.
    pub units: u32,
    /// Its protection.
    pub protection: Protection,
}

/// One disk unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskUnit {
    /// `qs400DiskIndex`: the row's index (the halves of a mirrored pair
    /// share a unit number).
    pub index: u32,
    /// `qs400DiskUnit`: the unit number.
    pub number: u32,
    /// The ASP it is in.
    pub asp: u32,
    /// Its resource name (`DD001`).
    pub resource: String,
    /// Type and model (`6B22-050`).
    pub kind: String,
    /// Serial number.
    pub serial: String,
    /// Capacity in MiB.
    pub capacity_mb: u64,
    /// MiB in use.
    pub used_mb: u64,
    /// Its protection.
    pub protection: Protection,
    /// Its status.
    pub status: DiskStatus,
}

/// QS/400's system data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Qs400 {
    /// `VxRyMz`.
    pub release: String,
    /// The newest PTF applied (`QS00006`), when any.
    pub ptf_level: Option<String>,
    /// The IPL source: `A`, `B` or `D`.
    pub ipl_source: char,
    /// The IPL mode.
    pub ipl_mode: IplMode,
    /// The last reference code posted (`A900 2000`), when any.
    pub last_src: Option<String>,
    /// `QSRLNBR`.
    pub serial: String,
    /// `QMODEL`.
    pub model: String,
    /// `QSYSNAME`.
    pub sysname: String,
    /// ASPs.
    pub asps: Vec<Asp>,
    /// Disk units.
    pub units: Vec<DiskUnit>,
}
