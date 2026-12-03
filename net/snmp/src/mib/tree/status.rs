// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The error statuses the tree answers (RFC 3416 §3) and their v1
//! forms (RFC 3584 §4.4).

/// A PDU's `error-status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorStatus {
    /// `noError(0)`.
    NoError,
    /// `tooBig(1)`.
    TooBig,
    /// `noSuchName(2)`, v1 only.
    NoSuchName,
    /// `badValue(3)`, v1 only.
    BadValue,
    /// `readOnly(4)`, v1 only (never sent: RFC 3584 maps to it nothing).
    ReadOnly,
    /// `genErr(5)`.
    GenErr,
    /// `noAccess(6)`.
    NoAccess,
    /// `wrongType(7)`.
    WrongType,
    /// `wrongLength(8)`.
    WrongLength,
    /// `wrongEncoding(9)`.
    WrongEncoding,
    /// `wrongValue(10)`.
    WrongValue,
    /// `noCreation(11)`.
    NoCreation,
    /// `inconsistentValue(12)`.
    InconsistentValue,
    /// `resourceUnavailable(13)`.
    ResourceUnavailable,
    /// `commitFailed(14)`.
    CommitFailed,
    /// `undoFailed(15)`.
    UndoFailed,
    /// `authorizationError(16)`.
    AuthorizationError,
    /// `notWritable(17)`.
    NotWritable,
    /// `inconsistentName(18)`.
    InconsistentName,
}

impl ErrorStatus {
    /// The number on the wire.
    #[must_use]
    pub fn code(self) -> i32 {
        match self {
            Self::NoError => 0,
            Self::TooBig => 1,
            Self::NoSuchName => 2,
            Self::BadValue => 3,
            Self::ReadOnly => 4,
            Self::GenErr => 5,
            Self::NoAccess => 6,
            Self::WrongType => 7,
            Self::WrongLength => 8,
            Self::WrongEncoding => 9,
            Self::WrongValue => 10,
            Self::NoCreation => 11,
            Self::InconsistentValue => 12,
            Self::ResourceUnavailable => 13,
            Self::CommitFailed => 14,
            Self::UndoFailed => 15,
            Self::AuthorizationError => 16,
            Self::NotWritable => 17,
            Self::InconsistentName => 18,
        }
    }

    /// The status a v1 response carries instead (RFC 3584 §4.4).
    #[must_use]
    pub fn v1(self) -> Self {
        match self {
            Self::WrongValue
            | Self::WrongEncoding
            | Self::WrongType
            | Self::WrongLength
            | Self::InconsistentValue => Self::BadValue,
            Self::NoAccess
            | Self::NotWritable
            | Self::NoCreation
            | Self::InconsistentName
            | Self::AuthorizationError => Self::NoSuchName,
            Self::ResourceUnavailable | Self::CommitFailed | Self::UndoFailed => Self::GenErr,
            s => s,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v1_mapping() {
        assert_eq!(ErrorStatus::NotWritable.v1(), ErrorStatus::NoSuchName);
        assert_eq!(ErrorStatus::WrongLength.v1(), ErrorStatus::BadValue);
        assert_eq!(ErrorStatus::CommitFailed.v1(), ErrorStatus::GenErr);
        assert_eq!(ErrorStatus::TooBig.v1(), ErrorStatus::TooBig);
        assert_eq!(ErrorStatus::NotWritable.code(), 17);
    }
}
