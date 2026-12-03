// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! An object's definition: name, OID, syntax, access and whether QS/400
//! serves it. Every leaf a module knows (scalars and columns) has one.

use crate::oid::Oid;
use crate::value::Value;

/// An object's base type (RFC 2578 §7.1), what a `GET` answers with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Syntax {
    /// `INTEGER`, `Integer32` and enumerations.
    Integer,
    /// `OCTET STRING` and its conventions (`DisplayString`, `DateAndTime`).
    OctetString,
    /// `OBJECT IDENTIFIER`.
    ObjectId,
    /// `IpAddress`.
    IpAddress,
    /// `Counter32`.
    Counter32,
    /// `Gauge32` and `Unsigned32`.
    Gauge32,
    /// `TimeTicks`.
    TimeTicks,
    /// `Counter64`: never shown to a v1 manager (RFC 3584 §4.2.2).
    Counter64,
}

impl Syntax {
    /// The SMI name, as the docs' tables show it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Integer => "INTEGER",
            Self::OctetString => "OCTET STRING",
            Self::ObjectId => "OBJECT IDENTIFIER",
            Self::IpAddress => "IpAddress",
            Self::Counter32 => "Counter32",
            Self::Gauge32 => "Gauge32",
            Self::TimeTicks => "TimeTicks",
            Self::Counter64 => "Counter64",
        }
    }

    /// Whether `v` is a value of this syntax.
    #[must_use]
    pub fn matches(self, v: &Value) -> bool {
        matches!(
            (self, v),
            (Self::Integer, Value::Integer(_))
                | (Self::OctetString, Value::OctetString(_))
                | (Self::ObjectId, Value::ObjectId(_))
                | (Self::IpAddress, Value::IpAddress(_))
                | (Self::Counter32, Value::Counter32(_))
                | (Self::Gauge32, Value::Gauge32(_))
                | (Self::TimeTicks, Value::TimeTicks(_))
                | (Self::Counter64, Value::Counter64(_))
        )
    }
}

/// What a `SET` may write to a read-write object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Write {
    /// A `DisplayString` of at most this many bytes (RFC 2579): printable
    /// ASCII, CR followed by LF or NUL, LF.
    Text(usize),
    /// `TestAndIncr` (RFC 2579): the set must name the current value.
    TestAndIncr,
}

/// How QS/400 lets an object be reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// An index column: never read (`noSuchObject`).
    NotAccessible,
    /// Only in notifications (`noSuchObject` to a `GET`).
    ForNotify,
    /// Read only. Objects the MIB makes read-write and QS/400 does not
    /// let be set are read-only here and answer `notWritable`.
    ReadOnly,
    /// Read and set.
    ReadWrite(Write),
}

/// Whether QS/400 serves the object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Served: instances when the data has them.
    Served,
    /// Defined by the MIB, not served: `noSuchObject`.
    Absent,
}

/// One leaf object: a scalar (instance `.0`) or a column (instances by
/// index). Its OID is `base` followed by `arc`.
#[derive(Clone, Copy, Debug)]
pub struct Obj {
    /// The MIB's descriptor (`ifInOctets`).
    pub name: &'static str,
    /// The group or entry the object is under.
    pub base: &'static [u32],
    /// The object's arc below `base`.
    pub arc: u32,
    /// Its syntax.
    pub syntax: Syntax,
    /// Its access here.
    pub access: Access,
    /// Served or not.
    pub state: State,
}

impl Obj {
    /// A served read-only object.
    #[must_use]
    pub const fn ro(name: &'static str, base: &'static [u32], arc: u32, syntax: Syntax) -> Self {
        Self {
            name,
            base,
            arc,
            syntax,
            access: Access::ReadOnly,
            state: State::Served,
        }
    }

    /// A served object a `SET` may write.
    #[must_use]
    pub const fn rw(
        name: &'static str,
        base: &'static [u32],
        arc: u32,
        syntax: Syntax,
        write: Write,
    ) -> Self {
        Self {
            name,
            base,
            arc,
            syntax,
            access: Access::ReadWrite(write),
            state: State::Served,
        }
    }

    /// An index column (not-accessible).
    #[must_use]
    pub const fn index(name: &'static str, base: &'static [u32], arc: u32, syntax: Syntax) -> Self {
        Self {
            name,
            base,
            arc,
            syntax,
            access: Access::NotAccessible,
            state: State::Served,
        }
    }

    /// An object only notifications carry.
    #[must_use]
    pub const fn notify(
        name: &'static str,
        base: &'static [u32],
        arc: u32,
        syntax: Syntax,
    ) -> Self {
        Self {
            name,
            base,
            arc,
            syntax,
            access: Access::ForNotify,
            state: State::Served,
        }
    }

    /// An object of the MIB QS/400 does not serve.
    #[must_use]
    pub const fn absent(
        name: &'static str,
        base: &'static [u32],
        arc: u32,
        syntax: Syntax,
    ) -> Self {
        Self {
            name,
            base,
            arc,
            syntax,
            access: Access::ReadOnly,
            state: State::Absent,
        }
    }

    /// The object's OID.
    #[must_use]
    pub fn oid(&self) -> Oid {
        let mut v = self.base.to_vec();
        v.push(self.arc);
        Oid::from_slice(&v)
    }

    /// Whether a `GET` can read instances of it.
    #[must_use]
    pub fn readable(&self) -> bool {
        self.state == State::Served
            && matches!(self.access, Access::ReadOnly | Access::ReadWrite(_))
    }
}
