// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The subagent's groups over QS/400's process messages (feature
//! `wire`): the storage service sends them to `QSNMPSA` (request 1584).

use ipc::{Dec, Wire, WireError, wire_enum, wire_struct};

use super::{
    Asp, AspKind, Device, DeviceDetail, DeviceKind, DeviceStatus, DiskMedia, DiskStatus, DiskUnit,
    Entity, EntityClass, Installed, IplMode, PrinterStatus, Protection, Qs400, Resources,
    StorageArea, StorageKind, SwKind, SwRun, SwStatus, System,
};
use crate::oid::Oid;

impl Wire for Oid {
    fn put(&self, out: &mut Vec<u8>) {
        self.arcs().to_vec().put(out);
    }

    fn get(d: &mut Dec<'_>) -> Result<Self, WireError> {
        Ok(Oid::from_slice(&Vec::<u32>::get(d)?))
    }
}

wire_struct!(System {
    descr,
    object_id,
    contact,
    name,
    location,
    services,
    auth_traps
});

wire_enum!(StorageKind {
    1 => Other, 2 => Ram, 3 => VirtualMemory, 4 => FixedDisk, 5 => RemovableDisk,
    7 => CompactDisc, 10 => NetworkDisk,
});
wire_struct!(StorageArea {
    index,
    kind,
    descr,
    unit,
    size,
    used,
    failures
});
wire_enum!(DeviceKind {
    1 => Other, 3 => Processor, 4 => Network, 5 => Printer, 6 => DiskStorage, 18 => Tape,
});
wire_enum!(DeviceStatus {
    1 => Unknown, 2 => Running, 3 => Warning, 4 => Testing, 5 => Down,
});
wire_enum!(PrinterStatus {
    1 => Other, 2 => Unknown, 3 => Idle, 4 => Printing, 5 => Warmup,
});
wire_enum!(DiskMedia {
    1 => Other, 2 => Unknown, 3 => HardDisk, 5 => OpticalRom, 7 => OpticalRw, 8 => RamDisk,
});
wire_enum!(DeviceDetail {
    0 => None,
    1 => Processor { load },
    2 => Network { if_index },
    3 => Printer { status, errors },
    4 => Disk { read_only, media, removable, capacity_kb },
});
wire_struct!(Device {
    index,
    kind,
    descr,
    status,
    errors,
    detail
});
wire_enum!(SwKind {
    1 => Unknown, 2 => OperatingSystem, 3 => DeviceDriver, 4 => Application,
});
wire_enum!(SwStatus {
    1 => Running, 2 => Runnable, 3 => NotRunnable, 4 => Invalid,
});
wire_struct!(SwRun {
    index,
    name,
    path,
    parameters,
    kind,
    status,
    cpu_centis,
    mem_kb
});
wire_struct!(Installed {
    index,
    name,
    kind,
    date,
    product,
    release,
    ptf
});
wire_struct!(Resources {
    uptime,
    date,
    load_device,
    load_parameters,
    users,
    processes,
    max_processes,
    memory_kb,
    storage,
    devices,
    jobs,
    installed_change,
    installed_read,
    installed
});
wire_enum!(EntityClass {
    1 => Other, 3 => Chassis, 4 => Backplane, 5 => Container, 6 => PowerSupply,
    9 => Module, 10 => Port, 12 => Cpu, 15 => StorageDrive,
});
wire_struct!(Entity {
    index,
    descr,
    contained_in,
    class,
    rel_pos,
    name,
    hw_rev,
    fw_rev,
    sw_rev,
    serial,
    mfg,
    model,
    fru
});

wire_enum!(IplMode { 1 => Normal, 2 => Manual });
wire_enum!(AspKind {
    1 => System, 2 => Basic, 3 => Primary, 4 => Secondary, 5 => Udfs,
});
wire_enum!(Protection {
    1 => Unprotected, 2 => Mirrored, 3 => Parity, 4 => Partial,
});
wire_enum!(DiskStatus {
    1 => Operational, 2 => Suspended, 3 => Resuming, 4 => NotOperational, 5 => Missing,
    6 => Rebuilding,
});
wire_struct!(Asp {
    number,
    kind,
    capacity_mb,
    used_mb,
    threshold,
    units,
    protection
});
wire_struct!(DiskUnit {
    index,
    number,
    asp,
    resource,
    kind,
    serial,
    capacity_mb,
    used_mb,
    protection,
    status
});
wire_struct!(Qs400 {
    release,
    ptf_level,
    ipl_source,
    ipl_mode,
    last_src,
    serial,
    model,
    sysname,
    asps,
    units
});

#[cfg(test)]
mod tests {
    use super::super::Host;
    use super::super::MemHost;

    #[test]
    fn the_sample_round_trips() {
        let h = MemHost::sample();
        let groups = (h.system(), h.resources(), h.entities(), h.qs400());
        let bytes = ipc::encode(&groups);
        assert_eq!(ipc::decode(&bytes).ok(), Some(groups));
    }
}
