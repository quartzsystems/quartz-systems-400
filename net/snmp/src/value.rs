// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SMI values (RFC 2578, 3416) and the exceptions a variable binding may
//! carry instead of a value.

use crate::oid::Oid;

/// A variable binding's value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// `INTEGER` / `Integer32`.
    Integer(i32),
    /// `OCTET STRING`.
    OctetString(Vec<u8>),
    /// `NULL`: the value of a request's bindings.
    Null,
    /// `OBJECT IDENTIFIER`.
    ObjectId(Oid),
    /// `IpAddress` (application 0).
    IpAddress([u8; 4]),
    /// `Counter32` (application 1).
    Counter32(u32),
    /// `Gauge32` / `Unsigned32` (application 2).
    Gauge32(u32),
    /// `TimeTicks`, hundredths of a second (application 3).
    TimeTicks(u32),
    /// `Opaque` (application 4).
    Opaque(Vec<u8>),
    /// `Counter64` (application 6); v2c and v3 only.
    Counter64(u64),
    /// No object here (v2c, v3 exception, context 0).
    NoSuchObject,
    /// The object exists but not this instance (context 1).
    NoSuchInstance,
    /// `GetNext` or `GetBulk` ran past the last object (context 2).
    EndOfMibView,
}

impl Value {
    /// Whether this is one of the three exceptions.
    #[must_use]
    pub fn is_exception(&self) -> bool {
        matches!(
            self,
            Self::NoSuchObject | Self::NoSuchInstance | Self::EndOfMibView
        )
    }

    /// An `OCTET STRING` from text.
    #[must_use]
    pub fn text(s: &str) -> Self {
        Self::OctetString(s.as_bytes().to_vec())
    }
}

/// One variable binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarBind {
    /// The object instance.
    pub oid: Oid,
    /// Its value or exception.
    pub value: Value,
}

impl VarBind {
    /// A binding.
    #[must_use]
    pub fn new(oid: Oid, value: Value) -> Self {
        Self { oid, value }
    }

    /// A request's binding: the OID with `NULL`.
    #[must_use]
    pub fn null(oid: Oid) -> Self {
        Self {
            oid,
            value: Value::Null,
        }
    }
}
