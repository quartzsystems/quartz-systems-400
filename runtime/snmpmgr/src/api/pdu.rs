// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The program's `snmppdu` and `varBind` list: read as a request, and
//! the answer written back into the caller's storage.
//!
//! Values cross as `QSYSINC/H(QTOMEAPI)` says: `INTEGER`, `Counter`,
//! `Gauge`, `TimeTicks` and `UInteger32` as a 4-byte big-endian integer
//! behind `int_val`, `Counter64` as 8 bytes; `OCTET STRING` and
//! `Opaque` as their bytes, unconverted; `OBJECT IDENTIFIER` and
//! `IpAddress` as dotted text in the job's CCSID (a set's `IpAddress`
//! may also be its 4 bytes). A value returned longer than `val_len` is
//! cut to it, `val_len` is set to the whole length and the function
//! answers `API_RC_VAL_LEN_LESS_THAN_RETURNED_VAL_LEN`; a string that
//! fits with room to spare is followed by a NUL.

use std::net::Ipv4Addr;

use mi::Job;
use snmp::Oid;
use snmp::value::{Value, VarBind};

use crate::consts::*;
use crate::mem::{self, Codec, PDU, VARBIND, be_i32, ptr_at};

/// The program's PDU.
#[derive(Debug, Clone)]
pub struct ProgPdu {
    /// `pdu_type`.
    pub kind: u8,
    /// `error_status` (`non_repeaters` in a `GetBulk`).
    pub a: i32,
    /// `error_index` (`maximum_repetitions` in a `GetBulk`).
    pub b: i32,
    /// Its bindings.
    pub binds: Vec<ProgBind>,
}

/// One of the program's bindings.
#[derive(Debug, Clone)]
pub struct ProgBind {
    /// The `varBind`'s address.
    pub at: u128,
    /// `oid`'s pointer.
    pub oid_p: u128,
    /// `asn_type`.
    pub asn: u8,
    /// `val_len`.
    pub val_len: i32,
    /// `val`'s pointer.
    pub val_p: u128,
}

/// Reads a PDU and its bindings.
///
/// # Errors
/// `API_RC_INVALID_PDU_POINTER` for a null pointer,
/// `API_RC_INVALID_POINTER` for storage that is not there,
/// `API_RC_OUT_OF_VARBINDS` past [`MAX_VARBINDS`].
pub fn read(j: &Job, p: u128) -> Result<ProgPdu, i32> {
    if mem::is_null(p) {
        return Err(API_RC_INVALID_PDU_POINTER);
    }
    let b = mem::bytes(j, p, PDU).ok_or(API_RC_INVALID_POINTER)?;
    let mut pdu = ProgPdu {
        kind: b[0],
        a: be_i32(b, 4),
        b: be_i32(b, 8),
        binds: Vec::new(),
    };
    let mut next = ptr_at(b, 16);
    while !mem::is_null(next) {
        if pdu.binds.len() == MAX_VARBINDS {
            return Err(API_RC_OUT_OF_VARBINDS);
        }
        let v = mem::bytes(j, next, VARBIND).ok_or(API_RC_INVALID_POINTER)?;
        pdu.binds.push(ProgBind {
            at: next,
            oid_p: ptr_at(v, 16),
            asn: v[32],
            val_len: be_i32(v, 36),
            val_p: ptr_at(v, 48),
        });
        next = ptr_at(v, 0);
    }
    Ok(pdu)
}

/// A binding's OID.
///
/// # Errors
/// `API_RC_INVALID_OID`.
pub fn oid(j: &Job, codec: Codec, b: &ProgBind) -> Result<Oid, i32> {
    let t = codec.arg(j, b.oid_p).ok_or(API_RC_INVALID_OID)?;
    let t = t.trim();
    if t.len() > API_MAX_OID_SIZE {
        return Err(API_RC_INVALID_OID);
    }
    t.parse().map_err(|_| API_RC_INVALID_OID)
}

/// Every binding's OID.
///
/// # Errors
/// `API_RC_INVALID_OID`.
pub fn oids(j: &Job, codec: Codec, p: &ProgPdu) -> Result<Vec<Oid>, i32> {
    p.binds.iter().map(|b| oid(j, codec, b)).collect()
}

/// The value bytes a set's binding gives.
fn value_bytes(j: &Job, b: &ProgBind) -> Result<Vec<u8>, i32> {
    if b.val_len < 0 {
        return Err(API_RC_NOT_OK);
    }
    let n = usize::try_from(b.val_len).unwrap_or(0);
    if n == 0 {
        return Ok(Vec::new());
    }
    if mem::is_null(b.val_p) {
        return Err(API_RC_INVALID_VALUE);
    }
    mem::bytes(j, b.val_p, n)
        .map(|v| v.to_vec())
        .ok_or(API_RC_INVALID_POINTER)
}

/// Text without the NUL that may end it.
fn text_of(codec: Codec, v: &[u8]) -> String {
    let end = v.iter().position(|&c| c == 0).unwrap_or(v.len());
    codec.text(&v[..end]).trim().to_string()
}

fn int4(v: &[u8]) -> Result<[u8; 4], i32> {
    <[u8; 4]>::try_from(v).map_err(|_| API_RC_INVALID_VALUE_REP)
}

/// A set's binding as the value to send.
///
/// # Errors
/// `API_RC_INVALID_OID`, `API_RC_INVALID_VALUE` (no value, or a type
/// not sent), `API_RC_INVALID_VALUE_REP`, `API_RC_NOT_OK` (a negative
/// `val_len`).
pub fn set_bind(j: &Job, codec: Codec, b: &ProgBind) -> Result<VarBind, i32> {
    let o = oid(j, codec, b)?;
    if b.asn == asn::NULL {
        return Ok(VarBind::null(o));
    }
    let v = value_bytes(j, b)?;
    let value = match b.asn {
        asn::INTEGER => Value::Integer(i32::from_be_bytes(int4(&v)?)),
        asn::OCTET_STRING => Value::OctetString(v),
        asn::OPAQUE => Value::Opaque(v),
        asn::OBJECT_IDENTIFIER => Value::ObjectId(
            text_of(codec, &v)
                .parse()
                .map_err(|_| API_RC_INVALID_VALUE_REP)?,
        ),
        asn::IP_ADDRESS => match text_of(codec, &v).parse::<Ipv4Addr>() {
            Ok(a) => Value::IpAddress(a.octets()),
            Err(_) if v.len() == 4 => Value::IpAddress(int4(&v)?),
            Err(_) => return Err(API_RC_INVALID_VALUE_REP),
        },
        asn::COUNTER => Value::Counter32(u32::from_be_bytes(int4(&v)?)),
        asn::GAUGE | asn::UINTEGER32 => Value::Gauge32(u32::from_be_bytes(int4(&v)?)),
        asn::TIME_TICKS => Value::TimeTicks(u32::from_be_bytes(int4(&v)?)),
        asn::COUNTER64 => Value::Counter64(u64::from_be_bytes(
            <[u8; 8]>::try_from(v.as_slice()).map_err(|_| API_RC_INVALID_VALUE_REP)?,
        )),
        _ => return Err(API_RC_INVALID_VALUE),
    };
    Ok(VarBind::new(o, value))
}

/// A value as the program receives it: its `asn_type` and bytes, and
/// whether the bytes are text (followed by a NUL when room allows).
#[must_use]
pub fn image(codec: Codec, v: &Value) -> (u8, Vec<u8>, bool) {
    match v {
        Value::Integer(n) => (asn::INTEGER, n.to_be_bytes().to_vec(), false),
        Value::OctetString(b) => (asn::OCTET_STRING, b.clone(), true),
        Value::Opaque(b) => (asn::OPAQUE, b.clone(), true),
        Value::Null => (asn::NULL, Vec::new(), false),
        Value::ObjectId(o) => (asn::OBJECT_IDENTIFIER, codec.bytes(&o.to_string()), true),
        Value::IpAddress(a) => (
            asn::IP_ADDRESS,
            codec.bytes(&Ipv4Addr::from(*a).to_string()),
            true,
        ),
        Value::Counter32(n) => (asn::COUNTER, n.to_be_bytes().to_vec(), false),
        Value::Gauge32(n) => (asn::GAUGE, n.to_be_bytes().to_vec(), false),
        Value::TimeTicks(n) => (asn::TIME_TICKS, n.to_be_bytes().to_vec(), false),
        Value::Counter64(n) => (asn::COUNTER64, n.to_be_bytes().to_vec(), false),
        Value::NoSuchObject => (asn::NO_SUCH_OBJECT, Vec::new(), false),
        Value::NoSuchInstance => (asn::NO_SUCH_INSTANCE, Vec::new(), false),
        Value::EndOfMibView => (asn::END_OF_MIB_VIEW, Vec::new(), false),
    }
}

/// Writes one answer into a binding: its value, and its OID when
/// `with_oid` (`GetNext` and `GetBulk` name the object they found). The
/// return code: `API_RC_OK`, the warning, or an error.
pub fn write_bind(j: &Job, codec: Codec, b: &ProgBind, vb: &VarBind, with_oid: bool) -> i32 {
    let mut rc = API_RC_OK;
    if with_oid {
        let mut t = codec.bytes(&vb.oid.to_string());
        t.push(0);
        match mem::bytes(j, b.oid_p, t.len()) {
            Some(dst) => dst.copy_from_slice(&t),
            None if mem::is_null(b.oid_p) => return API_RC_INVALID_VALUE,
            None => rc = API_RC_VAL_LEN_LESS_THAN_RETURNED_VAL_LEN,
        }
    }
    let Some(head) = mem::bytes(j, b.at, VARBIND) else {
        return API_RC_INVALID_POINTER;
    };
    let (kind, data, text) = image(codec, &vb.value);
    head[32] = kind;
    let len = i32::try_from(data.len()).unwrap_or(i32::MAX);
    if data.is_empty() {
        head[36..40].copy_from_slice(&0i32.to_be_bytes());
        return rc;
    }
    if b.val_len < 0 {
        return API_RC_NOT_OK;
    }
    if mem::is_null(b.val_p) {
        return API_RC_INVALID_VALUE;
    }
    let room = usize::try_from(b.val_len)
        .unwrap_or(0)
        .min(mem::room(j, b.val_p));
    let n = data.len().min(room);
    if let Some(dst) = mem::bytes(j, b.val_p, n) {
        dst.copy_from_slice(&data[..n]);
    }
    if text
        && n < room
        && let Some(z) = mem::bytes(j, mem::raw(add(j, b.val_p, n)), 1)
    {
        z[0] = 0;
    }
    head[36..40].copy_from_slice(&len.to_be_bytes());
    if n < data.len() {
        rc = API_RC_VAL_LEN_LESS_THAN_RETURNED_VAL_LEN;
    }
    rc
}

/// The pointer `off` bytes past `p`.
fn add(j: &Job, p: u128, off: usize) -> mi::FatPtr {
    j.spaces
        .add(mem::fat(p), i64::try_from(off).unwrap_or(0))
        .unwrap_or_else(|_| mi::FatPtr::null())
}

/// Writes a PDU's type, error status and error index.
pub fn write_head(j: &Job, p: u128, kind: Option<u8>, status: i32, index: i32) {
    if let Some(b) = mem::bytes(j, p, PDU) {
        if let Some(k) = kind {
            b[0] = k;
        }
        b[4..8].copy_from_slice(&status.to_be_bytes());
        b[8..12].copy_from_slice(&index.to_be_bytes());
    }
}

/// Marks a binding of a response list that no answer filled: no type,
/// no value, an empty OID.
pub fn clear_bind(j: &Job, b: &ProgBind) {
    if let Some(head) = mem::bytes(j, b.at, VARBIND) {
        head[32] = asn::UNKNOWN;
        head[36..40].copy_from_slice(&0i32.to_be_bytes());
    }
    if let Some(o) = mem::bytes(j, b.oid_p, 1) {
        o[0] = 0;
    }
}

/// Writes answers into bindings in order; the worst return code (an
/// error before the warning). Bindings and answers must be as many.
pub fn write_all(
    j: &Job,
    codec: Codec,
    binds: &[ProgBind],
    vbs: &[VarBind],
    with_oid: bool,
) -> i32 {
    let mut rc = API_RC_OK;
    for (b, vb) in binds.iter().zip(vbs) {
        let r = write_bind(j, codec, b, vb, with_oid);
        if r != API_RC_OK && r != API_RC_VAL_LEN_LESS_THAN_RETURNED_VAL_LEN {
            return r;
        }
        rc = rc.max(r);
    }
    rc
}
