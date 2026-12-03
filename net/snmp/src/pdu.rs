// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! PDUs (RFC 1157 §4.1, RFC 3416 §3): the request and response shape,
//! GetBulk's two counts in its error fields, and the v1 Trap-PDU.

use crate::ber::smi::{read_varbinds, write_varbinds};
use crate::ber::{BerError, Reader, Writer, tag};
use crate::oid::Oid;
use crate::value::VarBind;

/// A PDU's kind, by its context tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PduType {
    /// `GetRequest-PDU`, `[0]`.
    Get,
    /// `GetNextRequest-PDU`, `[1]`.
    GetNext,
    /// `Response-PDU` (v1's `GetResponse`), `[2]`.
    Response,
    /// `SetRequest-PDU`, `[3]`.
    Set,
    /// v1's `Trap-PDU`, `[4]`.
    TrapV1,
    /// `GetBulkRequest-PDU`, `[5]` (v2c, v3).
    GetBulk,
    /// `InformRequest-PDU`, `[6]` (v2c, v3).
    Inform,
    /// `SNMPv2-Trap-PDU`, `[7]` (v2c, v3).
    TrapV2,
    /// `Report-PDU`, `[8]` (v3).
    Report,
}

impl PduType {
    /// The BER tag.
    #[must_use]
    pub fn tag(self) -> u8 {
        0xa0 + match self {
            Self::Get => 0,
            Self::GetNext => 1,
            Self::Response => 2,
            Self::Set => 3,
            Self::TrapV1 => 4,
            Self::GetBulk => 5,
            Self::Inform => 6,
            Self::TrapV2 => 7,
            Self::Report => 8,
        }
    }

    /// The kind of a tag.
    #[must_use]
    pub fn from_tag(t: u8) -> Option<Self> {
        Some(match t {
            0xa0 => Self::Get,
            0xa1 => Self::GetNext,
            0xa2 => Self::Response,
            0xa3 => Self::Set,
            0xa4 => Self::TrapV1,
            0xa5 => Self::GetBulk,
            0xa6 => Self::Inform,
            0xa7 => Self::TrapV2,
            0xa8 => Self::Report,
            _ => return None,
        })
    }

    /// Whether the receiver answers it (RFC 3411's Confirmed Class).
    #[must_use]
    pub fn is_confirmed(self) -> bool {
        matches!(
            self,
            Self::Get | Self::GetNext | Self::GetBulk | Self::Set | Self::Inform
        )
    }

    /// Whether it answers another (Response Class).
    #[must_use]
    pub fn is_response(self) -> bool {
        matches!(self, Self::Response | Self::Report)
    }

    /// Whether SNMPv1 has it.
    #[must_use]
    pub fn in_v1(self) -> bool {
        matches!(
            self,
            Self::Get | Self::GetNext | Self::Response | Self::Set | Self::TrapV1
        )
    }
}

/// `error-status` values: 0-5 are v1's, 6-18 v2's (RFC 3416 §3).
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorStatus {
    NoError = 0,
    TooBig = 1,
    NoSuchName = 2,
    BadValue = 3,
    ReadOnly = 4,
    GenErr = 5,
    NoAccess = 6,
    WrongType = 7,
    WrongLength = 8,
    WrongEncoding = 9,
    WrongValue = 10,
    NoCreation = 11,
    InconsistentValue = 12,
    ResourceUnavailable = 13,
    CommitFailed = 14,
    UndoFailed = 15,
    AuthorizationError = 16,
    NotWritable = 17,
    InconsistentName = 18,
}

impl ErrorStatus {
    /// The status of a number.
    #[must_use]
    pub fn from_i32(v: i32) -> Option<Self> {
        type E = ErrorStatus;
        const ALL: [ErrorStatus; 19] = [
            E::NoError,
            E::TooBig,
            E::NoSuchName,
            E::BadValue,
            E::ReadOnly,
            E::GenErr,
            E::NoAccess,
            E::WrongType,
            E::WrongLength,
            E::WrongEncoding,
            E::WrongValue,
            E::NoCreation,
            E::InconsistentValue,
            E::ResourceUnavailable,
            E::CommitFailed,
            E::UndoFailed,
            E::AuthorizationError,
            E::NotWritable,
            E::InconsistentName,
        ];
        usize::try_from(v).ok().and_then(|i| ALL.get(i).copied())
    }

    /// The status a v1 manager is sent for this one (RFC 3584 §4.4).
    #[must_use]
    pub fn to_v1(self) -> Self {
        type E = ErrorStatus;
        match self {
            E::NoError | E::TooBig | E::NoSuchName | E::BadValue | E::ReadOnly | E::GenErr => self,
            E::WrongValue
            | E::WrongEncoding
            | E::WrongType
            | E::WrongLength
            | E::InconsistentValue => E::BadValue,
            E::NoAccess
            | E::NotWritable
            | E::NoCreation
            | E::InconsistentName
            | E::AuthorizationError => E::NoSuchName,
            E::ResourceUnavailable | E::CommitFailed | E::UndoFailed => E::GenErr,
        }
    }
}

/// Every PDU but v1's trap: request-id, error-status, error-index and
/// the bindings. In a GetBulk the two error fields are non-repeaters
/// and max-repetitions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pdu {
    /// Its kind; never [`PduType::TrapV1`].
    pub kind: PduType,
    /// `request-id`.
    pub request_id: i32,
    /// `error-status` (GetBulk: `non-repeaters`).
    pub error_status: i32,
    /// `error-index` (GetBulk: `max-repetitions`).
    pub error_index: i32,
    /// The bindings.
    pub varbinds: Vec<VarBind>,
}

impl Pdu {
    /// A request (or trap, inform, report) with these bindings and no
    /// error.
    #[must_use]
    pub fn new(kind: PduType, request_id: i32, varbinds: Vec<VarBind>) -> Self {
        Self {
            kind,
            request_id,
            error_status: 0,
            error_index: 0,
            varbinds,
        }
    }

    /// A GetBulk request.
    #[must_use]
    pub fn get_bulk(
        request_id: i32,
        non_repeaters: i32,
        max_repetitions: i32,
        varbinds: Vec<VarBind>,
    ) -> Self {
        Self {
            kind: PduType::GetBulk,
            request_id,
            error_status: non_repeaters,
            error_index: max_repetitions,
            varbinds,
        }
    }

    /// A response.
    #[must_use]
    pub fn response(
        request_id: i32,
        status: ErrorStatus,
        index: i32,
        varbinds: Vec<VarBind>,
    ) -> Self {
        Self {
            kind: PduType::Response,
            request_id,
            error_status: status as i32,
            error_index: index,
            varbinds,
        }
    }

    /// `error-status` as a known status.
    #[must_use]
    pub fn status(&self) -> Option<ErrorStatus> {
        ErrorStatus::from_i32(self.error_status)
    }

    /// GetBulk's `non-repeaters`, a negative count as zero (RFC 3416
    /// §4.2.3).
    #[must_use]
    pub fn non_repeaters(&self) -> u32 {
        u32::try_from(self.error_status).unwrap_or(0)
    }

    /// GetBulk's `max-repetitions`, a negative count as zero.
    #[must_use]
    pub fn max_repetitions(&self) -> u32 {
        u32::try_from(self.error_index).unwrap_or(0)
    }

    fn encode(&self, w: &mut Writer) {
        w.constructed(self.kind.tag(), |w| {
            w.integer(tag::INTEGER, i64::from(self.request_id));
            w.integer(tag::INTEGER, i64::from(self.error_status));
            w.integer(tag::INTEGER, i64::from(self.error_index));
            write_varbinds(w, &self.varbinds);
        });
    }

    fn decode_body(kind: PduType, r: &mut Reader<'_>) -> Result<Self, BerError> {
        let request_id = r.integer(tag::INTEGER)?;
        let error_status = r.integer(tag::INTEGER)?;
        let error_index = r.integer(tag::INTEGER)?;
        let varbinds = read_varbinds(r)?;
        r.finish()?;
        Ok(Self {
            kind,
            request_id,
            error_status,
            error_index,
            varbinds,
        })
    }
}

/// v1's `generic-trap` values (RFC 1157 §4.1.6).
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GenericTrap {
    ColdStart = 0,
    WarmStart = 1,
    LinkDown = 2,
    LinkUp = 3,
    AuthenticationFailure = 4,
    EgpNeighborLoss = 5,
    EnterpriseSpecific = 6,
}

impl GenericTrap {
    /// The trap of a number.
    #[must_use]
    pub fn from_i32(v: i32) -> Option<Self> {
        Some(match v {
            0 => Self::ColdStart,
            1 => Self::WarmStart,
            2 => Self::LinkDown,
            3 => Self::LinkUp,
            4 => Self::AuthenticationFailure,
            5 => Self::EgpNeighborLoss,
            6 => Self::EnterpriseSpecific,
            _ => return None,
        })
    }

    /// `snmpTrapOID.0` of the generic traps 0-5 in v2 form (RFC 3584
    /// §3.1): `snmpTraps.(generic+1)`.
    #[must_use]
    pub fn v2_oid(self) -> Option<Oid> {
        (self != Self::EnterpriseSpecific)
            .then(|| Oid::from_slice(&[1, 3, 6, 1, 6, 3, 1, 1, 5, self as u32 + 1]))
    }
}

/// v1's `Trap-PDU`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrapV1 {
    /// `enterprise`: the sender's `sysObjectID`.
    pub enterprise: Oid,
    /// `agent-addr`.
    pub agent_addr: [u8; 4],
    /// `generic-trap` (0-6; others kept as received).
    pub generic: i32,
    /// `specific-trap`.
    pub specific: i32,
    /// `time-stamp`: `sysUpTime` when it was sent.
    pub time_stamp: u32,
    /// The bindings.
    pub varbinds: Vec<VarBind>,
}

impl TrapV1 {
    fn encode(&self, w: &mut Writer) {
        w.constructed(PduType::TrapV1.tag(), |w| {
            w.oid(tag::OID, &self.enterprise);
            w.octets(tag::IP_ADDRESS, &self.agent_addr);
            w.integer(tag::INTEGER, i64::from(self.generic));
            w.integer(tag::INTEGER, i64::from(self.specific));
            w.unsigned(tag::TIMETICKS, u64::from(self.time_stamp));
            write_varbinds(w, &self.varbinds);
        });
    }

    fn decode_body(r: &mut Reader<'_>) -> Result<Self, BerError> {
        let enterprise = r.oid(tag::OID)?;
        let agent_addr = r
            .octets(tag::IP_ADDRESS)?
            .try_into()
            .map_err(|_| BerError::Length)?;
        let generic = r.integer(tag::INTEGER)?;
        let specific = r.integer(tag::INTEGER)?;
        let time_stamp = r.unsigned(tag::TIMETICKS)?;
        let varbinds = read_varbinds(r)?;
        r.finish()?;
        Ok(Self {
            enterprise,
            agent_addr,
            generic,
            specific,
            time_stamp,
            varbinds,
        })
    }
}

/// Any PDU.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnyPdu {
    /// Every kind but v1's trap.
    Pdu(Pdu),
    /// v1's trap.
    TrapV1(TrapV1),
}

impl AnyPdu {
    /// Its kind.
    #[must_use]
    pub fn kind(&self) -> PduType {
        match self {
            Self::Pdu(p) => p.kind,
            Self::TrapV1(_) => PduType::TrapV1,
        }
    }

    /// Its bindings.
    #[must_use]
    pub fn varbinds(&self) -> &[VarBind] {
        match self {
            Self::Pdu(p) => &p.varbinds,
            Self::TrapV1(t) => &t.varbinds,
        }
    }

    /// Writes it.
    pub fn encode(&self, w: &mut Writer) {
        match self {
            Self::Pdu(p) => p.encode(w),
            Self::TrapV1(t) => t.encode(w),
        }
    }

    /// Reads one.
    ///
    /// # Errors
    /// [`BerError::Tag`] when the tag is no PDU's, or the body's error.
    pub fn decode(r: &mut Reader<'_>) -> Result<Self, BerError> {
        let t = r.peek_tag().ok_or(BerError::Truncated)?;
        let kind = PduType::from_tag(t).ok_or(BerError::Tag {
            expected: 0xa0,
            found: t,
        })?;
        let mut body = r.sequence(t)?;
        Ok(match kind {
            PduType::TrapV1 => Self::TrapV1(TrapV1::decode_body(&mut body)?),
            k => Self::Pdu(Pdu::decode_body(k, &mut body)?),
        })
    }
}

impl From<Pdu> for AnyPdu {
    fn from(p: Pdu) -> Self {
        Self::Pdu(p)
    }
}

impl From<TrapV1> for AnyPdu {
    fn from(t: TrapV1) -> Self {
        Self::TrapV1(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::Value;

    fn round(p: &AnyPdu) -> Vec<u8> {
        let mut w = Writer::new();
        p.encode(&mut w);
        let b = w.into_bytes();
        let mut r = Reader::new(&b);
        assert_eq!(&AnyPdu::decode(&mut r).unwrap(), p);
        r.finish().unwrap();
        b
    }

    #[test]
    fn get_encodes_as_rfc_1157_shows() {
        let p: AnyPdu = Pdu::new(
            PduType::Get,
            1,
            vec![VarBind::null("1.3.6.1.2.1.1.1.0".parse().unwrap())],
        )
        .into();
        let b = round(&p);
        assert_eq!(
            b,
            [
                0xa0, 0x19, 2, 1, 1, 2, 1, 0, 2, 1, 0, 0x30, 0x0e, 0x30, 0x0c, 6, 8, 0x2b, 6, 1, 2,
                1, 1, 1, 0, 5, 0
            ]
        );
    }

    #[test]
    fn every_kind_round_trips() {
        let vb = vec![VarBind::new(
            "1.3.6.1.2.1.1.3.0".parse().unwrap(),
            Value::TimeTicks(5),
        )];
        for k in [
            PduType::Get,
            PduType::GetNext,
            PduType::Response,
            PduType::Set,
            PduType::Inform,
            PduType::TrapV2,
            PduType::Report,
        ] {
            round(&Pdu::new(k, -7, vb.clone()).into());
        }
        let bulk = Pdu::get_bulk(9, 1, 25, vb.clone());
        assert_eq!((bulk.non_repeaters(), bulk.max_repetitions()), (1, 25));
        round(&bulk.into());
        round(
            &TrapV1 {
                enterprise: "1.3.6.1.4.1.32473.400".parse().unwrap(),
                agent_addr: [192, 0, 2, 1],
                generic: GenericTrap::EnterpriseSpecific as i32,
                specific: 3,
                time_stamp: 100,
                varbinds: vb,
            }
            .into(),
        );
    }

    #[test]
    fn statuses() {
        assert_eq!(ErrorStatus::from_i32(17), Some(ErrorStatus::NotWritable));
        assert_eq!(ErrorStatus::from_i32(19), None);
        assert_eq!(ErrorStatus::NotWritable.to_v1(), ErrorStatus::NoSuchName);
        assert_eq!(ErrorStatus::WrongType.to_v1(), ErrorStatus::BadValue);
        assert_eq!(ErrorStatus::CommitFailed.to_v1(), ErrorStatus::GenErr);
        assert_eq!(
            GenericTrap::LinkUp.v2_oid().unwrap().to_string(),
            "1.3.6.1.6.3.1.1.5.4"
        );
    }

    #[test]
    fn unknown_tags_and_trailing_bytes_are_refused() {
        let mut r = Reader::new(&[0xa9, 0]);
        assert!(AnyPdu::decode(&mut r).is_err());
        let b = [0xa0, 0x0c, 2, 1, 1, 2, 1, 0, 2, 1, 0, 0x30, 0, 5];
        assert!(AnyPdu::decode(&mut Reader::new(&b)).is_err());
    }
}
