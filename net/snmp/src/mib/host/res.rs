// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Host resources (RFC 2790) and physical entities (RFC 6933): what the
//! subagent reads from the storage and hardware resource services.

/// `hrStorageType` registrations (RFC 2790 `hrStorageTypes`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageKind {
    /// `hrStorageOther(1)`.
    Other = 1,
    /// `hrStorageRam(2)`: main storage.
    Ram = 2,
    /// `hrStorageVirtualMemory(3)`.
    VirtualMemory = 3,
    /// `hrStorageFixedDisk(4)`: an ASP, the IFS.
    FixedDisk = 4,
    /// `hrStorageRemovableDisk(5)`.
    RemovableDisk = 5,
    /// `hrStorageCompactDisc(7)`.
    CompactDisc = 7,
    /// `hrStorageNetworkDisk(10)`: a remote mount.
    NetworkDisk = 10,
}

/// One storage area: main storage, an ASP, the IFS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageArea {
    /// `hrStorageIndex`.
    pub index: u32,
    /// Its kind.
    pub kind: StorageKind,
    /// `hrStorageDescr`.
    pub descr: String,
    /// The size of its allocation unit in bytes.
    pub unit: u32,
    /// Its size in bytes.
    pub size: u64,
    /// Bytes in use.
    pub used: u64,
    /// Allocations refused for want of space, when counted.
    pub failures: Option<u32>,
}

/// `hrDeviceType` registrations (RFC 2790 `hrDeviceTypes`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    /// `hrDeviceOther(1)`.
    Other = 1,
    /// `hrDeviceProcessor(3)`.
    Processor = 3,
    /// `hrDeviceNetwork(4)`.
    Network = 4,
    /// `hrDevicePrinter(5)`.
    Printer = 5,
    /// `hrDeviceDiskStorage(6)`.
    DiskStorage = 6,
    /// `hrDeviceTape(18)`.
    Tape = 18,
}

/// `hrDeviceStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceStatus {
    /// `unknown(1)`.
    Unknown = 1,
    /// `running(2)`.
    Running = 2,
    /// `warning(3)`.
    Warning = 3,
    /// `testing(4)`.
    Testing = 4,
    /// `down(5)`.
    Down = 5,
}

/// `hrPrinterStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrinterStatus {
    /// `other(1)`.
    Other = 1,
    /// `unknown(2)`.
    Unknown = 2,
    /// `idle(3)`.
    Idle = 3,
    /// `printing(4)`.
    Printing = 4,
    /// `warmup(5)`.
    Warmup = 5,
}

/// `hrDiskStorageMedia`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskMedia {
    /// `other(1)`.
    Other = 1,
    /// `unknown(2)`.
    Unknown = 2,
    /// `hardDisk(3)`.
    HardDisk = 3,
    /// `opticalDiskROM(5)`.
    OpticalRom = 5,
    /// `opticalDiskRW(7)`.
    OpticalRw = 7,
    /// `ramDisk(8)`.
    RamDisk = 8,
}

/// What a device's type adds (its row in the type's own table).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceDetail {
    /// Nothing more.
    None,
    /// `hrProcessorTable`.
    Processor {
        /// `hrProcessorLoad`: percent busy over the last minute.
        load: Option<i32>,
    },
    /// `hrNetworkTable`.
    Network {
        /// `hrNetworkIfIndex`.
        if_index: u32,
    },
    /// `hrPrinterTable`.
    Printer {
        /// `hrPrinterStatus`.
        status: PrinterStatus,
        /// `hrPrinterDetectedErrorState`: the bit string.
        errors: Vec<u8>,
    },
    /// `hrDiskStorageTable`.
    Disk {
        /// Read-only (`readOnly(2)`) rather than `readWrite(1)`.
        read_only: bool,
        /// `hrDiskStorageMedia`.
        media: DiskMedia,
        /// `hrDiskStorageRemoveble`.
        removable: bool,
        /// `hrDiskStorageCapacity` in KiB.
        capacity_kb: u64,
    },
}

/// One device (`hrDeviceTable`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// `hrDeviceIndex`.
    pub index: u32,
    /// Its kind.
    pub kind: DeviceKind,
    /// `hrDeviceDescr`: the resource name and its description.
    pub descr: String,
    /// `hrDeviceStatus`.
    pub status: DeviceStatus,
    /// `hrDeviceErrors`, when counted.
    pub errors: Option<u32>,
    /// The type's own row.
    pub detail: DeviceDetail,
}

/// `hrSWRunType` and `hrSWInstalledType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwKind {
    /// `unknown(1)`.
    Unknown = 1,
    /// `operatingSystem(2)`.
    OperatingSystem = 2,
    /// `deviceDriver(3)`.
    DeviceDriver = 3,
    /// `application(4)`.
    Application = 4,
}

/// `hrSWRunStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwStatus {
    /// `running(1)`.
    Running = 1,
    /// `runnable(2)`: ready, waiting for a processor.
    Runnable = 2,
    /// `notRunnable(3)`: waiting (held, a lock, a message).
    NotRunnable = 3,
    /// `invalid(4)`.
    Invalid = 4,
}

/// One running job (`hrSWRunTable`, `hrSWRunPerfTable`), as `WRKACTJOB`
/// shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwRun {
    /// `hrSWRunIndex`: the job number.
    pub index: u32,
    /// `hrSWRunName`: the qualified job name, `number/user/name`.
    pub name: String,
    /// `hrSWRunPath`: the program it runs, `LIB/PGM`.
    pub path: String,
    /// `hrSWRunParameters`.
    pub parameters: String,
    /// Its type.
    pub kind: SwKind,
    /// Its status.
    pub status: SwStatus,
    /// `hrSWRunPerfCPU`: processor time in hundredths of a second.
    pub cpu_centis: u64,
    /// `hrSWRunPerfMem`: memory in KiB.
    pub mem_kb: u64,
}

/// One licensed program option or PTF (`hrSWInstalledTable`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// `hrSWInstalledIndex`.
    pub index: u32,
    /// `hrSWInstalledName`: product, release, option and text, or the PTF.
    pub name: String,
    /// Its type.
    pub kind: SwKind,
    /// `hrSWInstalledDate` (`DateAndTime`), when known.
    pub date: Option<Vec<u8>>,
    /// The product ID (`QS00SS1`), for CLIENT-MIB.
    pub product: String,
    /// The release (`V1R2M0`), for CLIENT-MIB.
    pub release: String,
    /// The PTF's ID (`QS00006`) when this is a PTF, not a product option.
    pub ptf: Option<String>,
}

/// Host resources.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resources {
    /// `hrSystemUptime`: since the IPL, in hundredths of a second.
    pub uptime: u32,
    /// `hrSystemDate` (`DateAndTime`).
    pub date: Option<Vec<u8>>,
    /// `hrSystemInitialLoadDevice`: the load source's `hrDeviceIndex`.
    pub load_device: Option<u32>,
    /// `hrSystemInitialLoadParameters`: the IPL source and mode.
    pub load_parameters: Option<String>,
    /// `hrSystemNumUsers`: signed-on interactive jobs.
    pub users: u32,
    /// `hrSystemProcesses`: active jobs.
    pub processes: u32,
    /// `hrSystemMaxProcesses` (0: no fixed limit).
    pub max_processes: u32,
    /// `hrMemorySize` in KiB.
    pub memory_kb: u64,
    /// Storage areas.
    pub storage: Vec<StorageArea>,
    /// Devices.
    pub devices: Vec<Device>,
    /// Active jobs.
    pub jobs: Vec<SwRun>,
    /// `hrSWInstalledLastChange`: `sysUpTime` at the last install.
    pub installed_change: u32,
    /// `hrSWInstalledLastUpdateTime`: `sysUpTime` of the list's read.
    pub installed_read: u32,
    /// Products and PTFs.
    pub installed: Vec<Installed>,
}

/// `PhysicalClass` (RFC 6933).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityClass {
    /// `other(1)`.
    Other = 1,
    /// `chassis(3)`.
    Chassis = 3,
    /// `backplane(4)`.
    Backplane = 4,
    /// `container(5)`.
    Container = 5,
    /// `powerSupply(6)`.
    PowerSupply = 6,
    /// `module(9)`: an adapter.
    Module = 9,
    /// `port(10)`.
    Port = 10,
    /// `cpu(12)`.
    Cpu = 12,
    /// `storageDrive(15)`.
    StorageDrive = 15,
}

/// One physical entity (`entPhysicalTable`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entity {
    /// `entPhysicalIndex`.
    pub index: u32,
    /// `entPhysicalDescr`.
    pub descr: String,
    /// `entPhysicalContainedIn` (0 for the top).
    pub contained_in: u32,
    /// `entPhysicalClass`.
    pub class: EntityClass,
    /// `entPhysicalParentRelPos` (-1 when not known).
    pub rel_pos: i32,
    /// `entPhysicalName`: the resource name (`CMB01`, `DD001`).
    pub name: String,
    /// `entPhysicalHardwareRev`.
    pub hw_rev: String,
    /// `entPhysicalFirmwareRev`.
    pub fw_rev: String,
    /// `entPhysicalSoftwareRev`.
    pub sw_rev: String,
    /// `entPhysicalSerialNum`.
    pub serial: String,
    /// `entPhysicalMfgName`.
    pub mfg: String,
    /// `entPhysicalModelName`: type and model.
    pub model: String,
    /// `entPhysicalIsFRU`.
    pub fru: bool,
}
