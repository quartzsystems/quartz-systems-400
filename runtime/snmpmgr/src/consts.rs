// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The interfaces' numbers, as `QSYSINC/H(QTOMEAPI)` and
//! `QSYSINC/H(QTOSSAPI)` define them (IBM's names and values).

/// Success.
pub const API_RC_OK: i32 = 0;
/// Not enough storage.
pub const API_RC_OUT_OF_MEMORY: i32 = -4;
/// More bindings than a request may carry.
pub const API_RC_OUT_OF_VARBINDS: i32 = -6;
/// A value cannot be sent.
pub const API_RC_INVALID_VALUE: i32 = -10;
/// A value is not written as its type is.
pub const API_RC_INVALID_VALUE_REP: i32 = -11;
/// The answer does not decode.
pub const API_RC_DECODE_ERROR: i32 = -12;
/// The request does not encode.
pub const API_RC_ENCODE_ERROR: i32 = -13;
/// No answer in the time allowed.
pub const API_RC_TIMEOUT: i32 = -18;
/// The PDU's type is not the function's.
pub const API_RC_INVALID_PDU_TYPE: i32 = -21;
/// The agent does not serve the user at its level.
pub const API_RC_USM_UNSUPPORTED_SECLEVEL: i32 = -64;
/// The address is not valid.
pub const API_RC_INVALID_IP_ADDRESS: i32 = -103;
/// The community's length is not 1 to 255.
pub const API_RC_INVALID_COMMUNITY_NAME_LENGTH: i32 = -104;
/// The time-out is not 1 to 100 seconds.
pub const API_RC_INVALID_TIMEOUT_PARM: i32 = -108;
/// The host is not known.
pub const API_RC_UNKNOWN_HOST: i32 = -110;
/// An OID is not valid.
pub const API_RC_INVALID_OID: i32 = -112;
/// The PDU pointer is null.
pub const API_RC_INVALID_PDU_POINTER: i32 = -113;
/// The host pointer is null.
pub const API_RC_INVALID_HOST_POINTER: i32 = -114;
/// The community pointer is null.
pub const API_RC_INVALID_COMMUNITY_POINTER: i32 = -115;
/// The user pointer is null.
pub const API_RC_INVALID_USM_USER_POINTER: i32 = -116;
/// The user is not an SNMP user of this system.
pub const API_RC_UNKNOWN_USM_USER: i32 = -117;
/// The control block pointer is null.
pub const API_RC_INVALID_AUTH_CB_POINTER: i32 = -118;
/// The control block is not one `snmpDiscover_v3` made.
pub const API_RC_INVALID_AUTH_CB: i32 = -119;
/// The user's keys are localized to this system's engine.
pub const API_RC_LOCALIZED_USM_USER: i32 = -120;
/// The SNMP attributes do not allow version 3.
pub const API_RC_SNMPV3_NOT_ALLOWED: i32 = -121;
/// The response PDU pointer is null.
pub const API_RC_INVALID_RESPONSE_PDU_PTR: i32 = -122;
/// Non-repeaters and maximum repetitions are not a request.
pub const API_RC_INVALID_GETBULK_REQUEST: i32 = -123;
/// The SNMP attributes do not allow versions 1 and 2c.
pub const API_RC_SNMPV1_NOT_ALLOWED: i32 = -124;
/// The agent does not know the context.
pub const API_RC_UNKNOWN_CONTEXT: i32 = -125;
/// The context pointer is null.
pub const API_RC_INVALID_CONTEXT_POINTER: i32 = -126;
/// The context name is not valid.
pub const API_RC_INVALID_CONTEXT: i32 = -127;
/// The socket failed.
pub const API_RC_SOCKET_ERROR: i32 = -201;
/// Another error; also a negative `val_len`.
pub const API_RC_NOT_OK: i32 = -202;
/// A pointer argument does not address storage.
pub const API_RC_INVALID_POINTER: i32 = 242;
/// A warning: a value was longer than its binding's `val_len`.
pub const API_RC_VAL_LEN_LESS_THAN_RETURNED_VAL_LEN: i32 = 1;

/// `asn_type` values.
pub mod asn {
    /// Not set.
    pub const UNKNOWN: u8 = 0x00;
    /// `INTEGER`.
    pub const INTEGER: u8 = 0x02;
    /// `OCTET STRING`.
    pub const OCTET_STRING: u8 = 0x04;
    /// `NULL`.
    pub const NULL: u8 = 0x05;
    /// `OBJECT IDENTIFIER`.
    pub const OBJECT_IDENTIFIER: u8 = 0x06;
    /// `IpAddress`.
    pub const IP_ADDRESS: u8 = 0x40;
    /// `Counter32`.
    pub const COUNTER: u8 = 0x41;
    /// `Gauge32`.
    pub const GAUGE: u8 = 0x42;
    /// `TimeTicks`.
    pub const TIME_TICKS: u8 = 0x43;
    /// `Opaque`.
    pub const OPAQUE: u8 = 0x44;
    /// `NsapAddress` (never sent: `SNMPv2` dropped it).
    pub const NSAP_ADDRESS: u8 = 0x45;
    /// `Counter64`.
    pub const COUNTER64: u8 = 0x46;
    /// `UInteger32` (sent as `Gauge32`, RFC 2578).
    pub const UINTEGER32: u8 = 0x47;
    /// QS/400: `noSuchObject`.
    pub const NO_SUCH_OBJECT: u8 = 0x80;
    /// QS/400: `noSuchInstance`.
    pub const NO_SUCH_INSTANCE: u8 = 0x81;
    /// QS/400: `endOfMibView`.
    pub const END_OF_MIB_VIEW: u8 = 0x82;
}

/// `pdu_type` values.
pub mod pdu {
    /// `GET_PDU_TYPE`.
    pub const GET: u8 = 0xa0;
    /// `GETNEXT_PDU_TYPE`.
    pub const GETNEXT: u8 = 0xa1;
    /// `RESPONSE_PDU_TYPE`.
    pub const RESPONSE: u8 = 0xa2;
    /// `SET_PDU_TYPE`.
    pub const SET: u8 = 0xa3;
    /// `GETBULK_PDU_TYPE`.
    pub const GETBULK: u8 = 0xa5;
}

/// `API_MAX_OID_SIZE`.
pub const API_MAX_OID_SIZE: usize = 1500;
/// `API_MAX_VALUE_SIZE`.
pub const API_MAX_VALUE_SIZE: usize = 32767;
/// The most bindings a request or a `GetBulk` answer carries (IBM's
/// `GetBulk` limit, applied to every request).
pub const MAX_VARBINDS: usize = 512;

/// `snmpsa_RC_noagent`: what every `int` function of `QTOSSAPI`
/// answers.
pub const SNMPSA_RC_NOAGENT: i32 = -2;
