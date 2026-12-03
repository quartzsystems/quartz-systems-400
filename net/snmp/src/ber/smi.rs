// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SMI values and variable bindings in BER.

use super::{BerError, Reader, Writer, tag};
use crate::value::{Value, VarBind};

/// Writes a value.
pub fn write_value(w: &mut Writer, v: &Value) {
    match v {
        Value::Integer(i) => w.integer(tag::INTEGER, i64::from(*i)),
        Value::OctetString(s) => w.octets(tag::OCTET_STRING, s),
        Value::Null => w.null(tag::NULL),
        Value::ObjectId(o) => w.oid(tag::OID, o),
        Value::IpAddress(a) => w.octets(tag::IP_ADDRESS, a),
        Value::Counter32(n) => w.unsigned(tag::COUNTER32, u64::from(*n)),
        Value::Gauge32(n) => w.unsigned(tag::GAUGE32, u64::from(*n)),
        Value::TimeTicks(n) => w.unsigned(tag::TIMETICKS, u64::from(*n)),
        Value::Opaque(s) => w.octets(tag::OPAQUE, s),
        Value::Counter64(n) => w.unsigned(tag::COUNTER64, *n),
        Value::NoSuchObject => w.null(tag::NO_SUCH_OBJECT),
        Value::NoSuchInstance => w.null(tag::NO_SUCH_INSTANCE),
        Value::EndOfMibView => w.null(tag::END_OF_MIB_VIEW),
    }
}

/// Reads a value.
///
/// # Errors
/// [`BerError::UnknownValue`] for a tag no SMI value has, or the type's
/// own error.
pub fn read_value(r: &mut Reader<'_>) -> Result<Value, BerError> {
    let t = r.peek_tag().ok_or(BerError::Truncated)?;
    Ok(match t {
        tag::INTEGER => Value::Integer(r.integer(t)?),
        tag::OCTET_STRING => Value::OctetString(r.octets(t)?.to_vec()),
        tag::NULL => {
            r.null(t)?;
            Value::Null
        }
        tag::OID => Value::ObjectId(r.oid(t)?),
        tag::IP_ADDRESS => {
            let c = r.octets(t)?;
            Value::IpAddress(c.try_into().map_err(|_| BerError::Length)?)
        }
        tag::COUNTER32 => Value::Counter32(r.unsigned(t)?),
        tag::GAUGE32 => Value::Gauge32(r.unsigned(t)?),
        tag::TIMETICKS => Value::TimeTicks(r.unsigned(t)?),
        tag::OPAQUE => Value::Opaque(r.octets(t)?.to_vec()),
        tag::COUNTER64 => Value::Counter64(r.unsigned64(t)?),
        tag::NO_SUCH_OBJECT => {
            r.null(t)?;
            Value::NoSuchObject
        }
        tag::NO_SUCH_INSTANCE => {
            r.null(t)?;
            Value::NoSuchInstance
        }
        tag::END_OF_MIB_VIEW => {
            r.null(t)?;
            Value::EndOfMibView
        }
        _ if t & 0x1f == 0x1f => return Err(BerError::HighTag),
        _ => return Err(BerError::UnknownValue(t)),
    })
}

/// Writes a binding list (`VarBindList`).
pub fn write_varbinds(w: &mut Writer, vbs: &[VarBind]) {
    w.constructed(tag::SEQUENCE, |w| {
        for vb in vbs {
            w.constructed(tag::SEQUENCE, |w| {
                w.oid(tag::OID, &vb.oid);
                write_value(w, &vb.value);
            });
        }
    });
}

/// Reads a binding list.
///
/// # Errors
/// Any [`BerError`] of the list, a binding or its value.
pub fn read_varbinds(r: &mut Reader<'_>) -> Result<Vec<VarBind>, BerError> {
    let mut list = r.sequence(tag::SEQUENCE)?;
    let mut out = Vec::new();
    while !list.is_empty() {
        let mut vb = list.sequence(tag::SEQUENCE)?;
        let oid = vb.oid(tag::OID)?;
        let value = read_value(&mut vb)?;
        vb.finish()?;
        out.push(VarBind { oid, value });
    }
    Ok(out)
}
