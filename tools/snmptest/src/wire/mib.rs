// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The standard objects the scenarios name.

/// `sysDescr.0`.
pub const SYS_DESCR: &[u32] = &[1, 3, 6, 1, 2, 1, 1, 1, 0];
/// `sysObjectID.0`.
pub const SYS_OBJECT_ID: &[u32] = &[1, 3, 6, 1, 2, 1, 1, 2, 0];
/// `sysUpTime.0`.
pub const SYS_UP_TIME: &[u32] = &[1, 3, 6, 1, 2, 1, 1, 3, 0];
/// `sysContact.0`.
pub const SYS_CONTACT: &[u32] = &[1, 3, 6, 1, 2, 1, 1, 4, 0];
/// `sysName.0`.
pub const SYS_NAME: &[u32] = &[1, 3, 6, 1, 2, 1, 1, 5, 0];
/// `sysLocation.0`.
pub const SYS_LOCATION: &[u32] = &[1, 3, 6, 1, 2, 1, 1, 6, 0];
/// `sysServices.0`.
pub const SYS_SERVICES: &[u32] = &[1, 3, 6, 1, 2, 1, 1, 7, 0];
/// `sysORTable`.
pub const SYS_OR_TABLE: &[u32] = &[1, 3, 6, 1, 2, 1, 1, 9];
/// `ifNumber.0`.
pub const IF_NUMBER: &[u32] = &[1, 3, 6, 1, 2, 1, 2, 1, 0];
/// `ifTable`'s entry.
pub const IF_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 2, 2, 1];
/// `ifXTable`'s entry.
pub const IFX_ENTRY: &[u32] = &[1, 3, 6, 1, 2, 1, 31, 1, 1, 1];
/// `ip`.
pub const IP: &[u32] = &[1, 3, 6, 1, 2, 1, 4];
/// `tcp`.
pub const TCP: &[u32] = &[1, 3, 6, 1, 2, 1, 6];
/// `udp`.
pub const UDP: &[u32] = &[1, 3, 6, 1, 2, 1, 7];
/// `hrSystemUptime.0`.
pub const HR_SYSTEM_UPTIME: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 1, 1, 0];
/// `hrStorageTable`.
pub const HR_STORAGE_TABLE: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 2, 3];
/// `hrSWRunTable`.
pub const HR_SW_RUN_TABLE: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 4, 2];
/// `hrSWInstalledTable`.
pub const HR_SW_INSTALLED_TABLE: &[u32] = &[1, 3, 6, 1, 2, 1, 25, 6, 3];
/// `snmpInBadVersions.0`.
pub const SNMP_IN_BAD_VERSIONS: &[u32] = &[1, 3, 6, 1, 2, 1, 11, 3, 0];
/// `snmpInBadCommunityNames.0`.
pub const SNMP_IN_BAD_COMMUNITY_NAMES: &[u32] = &[1, 3, 6, 1, 2, 1, 11, 4, 0];
/// `snmpInASNParseErrs.0`.
pub const SNMP_IN_ASN_PARSE_ERRS: &[u32] = &[1, 3, 6, 1, 2, 1, 11, 6, 0];
/// `snmpEngineID.0`.
pub const SNMP_ENGINE_ID: &[u32] = &[1, 3, 6, 1, 6, 3, 10, 2, 1, 1, 0];
/// `snmpEngineBoots.0`.
pub const SNMP_ENGINE_BOOTS: &[u32] = &[1, 3, 6, 1, 6, 3, 10, 2, 1, 2, 0];
/// `snmpTrapOID.0`.
pub const SNMP_TRAP_OID: &[u32] = &[1, 3, 6, 1, 6, 3, 1, 1, 4, 1, 0];
/// `snmpTraps` (the generic traps are `.1` to `.5`).
pub const SNMP_TRAPS: &[u32] = &[1, 3, 6, 1, 6, 3, 1, 1, 5];

/// The generic traps by name: v1's `generic-trap` number and the v2 OID's
/// last arc (RFC 3584 3.1).
pub const GENERIC_TRAPS: [(&str, i64); 5] = [
    ("coldStart", 0),
    ("warmStart", 1),
    ("linkDown", 2),
    ("linkUp", 3),
    ("authenticationFailure", 4),
];
