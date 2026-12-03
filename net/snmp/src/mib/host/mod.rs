// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! What the MIB modules read: a [`Host`] gives a [`Snapshot`] in groups.
//!
//! The groups split between QS/400's two SNMP jobs (docs/SNMP.md §4, §5):
//!
//! | Group | Served by | Modules |
//! |---|---|---|
//! | [`System`] | the agent `QTMSNMP` (and the subagent, for CLIENT-MIB's system row) | SNMPv2-MIB, CLIENT-MIB |
//! | [`Network`] | the agent `QTMSNMP`: the kernel's view through `mib::linux` | IF-MIB, IP-MIB, IP-FORWARD-MIB, TCP-MIB, UDP-MIB |
//! | [`Resources`] | the subagent `QSNMPSA`, from the storage service (request 1584) | HOST-RESOURCES-MIB, CLIENT-MIB |
//! | [`Entity`] list | the subagent, from the hardware resource service | ENTITY-MIB |
//! | [`Qs400`] | the subagent, from the storage service | QS400-MIB |
//!
//! A group a side does not serve is `None`, and the modules over it
//! make no instances. Absent data is never invented: a field that is
//! `None` is a hole in its table (`noSuchInstance`).

mod mem;
mod net;
mod qs400;
mod res;
mod system;
#[cfg(feature = "wire")]
mod wire;

pub use mem::MemHost;
pub use net::{
    AddrOrigin, AddrStatus, IfAddr, IfCounters, IfStatus, Interface, Neighbor, NeighborState,
    Network, Route, RouteKind, TcpConn, TcpState, UdpEndpoint, if_type, route_proto,
};
pub use qs400::{Asp, AspKind, DiskStatus, DiskUnit, IplMode, Protection, Qs400};
pub use res::{
    Device, DeviceDetail, DeviceKind, DeviceStatus, DiskMedia, Entity, EntityClass, Installed,
    PrinterStatus, Resources, StorageArea, StorageKind, SwKind, SwRun, SwStatus,
};
pub use system::System;

/// The data the modules answer from, read once a refresh.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// SNMPv2-MIB's system group.
    pub system: Option<System>,
    /// Interfaces, addresses, routes, sockets and protocol counters.
    pub network: Option<Network>,
    /// Host resources.
    pub resources: Option<Resources>,
    /// The physical entities.
    pub entities: Option<Vec<Entity>>,
    /// QS/400's own data.
    pub qs400: Option<Qs400>,
}

/// A source of the data, group by group. Each side implements the groups
/// it serves (the table above); the rest stay `None`.
pub trait Host {
    /// The system group.
    fn system(&self) -> Option<System> {
        None
    }

    /// The network.
    fn network(&self) -> Option<Network> {
        None
    }

    /// Host resources.
    fn resources(&self) -> Option<Resources> {
        None
    }

    /// The physical entities.
    fn entities(&self) -> Option<Vec<Entity>> {
        None
    }

    /// QS/400's own data.
    fn qs400(&self) -> Option<Qs400> {
        None
    }

    /// Every group at once.
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            system: self.system(),
            network: self.network(),
            resources: self.resources(),
            entities: self.entities(),
            qs400: self.qs400(),
        }
    }
}

/// `DateAndTime` (RFC 2579): 11 bytes, local time with its offset from UTC.
#[must_use]
pub fn date_and_time(
    (year, month, day): (u16, u8, u8),
    (hour, minute, second, deci): (u8, u8, u8, u8),
    utc_offset_minutes: i16,
) -> Vec<u8> {
    let [yh, yl] = year.to_be_bytes();
    let sign = if utc_offset_minutes < 0 { b'-' } else { b'+' };
    let off = utc_offset_minutes.unsigned_abs();
    let (oh, om) = (off / 60, off % 60);
    vec![
        yh,
        yl,
        month,
        day,
        hour,
        minute,
        second,
        deci,
        sign,
        u8::try_from(oh).unwrap_or(0),
        u8::try_from(om).unwrap_or(0),
    ]
}
