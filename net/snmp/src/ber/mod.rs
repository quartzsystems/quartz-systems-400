// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The BER subset SNMP uses (X.690, RFC 3417 §8): single-byte tags,
//! definite lengths, INTEGER, OCTET STRING, NULL, OBJECT IDENTIFIER,
//! SEQUENCE, the application types and the context exceptions.
//!
//! Reading refuses indefinite lengths, lengths of more than four bytes
//! or past the buffer, high tag numbers, non-minimal integers and
//! sub-identifiers, integers wider than their type and nesting deeper
//! than [`MAX_DEPTH`]. A length in more bytes than it needs is accepted,
//! as RFC 3417 §8 allows. Writing is canonical: minimal lengths and
//! integers, so a message re-encoded is byte for byte what was digested.

mod read;
pub mod smi;
mod write;

pub use read::Reader;
pub use write::Writer;

/// The tags SNMP uses.
pub mod tag {
    /// `INTEGER`.
    pub const INTEGER: u8 = 0x02;
    /// `OCTET STRING`.
    pub const OCTET_STRING: u8 = 0x04;
    /// `NULL`.
    pub const NULL: u8 = 0x05;
    /// `OBJECT IDENTIFIER`.
    pub const OID: u8 = 0x06;
    /// `SEQUENCE` (constructed).
    pub const SEQUENCE: u8 = 0x30;
    /// `IpAddress`, application 0.
    pub const IP_ADDRESS: u8 = 0x40;
    /// `Counter32`, application 1.
    pub const COUNTER32: u8 = 0x41;
    /// `Gauge32`, application 2.
    pub const GAUGE32: u8 = 0x42;
    /// `TimeTicks`, application 3.
    pub const TIMETICKS: u8 = 0x43;
    /// `Opaque`, application 4.
    pub const OPAQUE: u8 = 0x44;
    /// `Counter64`, application 6.
    pub const COUNTER64: u8 = 0x46;
    /// `noSuchObject`, context 0 (primitive NULL).
    pub const NO_SUCH_OBJECT: u8 = 0x80;
    /// `noSuchInstance`, context 1.
    pub const NO_SUCH_INSTANCE: u8 = 0x81;
    /// `endOfMibView`, context 2.
    pub const END_OF_MIB_VIEW: u8 = 0x82;
    /// The constructed bit.
    pub const CONSTRUCTED: u8 = 0x20;
}

/// The deepest nesting read: a v3 message, its scoped PDU, the PDU, the
/// binding list and a binding are five; three spare.
pub const MAX_DEPTH: usize = 8;

/// Why bytes are not the BER expected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BerError {
    /// The element runs past the end of its buffer.
    #[error("the element is truncated")]
    Truncated,
    /// An indefinite length (`0x80`).
    #[error("an indefinite length")]
    Indefinite,
    /// A length in more than four bytes (or `0xff`).
    #[error("a length in too many bytes")]
    LengthForm,
    /// A tag number above 30 (the multi-byte tag form).
    #[error("a multi-byte tag")]
    HighTag,
    /// Another tag than the one expected.
    #[error("tag {found:#04x} where {expected:#04x} was expected")]
    Tag {
        /// The tag the grammar wants.
        expected: u8,
        /// The tag found.
        found: u8,
    },
    /// Nesting deeper than [`MAX_DEPTH`].
    #[error("the elements are nested too deep")]
    Depth,
    /// An integer or sub-identifier not in its fewest bytes, or empty.
    #[error("an integer not in its minimal form")]
    NonMinimal,
    /// An integer outside its type's range.
    #[error("an integer outside its type's range")]
    Range,
    /// An object identifier that breaks RFC 2578's rules.
    #[error("an object identifier that is not valid")]
    Oid,
    /// A NULL or exception with content, or an IpAddress not 4 bytes.
    #[error("a value of the wrong length")]
    Length,
    /// Bytes after the last element where none may be.
    #[error("bytes after the end of the element")]
    Trailing,
    /// A tag no SNMP value has.
    #[error("tag {0:#04x} is not an SNMP value")]
    UnknownValue(u8),
}

#[cfg(test)]
mod tests;
