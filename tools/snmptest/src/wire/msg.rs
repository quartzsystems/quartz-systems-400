// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Messages to and from bytes through `rasn-snmp` (other authors than the
//! agent's codec).

use rasn::types::{Integer, ObjectIdentifier, OctetString};
use rasn_snmp::{v1, v2, v2c, v3};

use super::{Oid, Pdu, PduKind, V1Trap, Value};
use crate::Error;

/// `msgVersion`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    /// `SNMPv1` (0).
    V1,
    /// `SNMPv2c` (1).
    V2c,
    /// `SNMPv3` (3).
    V3,
}

impl Version {
    /// The number on the wire.
    pub fn number(self) -> i64 {
        match self {
            Version::V1 => 0,
            Version::V2c => 1,
            Version::V3 => 3,
        }
    }

    /// Its name on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Version::V1 => "1",
            Version::V2c => "2c",
            Version::V3 => "3",
        }
    }

    /// Parses `1`, `2c` or `3`.
    pub fn parse(s: &str) -> Result<Version, Error> {
        match s {
            "1" | "v1" => Ok(Version::V1),
            "2" | "2c" | "v2c" => Ok(Version::V2c),
            "3" | "v3" => Ok(Version::V3),
            _ => Err(Error::Usage(format!("no SNMP version {s}"))),
        }
    }
}

/// The USM's security parameters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UsmParams {
    /// `msgAuthoritativeEngineID`.
    pub engine_id: Vec<u8>,
    /// `msgAuthoritativeEngineBoots`.
    pub boots: i64,
    /// `msgAuthoritativeEngineTime`.
    pub time: i64,
    /// `msgUserName`.
    pub user: Vec<u8>,
    /// `msgAuthenticationParameters`.
    pub auth: Vec<u8>,
    /// `msgPrivacyParameters`.
    pub privacy: Vec<u8>,
}

/// A scoped PDU.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopedPdu {
    /// `contextEngineID`.
    pub context_engine_id: Vec<u8>,
    /// `contextName`.
    pub context_name: Vec<u8>,
    /// The PDU.
    pub pdu: Pdu,
}

/// A v3 message's data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scoped {
    /// In the clear.
    Plain(ScopedPdu),
    /// Encrypted.
    Encrypted(Vec<u8>),
}

/// A v3 message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V3Message {
    /// `msgID`.
    pub msg_id: i64,
    /// `msgMaxSize`.
    pub max_size: i64,
    /// `msgFlags` (one byte).
    pub flags: u8,
    /// `msgSecurityModel` (3, the USM).
    pub security_model: i64,
    /// The security parameters, decoded as the USM's.
    pub usm: UsmParams,
    /// The data.
    pub scoped: Scoped,
}

/// A message of any version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// v1 or v2c.
    Community {
        /// The version.
        version: Version,
        /// The community.
        community: Vec<u8>,
        /// The PDU.
        pdu: Pdu,
    },
    /// v3.
    V3(V3Message),
}

fn err_e(e: impl std::fmt::Display) -> Error {
    Error::Encode(e.to_string())
}

fn err_d(e: impl std::fmt::Display) -> Error {
    Error::Decode(e.to_string())
}

fn int(i: &Integer) -> Result<i64, Error> {
    i64::try_from(i).map_err(|_| Error::Decode(format!("integer {i} out of range")))
}

fn to_oid(o: &Oid) -> Result<ObjectIdentifier, Error> {
    ObjectIdentifier::new(o.0.clone()).ok_or_else(|| Error::Encode(format!("bad OID {o}")))
}

fn from_oid(o: &ObjectIdentifier) -> Oid {
    Oid(o.to_vec())
}

fn to_u32(i: i64, what: &str) -> Result<u32, Error> {
    u32::try_from(i).map_err(|_| Error::Encode(format!("{what} {i} out of range")))
}

fn to_value(v: &Value) -> Result<v2::VarBindValue, Error> {
    use rasn_smi::v2::{ApplicationSyntax as A, Counter64, ObjectSyntax as S, SimpleSyntax as Si};
    use rasn_snmp::v2::VarBindValue as V;
    let s = |x: Si| V::Value(S::Simple(x));
    let a = |x: A| V::Value(S::ApplicationWide(x));
    Ok(match v {
        Value::Integer(i) => s(Si::Integer(Integer::from(*i))),
        Value::OctetString(b) => s(Si::String(OctetString::from(b.clone()))),
        Value::Oid(o) => s(Si::ObjectId(to_oid(o)?)),
        Value::Null => V::Unspecified,
        Value::IpAddress(ip) => a(A::Address(rasn_smi::v1::IpAddress((*ip).into()))),
        Value::Counter32(n) => a(A::Counter(rasn_smi::v1::Counter(*n))),
        Value::Gauge32(n) => a(A::Unsigned(rasn_smi::v1::Gauge(*n))),
        Value::TimeTicks(n) => a(A::Ticks(rasn_smi::v1::TimeTicks(*n))),
        Value::Opaque(b) => {
            // `Opaque` has no constructor from bytes; decode its own encoding.
            let mut der = vec![0x44];
            push_len(&mut der, b.len());
            der.extend_from_slice(b);
            a(A::Arbitrary(rasn::ber::decode(&der).map_err(err_e)?))
        }
        Value::Counter64(n) => a(A::BigCounter(Counter64(*n))),
        Value::NoSuchObject => V::NoSuchObject,
        Value::NoSuchInstance => V::NoSuchInstance,
        Value::EndOfMibView => V::EndOfMibView,
    })
}

/// Appends a BER definite length.
pub fn push_len(out: &mut Vec<u8>, n: usize) {
    if n < 0x80 {
        out.push(n as u8);
    } else {
        let b = n.to_be_bytes();
        let skip = b.iter().take_while(|x| **x == 0).count();
        out.push(0x80 | (b.len() - skip) as u8);
        out.extend_from_slice(&b[skip..]);
    }
}

fn from_value(v: &v2::VarBindValue) -> Result<Value, Error> {
    use rasn_smi::v2::{ApplicationSyntax as A, ObjectSyntax as S, SimpleSyntax as Si};
    use rasn_snmp::v2::VarBindValue as V;
    Ok(match v {
        V::Unspecified => Value::Null,
        V::NoSuchObject => Value::NoSuchObject,
        V::NoSuchInstance => Value::NoSuchInstance,
        V::EndOfMibView => Value::EndOfMibView,
        V::Value(S::Simple(Si::Integer(i))) => Value::Integer(int(i)?),
        V::Value(S::Simple(Si::String(b))) => Value::OctetString(b.to_vec()),
        V::Value(S::Simple(Si::ObjectId(o))) => Value::Oid(from_oid(o)),
        V::Value(S::ApplicationWide(x)) => match x {
            A::Address(ip) => Value::IpAddress(*ip.0),
            A::Counter(c) => Value::Counter32(c.0),
            A::Ticks(t) => Value::TimeTicks(t.0),
            A::Arbitrary(o) => Value::Opaque(o.as_ref().to_vec()),
            A::BigCounter(c) => Value::Counter64(c.0),
            A::Unsigned(u) => Value::Gauge32(u.0),
        },
    })
}

fn from_v1_value(v: &v1::VarBind) -> Result<Value, Error> {
    use rasn_smi::v1::{
        ApplicationSyntax as A, NetworkAddress, ObjectSyntax as S, SimpleSyntax as Si,
    };
    Ok(match &v.value {
        S::Simple(Si::Number(i)) => Value::Integer(int(i)?),
        S::Simple(Si::String(b)) => Value::OctetString(b.to_vec()),
        S::Simple(Si::Object(o)) => Value::Oid(from_oid(o)),
        S::Simple(Si::Empty) => Value::Null,
        S::ApplicationWide(A::Address(NetworkAddress::Internet(ip))) => Value::IpAddress(*ip.0),
        S::ApplicationWide(A::Counter(c)) => Value::Counter32(c.0),
        S::ApplicationWide(A::Gauge(g)) => Value::Gauge32(g.0),
        S::ApplicationWide(A::Ticks(t)) => Value::TimeTicks(t.0),
        S::ApplicationWide(A::Arbitrary(o)) => Value::Opaque(o.as_ref().to_vec()),
    })
}

fn to_varbinds(vb: &[(Oid, Value)]) -> Result<Vec<v2::VarBind>, Error> {
    vb.iter()
        .map(|(o, v)| {
            Ok(v2::VarBind {
                name: to_oid(o)?,
                value: to_value(v)?,
            })
        })
        .collect()
}

fn from_varbinds(vb: &[v2::VarBind]) -> Result<Vec<(Oid, Value)>, Error> {
    vb.iter()
        .map(|b| Ok((from_oid(&b.name), from_value(&b.value)?)))
        .collect()
}

fn to_pdus(p: &Pdu) -> Result<v2::Pdus, Error> {
    let plain = || -> Result<v2::Pdu, Error> {
        Ok(v2::Pdu {
            request_id: p.request_id,
            error_status: to_u32(p.error_status, "error-status")?,
            error_index: to_u32(p.error_index, "error-index")?,
            variable_bindings: to_varbinds(&p.varbinds)?,
        })
    };
    Ok(match &p.kind {
        PduKind::Get => v2::Pdus::GetRequest(v2::GetRequest(plain()?)),
        PduKind::GetNext => v2::Pdus::GetNextRequest(v2::GetNextRequest(plain()?)),
        PduKind::Response => v2::Pdus::Response(v2::Response(plain()?)),
        PduKind::Set => v2::Pdus::SetRequest(v2::SetRequest(plain()?)),
        PduKind::Inform => v2::Pdus::InformRequest(v2::InformRequest(plain()?)),
        PduKind::Trap => v2::Pdus::Trap(v2::Trap(plain()?)),
        PduKind::Report => v2::Pdus::Report(v2::Report(plain()?)),
        PduKind::GetBulk => v2::Pdus::GetBulkRequest(v2::GetBulkRequest(v2::BulkPdu {
            request_id: p.request_id,
            non_repeaters: to_u32(p.error_status, "non-repeaters")?,
            max_repetitions: to_u32(p.error_index, "max-repetitions")?,
            variable_bindings: to_varbinds(&p.varbinds)?,
        })),
        PduKind::V1Trap(_) => return Err(Error::Encode("a v1 trap in a v2 PDU".into())),
    })
}

fn from_pdus(p: &v2::Pdus) -> Result<Pdu, Error> {
    let plain = |kind: PduKind, q: &v2::Pdu| -> Result<Pdu, Error> {
        Ok(Pdu {
            kind,
            request_id: q.request_id,
            error_status: i64::from(q.error_status),
            error_index: i64::from(q.error_index),
            varbinds: from_varbinds(&q.variable_bindings)?,
        })
    };
    match p {
        v2::Pdus::GetRequest(x) => plain(PduKind::Get, &x.0),
        v2::Pdus::GetNextRequest(x) => plain(PduKind::GetNext, &x.0),
        v2::Pdus::Response(x) => plain(PduKind::Response, &x.0),
        v2::Pdus::SetRequest(x) => plain(PduKind::Set, &x.0),
        v2::Pdus::InformRequest(x) => plain(PduKind::Inform, &x.0),
        v2::Pdus::Trap(x) => plain(PduKind::Trap, &x.0),
        v2::Pdus::Report(x) => plain(PduKind::Report, &x.0),
        v2::Pdus::GetBulkRequest(x) => Ok(Pdu {
            kind: PduKind::GetBulk,
            request_id: x.0.request_id,
            error_status: i64::from(x.0.non_repeaters),
            error_index: i64::from(x.0.max_repetitions),
            varbinds: from_varbinds(&x.0.variable_bindings)?,
        }),
    }
}

fn encode_v1_trap(community: &[u8], p: &Pdu, t: &V1Trap) -> Result<Vec<u8>, Error> {
    use rasn_smi::v1::{
        ApplicationSyntax as A, NetworkAddress, ObjectSyntax as S, SimpleSyntax as Si,
    };
    let mut vbs = Vec::new();
    for (o, v) in &p.varbinds {
        let value = match v {
            Value::Integer(i) => S::Simple(Si::Number(Integer::from(*i))),
            Value::OctetString(b) => S::Simple(Si::String(OctetString::from(b.clone()))),
            Value::Oid(x) => S::Simple(Si::Object(to_oid(x)?)),
            Value::Null => S::Simple(Si::Empty),
            Value::IpAddress(ip) => S::ApplicationWide(A::Address(NetworkAddress::Internet(
                rasn_smi::v1::IpAddress((*ip).into()),
            ))),
            Value::Counter32(n) => S::ApplicationWide(A::Counter(rasn_smi::v1::Counter(*n))),
            Value::Gauge32(n) => S::ApplicationWide(A::Gauge(rasn_smi::v1::Gauge(*n))),
            Value::TimeTicks(n) => S::ApplicationWide(A::Ticks(rasn_smi::v1::TimeTicks(*n))),
            other => {
                return Err(Error::Encode(format!("{} in a v1 trap", other.type_name())));
            }
        };
        vbs.push(v1::VarBind {
            name: to_oid(o)?,
            value,
        });
    }
    let m = v1::Message {
        version: Integer::from(0),
        community: OctetString::from(community.to_vec()),
        data: v1::Pdus::Trap(v1::Trap {
            enterprise: to_oid(&t.enterprise)?,
            agent_addr: NetworkAddress::Internet(rasn_smi::v1::IpAddress(t.agent_addr.into())),
            generic_trap: Integer::from(t.generic),
            specific_trap: Integer::from(t.specific),
            time_stamp: rasn_smi::v1::TimeTicks(t.time_stamp),
            variable_bindings: vbs,
        }),
    };
    rasn::ber::encode(&m).map_err(err_e)
}

fn decode_v1(b: &[u8]) -> Result<Message, Error> {
    use rasn_smi::v1::NetworkAddress;
    let m: v1::Message<v1::Pdus> = rasn::ber::decode(b).map_err(err_d)?;
    let v1::Pdus::Trap(t) = &m.data else {
        return Err(Error::Decode(
            "v1 message that is neither v2-shaped nor a trap".into(),
        ));
    };
    let NetworkAddress::Internet(ip) = &t.agent_addr;
    let varbinds = t
        .variable_bindings
        .iter()
        .map(|v| Ok((from_oid(&v.name), from_v1_value(v)?)))
        .collect::<Result<_, Error>>()?;
    Ok(Message::Community {
        version: Version::V1,
        community: m.community.to_vec(),
        pdu: Pdu {
            kind: PduKind::V1Trap(Box::new(V1Trap {
                enterprise: from_oid(&t.enterprise),
                agent_addr: *ip.0,
                generic: int(&t.generic_trap)?,
                specific: int(&t.specific_trap)?,
                time_stamp: t.time_stamp.0,
            })),
            request_id: 0,
            error_status: 0,
            error_index: 0,
            varbinds,
        },
    })
}

/// The USM parameters as bytes (the content of `msgSecurityParameters`).
pub fn encode_usm(u: &UsmParams) -> Result<Vec<u8>, Error> {
    rasn::ber::encode(&v3::USMSecurityParameters {
        authoritative_engine_id: OctetString::from(u.engine_id.clone()),
        authoritative_engine_boots: Integer::from(u.boots),
        authoritative_engine_time: Integer::from(u.time),
        user_name: OctetString::from(u.user.clone()),
        authentication_parameters: OctetString::from(u.auth.clone()),
        privacy_parameters: OctetString::from(u.privacy.clone()),
    })
    .map_err(err_e)
}

/// The USM parameters from bytes.
pub fn decode_usm(b: &[u8]) -> Result<UsmParams, Error> {
    let u: v3::USMSecurityParameters = rasn::ber::decode(b).map_err(err_d)?;
    Ok(UsmParams {
        engine_id: u.authoritative_engine_id.to_vec(),
        boots: int(&u.authoritative_engine_boots)?,
        time: int(&u.authoritative_engine_time)?,
        user: u.user_name.to_vec(),
        auth: u.authentication_parameters.to_vec(),
        privacy: u.privacy_parameters.to_vec(),
    })
}

fn to_scoped(s: &ScopedPdu) -> Result<v3::ScopedPdu, Error> {
    Ok(v3::ScopedPdu {
        engine_id: OctetString::from(s.context_engine_id.clone()),
        name: OctetString::from(s.context_name.clone()),
        data: to_pdus(&s.pdu)?,
    })
}

/// A scoped PDU as bytes (what is encrypted).
pub fn encode_scoped(s: &ScopedPdu) -> Result<Vec<u8>, Error> {
    rasn::ber::encode(&to_scoped(s)?).map_err(err_e)
}

/// A scoped PDU from bytes (what was decrypted). DES pads, so bytes after
/// the scoped PDU are allowed.
pub fn decode_scoped(b: &[u8]) -> Result<ScopedPdu, Error> {
    let (s, _rest): (v3::ScopedPdu, _) = rasn::ber::decode_with_remainder(b).map_err(err_d)?;
    Ok(ScopedPdu {
        context_engine_id: s.engine_id.to_vec(),
        context_name: s.name.to_vec(),
        pdu: from_pdus(&s.data)?,
    })
}

/// A message as bytes.
pub fn encode(m: &Message) -> Result<Vec<u8>, Error> {
    match m {
        Message::Community {
            version,
            community,
            pdu,
        } => {
            if let PduKind::V1Trap(t) = &pdu.kind {
                return encode_v1_trap(community, pdu, t);
            }
            rasn::ber::encode(&v2c::Message {
                version: Integer::from(version.number()),
                community: OctetString::from(community.clone()),
                data: to_pdus(pdu)?,
            })
            .map_err(err_e)
        }
        Message::V3(v) => {
            let scoped_data = match &v.scoped {
                Scoped::Plain(s) => v3::ScopedPduData::CleartextPdu(to_scoped(s)?),
                Scoped::Encrypted(b) => {
                    v3::ScopedPduData::EncryptedPdu(OctetString::from(b.clone()))
                }
            };
            rasn::ber::encode(&v3::Message {
                version: Integer::from(3),
                global_data: v3::HeaderData {
                    message_id: Integer::from(v.msg_id),
                    max_size: Integer::from(v.max_size),
                    flags: OctetString::from(vec![v.flags]),
                    security_model: Integer::from(v.security_model),
                },
                security_parameters: OctetString::from(encode_usm(&v.usm)?),
                scoped_data,
            })
            .map_err(err_e)
        }
    }
}

/// The version field of a message, read without the codec (a sequence, then
/// an integer).
pub fn peek_version(b: &[u8]) -> Option<i64> {
    if b.first() != Some(&0x30) {
        return None;
    }
    let l = *b.get(1)?;
    let at = if l < 0x80 {
        2
    } else {
        2 + usize::from(l & 0x7f)
    };
    if b.get(at) != Some(&0x02) {
        return None;
    }
    let n = usize::from(*b.get(at + 1)?);
    if n == 0 || n > 8 {
        return None;
    }
    let digits = b.get(at + 2..at + 2 + n)?;
    let mut v = if digits[0] & 0x80 != 0 { -1i64 } else { 0 };
    for d in digits {
        v = (v << 8) | i64::from(*d);
    }
    Some(v)
}

/// A message from bytes.
pub fn decode(b: &[u8]) -> Result<Message, Error> {
    match peek_version(b) {
        Some(v @ (0 | 1)) => {
            let version = if v == 0 { Version::V1 } else { Version::V2c };
            match rasn::ber::decode::<v2c::Message<v2::Pdus>>(b) {
                Ok(m) => Ok(Message::Community {
                    version,
                    community: m.community.to_vec(),
                    pdu: from_pdus(&m.data)?,
                }),
                Err(e) if v == 0 => {
                    decode_v1(b).map_err(|e1| Error::Decode(format!("{e}; as a v1 trap: {e1}")))
                }
                Err(e) => Err(err_d(e)),
            }
        }
        Some(3) => {
            let m: v3::Message = rasn::ber::decode(b).map_err(err_d)?;
            let flags = m.global_data.flags.first().copied().unwrap_or(0);
            if m.global_data.flags.len() != 1 {
                return Err(Error::Decode(format!(
                    "msgFlags of {} bytes",
                    m.global_data.flags.len()
                )));
            }
            let scoped = match &m.scoped_data {
                v3::ScopedPduData::CleartextPdu(s) => Scoped::Plain(ScopedPdu {
                    context_engine_id: s.engine_id.to_vec(),
                    context_name: s.name.to_vec(),
                    pdu: from_pdus(&s.data)?,
                }),
                v3::ScopedPduData::EncryptedPdu(b) => Scoped::Encrypted(b.to_vec()),
            };
            Ok(Message::V3(V3Message {
                msg_id: int(&m.global_data.message_id)?,
                max_size: int(&m.global_data.max_size)?,
                flags,
                security_model: int(&m.global_data.security_model)?,
                usm: decode_usm(&m.security_parameters)?,
                scoped,
            }))
        }
        Some(v) => Err(Error::Decode(format!("version {v}"))),
        None => Err(Error::Decode("not an SNMP message".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(s: &str) -> Oid {
        Oid::parse(s).unwrap()
    }

    #[test]
    fn v2c_get_bytes() {
        let m = Message::Community {
            version: Version::V2c,
            community: b"public".to_vec(),
            pdu: Pdu::request(PduKind::Get, 1, &[o("1.3.6.1.2.1.1.1.0")]),
        };
        let b = encode(&m).unwrap();
        assert_eq!(
            b,
            [
                0x30, 0x26, 0x02, 0x01, 0x01, 0x04, 0x06, b'p', b'u', b'b', b'l', b'i', b'c', 0xa0,
                0x19, 0x02, 0x01, 0x01, 0x02, 0x01, 0x00, 0x02, 0x01, 0x00, 0x30, 0x0e, 0x30, 0x0c,
                0x06, 0x08, 0x2b, 0x06, 0x01, 0x02, 0x01, 0x01, 0x01, 0x00, 0x05, 0x00
            ]
        );
        assert_eq!(decode(&b).unwrap(), m);
        assert_eq!(peek_version(&b), Some(1));
    }

    #[test]
    fn every_value_round_trips() {
        let vals = vec![
            Value::Integer(-5),
            Value::OctetString(b"x".to_vec()),
            Value::Oid(o("1.3.6.1")),
            Value::Null,
            Value::IpAddress([10, 1, 2, 3]),
            Value::Counter32(u32::MAX),
            Value::Gauge32(7),
            Value::TimeTicks(100),
            Value::Opaque(vec![1, 2]),
            Value::Counter64(u64::MAX),
            Value::NoSuchObject,
            Value::NoSuchInstance,
            Value::EndOfMibView,
        ];
        let mut p = Pdu::request(PduKind::Response, -7, &[]);
        p.varbinds = vals
            .into_iter()
            .map(|v| (o("1.3.6.1.2.1.1.1.0"), v))
            .collect();
        let m = Message::Community {
            version: Version::V2c,
            community: b"c".to_vec(),
            pdu: p,
        };
        assert_eq!(decode(&encode(&m).unwrap()).unwrap(), m);
    }

    #[test]
    fn v1_trap_round_trips() {
        let mut p = Pdu::request(PduKind::Get, 0, &[]);
        p.kind = PduKind::V1Trap(Box::new(V1Trap {
            enterprise: o("1.3.6.1.4.1.32473.400"),
            agent_addr: [127, 0, 0, 1],
            generic: 3,
            specific: 0,
            time_stamp: 1234,
        }));
        p.varbinds = vec![(o("1.3.6.1.2.1.2.2.1.1.1"), Value::Integer(1))];
        let m = Message::Community {
            version: Version::V1,
            community: b"public".to_vec(),
            pdu: p,
        };
        assert_eq!(decode(&encode(&m).unwrap()).unwrap(), m);
    }

    #[test]
    fn v3_and_bulk_round_trip() {
        let m = Message::V3(V3Message {
            msg_id: 9,
            max_size: 484,
            flags: 4,
            security_model: 3,
            usm: UsmParams {
                engine_id: vec![0x80, 0, 0, 1, 4, b'x'],
                boots: 1,
                time: 2,
                user: b"u".to_vec(),
                auth: vec![0; 12],
                privacy: vec![],
            },
            scoped: Scoped::Plain(ScopedPdu {
                context_engine_id: vec![1],
                context_name: vec![],
                pdu: Pdu::bulk(3, 1, 10, &[o("1.3.6.1.2.1.1.3"), o("1.3.6.1.2.1.2.2.1.2")]),
            }),
        });
        let b = encode(&m).unwrap();
        assert_eq!(peek_version(&b), Some(3));
        assert_eq!(decode(&b).unwrap(), m);
    }

    #[test]
    fn garbage_is_an_error() {
        assert!(decode(&[0x30, 0x03, 0x02, 0x01, 0x07]).is_err());
        assert!(decode(&[0xff]).is_err());
        assert!(decode(&[0x30, 0x05, 0x02, 0x01, 0x01, 0x04, 0x09]).is_err());
    }
}
