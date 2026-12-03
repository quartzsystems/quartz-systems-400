// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! PDUs, independent of the codec's types.

use super::{Oid, Value};

/// A PDU's type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PduKind {
    /// `GetRequest-PDU`.
    Get,
    /// `GetNextRequest-PDU`.
    GetNext,
    /// `Response-PDU` (v1's `GetResponse`).
    Response,
    /// `SetRequest-PDU`.
    Set,
    /// `GetBulkRequest-PDU`: the error fields hold non-repeaters and
    /// max-repetitions.
    GetBulk,
    /// `InformRequest-PDU`.
    Inform,
    /// `SNMPv2-Trap-PDU`.
    Trap,
    /// `Report-PDU`.
    Report,
    /// v1's `Trap-PDU`.
    V1Trap(Box<V1Trap>),
}

impl PduKind {
    /// Its name.
    pub fn name(&self) -> &'static str {
        match self {
            PduKind::Get => "Get",
            PduKind::GetNext => "GetNext",
            PduKind::Response => "Response",
            PduKind::Set => "Set",
            PduKind::GetBulk => "GetBulk",
            PduKind::Inform => "Inform",
            PduKind::Trap => "SNMPv2-Trap",
            PduKind::Report => "Report",
            PduKind::V1Trap(_) => "Trap",
        }
    }
}

/// The fields of a v1 trap before its bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V1Trap {
    /// `enterprise`.
    pub enterprise: Oid,
    /// `agent-addr`.
    pub agent_addr: [u8; 4],
    /// `generic-trap` (0 coldStart .. 6 enterpriseSpecific).
    pub generic: i64,
    /// `specific-trap`.
    pub specific: i64,
    /// `time-stamp`.
    pub time_stamp: u32,
}

/// A PDU.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pdu {
    /// The type.
    pub kind: PduKind,
    /// `request-id`.
    pub request_id: i32,
    /// `error-status` (`non-repeaters` in a `GetBulk`).
    pub error_status: i64,
    /// `error-index` (`max-repetitions` in a `GetBulk`).
    pub error_index: i64,
    /// The variable bindings.
    pub varbinds: Vec<(Oid, Value)>,
}

impl Pdu {
    /// A request for these OIDs with `NULL` values.
    pub fn request(kind: PduKind, request_id: i32, oids: &[Oid]) -> Pdu {
        Pdu {
            kind,
            request_id,
            error_status: 0,
            error_index: 0,
            varbinds: oids.iter().map(|o| (o.clone(), Value::Null)).collect(),
        }
    }

    /// A `GetBulk`.
    pub fn bulk(request_id: i32, non_repeaters: i64, max_reps: i64, oids: &[Oid]) -> Pdu {
        Pdu {
            error_status: non_repeaters,
            error_index: max_reps,
            ..Pdu::request(PduKind::GetBulk, request_id, oids)
        }
    }
}

/// `error-status` values (RFC 3416).
pub mod status {
    /// `noError`.
    pub const NO_ERROR: i64 = 0;
    /// `tooBig`.
    pub const TOO_BIG: i64 = 1;
    /// `noSuchName` (v1).
    pub const NO_SUCH_NAME: i64 = 2;
    /// `badValue` (v1).
    pub const BAD_VALUE: i64 = 3;
    /// `readOnly` (v1).
    pub const READ_ONLY: i64 = 4;
    /// `genErr`.
    pub const GEN_ERR: i64 = 5;
    /// `noAccess`.
    pub const NO_ACCESS: i64 = 6;
    /// `wrongType`.
    pub const WRONG_TYPE: i64 = 7;
    /// `authorizationError`.
    pub const AUTHORIZATION_ERROR: i64 = 16;
    /// `notWritable`.
    pub const NOT_WRITABLE: i64 = 17;

    /// A status's name.
    pub fn name(s: i64) -> String {
        const N: [&str; 19] = [
            "noError",
            "tooBig",
            "noSuchName",
            "badValue",
            "readOnly",
            "genErr",
            "noAccess",
            "wrongType",
            "wrongLength",
            "wrongEncoding",
            "wrongValue",
            "noCreation",
            "inconsistentValue",
            "resourceUnavailable",
            "commitFailed",
            "undoFailed",
            "authorizationError",
            "notWritable",
            "inconsistentName",
        ];
        usize::try_from(s)
            .ok()
            .and_then(|i| N.get(i))
            .map_or_else(|| format!("status {s}"), |n| (*n).to_string())
    }
}
