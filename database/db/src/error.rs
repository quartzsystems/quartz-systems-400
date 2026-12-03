// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! One error type for the database layer. Variants with an IBM message
//! ID report it through [`DbError::msgid`]; the text is Quartz's.

use store::StoreError;

/// Result with a [`DbError`].
pub type Result<T> = std::result::Result<T, DbError>;

/// Why a database operation failed.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),

    /// The journal failed.
    #[error(transparent)]
    Journal(#[from] jrn::JrnError),

    /// The object is not a database file.
    #[error("{name} in library {library} is not a database file")]
    NotAFile {
        /// Object name.
        name: String,
        /// Library name.
        library: String,
    },

    /// No member of that name.
    #[error("member {member} not found in file {file}")]
    MemberNotFound {
        /// File name.
        file: String,
        /// Member name.
        member: String,
    },

    /// A member of that name exists.
    #[error("member {member} already exists in file {file}")]
    MemberExists {
        /// File name.
        file: String,
        /// Member name.
        member: String,
    },

    /// `MAXMBRS` reached.
    #[error("file {file} already has its maximum of {max} members")]
    TooManyMembers {
        /// File name.
        file: String,
        /// The maximum.
        max: u32,
    },

    /// `SIZE` reached.
    #[error("member {member} is full at {records} records")]
    MemberFull {
        /// Member name.
        member: String,
        /// Records it holds.
        records: u64,
    },

    /// No record at that relative record number.
    #[error("record {rrn} not found")]
    RecordNotFound {
        /// The RRN asked for.
        rrn: u64,
    },

    /// The record was deleted.
    #[error("record {rrn} is deleted")]
    RecordDeleted {
        /// The RRN asked for.
        rrn: u64,
    },

    /// A record of the wrong size for its format.
    #[error("record of {got} bytes for a format of {want}")]
    RecordLength {
        /// Bytes the format takes.
        want: usize,
        /// Bytes given.
        got: usize,
    },

    /// A key already in a `UNIQUE` access path.
    #[error("duplicate key {key} in member {member} of file {file}")]
    DuplicateKey {
        /// File name.
        file: String,
        /// Member name.
        member: String,
        /// The encoded key, hexadecimal.
        key: String,
    },

    /// A unique access path cannot be built: two records have the same
    /// key.
    #[error(
        "member {member} of file {file} has records with the same key {key}; the unique access path was not built"
    )]
    DuplicateKeys {
        /// File name.
        file: String,
        /// Member name.
        member: String,
        /// The repeated key, hexadecimal.
        key: String,
    },

    /// A field's bytes are not valid for its type.
    #[error("field {field}: {what}")]
    DataMapping {
        /// Field name.
        field: String,
        /// What was wrong.
        what: String,
    },

    /// A keyed operation on a path that must be rebuilt first.
    #[error("access path of member {member} in file {file} is not valid")]
    PathInvalid {
        /// File name.
        file: String,
        /// Member name.
        member: String,
    },

    /// The program was compiled against another level of the format.
    #[error("level check: format {format} of file {file} is {actual}, program expects {expected}")]
    LevelCheck {
        /// File name.
        file: String,
        /// Format name.
        format: String,
        /// Level ID the program expects.
        expected: String,
        /// Level ID the file has.
        actual: String,
    },

    /// Another job holds the record.
    #[error("record {rrn} of member {member} in file {file} is locked by job {holder}")]
    RecordLocked {
        /// File name.
        file: String,
        /// Member name.
        member: String,
        /// The record.
        rrn: u64,
        /// The holding job.
        holder: u64,
    },

    /// Another open data path of the same job holds the record.
    #[error("record {rrn} of member {member} in file {file} is locked by another open of this job")]
    RecordLockedInJob {
        /// File name.
        file: String,
        /// Member name.
        member: String,
        /// The record.
        rrn: u64,
    },

    /// Another job holds the file in a conflicting state.
    #[error("file {file} is in use by job {holder}")]
    FileLocked {
        /// File name.
        file: String,
        /// The holding job.
        holder: u64,
    },

    /// An update or delete with no record read for update.
    #[error("no record of file {file} was read for update")]
    NoLockedRecord {
        /// File name.
        file: String,
    },

    /// An operation on a closed open data path.
    #[error("the file is closed")]
    Closed,

    /// `SHARE(*YES)` open whose usage the shared path does not cover.
    #[error("shared open of {file} member {member} needs more than the open path allows")]
    ShareMismatch {
        /// File name.
        file: String,
        /// Member name.
        member: String,
    },

    /// A physical file or member that logical members depend on.
    #[error("file {file} has dependent logical file {dependent}")]
    HasDependents {
        /// File name.
        file: String,
        /// A dependent logical file.
        dependent: String,
    },

    /// A change under commitment control to a file that is not journaled.
    #[error("file {file} is not journaled; commitment control needs a journal")]
    CommitNeedsJournal {
        /// File name.
        file: String,
    },

    /// An update or delete of a versioned table when it or its history
    /// table is not journaled: `file` the one that is not.
    #[error("file {file} is not journaled; a versioned table's changes need a journal")]
    VersioningNeedsJournal {
        /// File name.
        file: String,
    },

    /// A history row would end before it begins: a row another
    /// transaction changed after this one's system time.
    #[error("the history row of file {file} would end before it begins")]
    SystemTimeConflict {
        /// File name.
        file: String,
    },

    /// `COMMIT(*YES)` open without commitment control started.
    #[error("commitment control is not active for the job")]
    CommitOpen,

    /// `COMMIT`, `ROLLBACK` or `ENDCMTCTL` without `STRCMTCTL`.
    #[error("commitment control is not active")]
    CommitNotActive,

    /// `ENDCMTCTL` while files are open under commitment control.
    #[error("files are open under commitment control")]
    CommitFilesOpen,

    /// `STRCMTCTL` twice.
    #[error("commitment control is already active")]
    CommitActive,

    /// A copy or utility that cannot go on.
    #[error("copy: {what}")]
    Copy {
        /// What stopped it.
        what: String,
    },

    /// A definition the file cannot hold.
    #[error("file definition: {what}")]
    Definition {
        /// What is wrong.
        what: String,
    },

    /// On-disk structures that make no sense.
    #[error("database object {what}")]
    Corrupt {
        /// What was wrong.
        what: String,
    },

    /// An identity column has given every value its range holds.
    #[error("the identity column of file {file} has no more values")]
    IdentityExhausted {
        /// File name.
        file: String,
    },

    /// A record breaks a check constraint.
    #[error("check constraint {cst} of member {member} in file {file} is not met")]
    CheckViolation {
        /// The constraint.
        cst: String,
        /// File name.
        file: String,
        /// Member name.
        member: String,
    },

    /// A foreign key with no parent key to match (insert or update of the
    /// dependent, or a `SET DEFAULT` delete rule).
    #[error(
        "referential constraint {cst} of member {member} in file {file}: no matching parent key"
    )]
    RefNoParent {
        /// The constraint.
        cst: String,
        /// File name.
        file: String,
        /// Member name.
        member: String,
    },

    /// A parent key change or delete prevented by dependent records.
    #[error("referential constraint {cst} of file {dependent} prevents the {} of a parent key in member {member} of file {file}", if *update { "update" } else { "delete" })]
    RefRestricted {
        /// The dependent file's constraint.
        cst: String,
        /// The dependent file.
        dependent: String,
        /// The parent file.
        file: String,
        /// Its member.
        member: String,
        /// An update (else a delete).
        update: bool,
        /// The rule is `NO ACTION` (else `RESTRICT`).
        no_action: bool,
    },

    /// A file whose constraint is in check pending.
    #[error("constraint {cst} of file {file} is in check pending")]
    CheckPending {
        /// The constraint.
        cst: String,
        /// File name.
        file: String,
    },

    /// A delete rule that changes dependent records needs the files journaled.
    #[error(
        "file {file} must be journaled, with its dependent files, for the delete rules of its constraints"
    )]
    RuleNeedsJournal {
        /// File name.
        file: String,
    },

    /// A constraint that cannot be added, removed or changed, with IBM's
    /// diagnostic.
    #[error("{what}")]
    Constraint {
        /// The escape: `CPF32B0` add, `CPF32B1` remove, `CPF32B2` change.
        msgid: &'static str,
        /// Why.
        reason: crate::cst::ops::Refusal,
        /// The constraint.
        cst: String,
        /// What is wrong.
        what: String,
    },

    /// A trigger that cannot be added, removed or changed, with IBM's
    /// diagnostic (`CPF32C6` after it).
    #[error("{what}")]
    Trigger {
        /// The operation code `CPF32C6` names (`trg::ops::op`).
        op: u8,
        /// Why.
        reason: crate::trg::ops::Refusal,
        /// What is wrong.
        what: String,
    },

    /// A trigger program ended in an exception or could not be called.
    #[error("trigger {trigger} of file {file} failed: {} {}", failure.msgid, failure.text)]
    TriggerFailed {
        /// The file.
        file: String,
        /// The trigger.
        trigger: String,
        /// A before trigger (nothing was changed).
        before: bool,
        /// The program's failure.
        failure: crate::trg::Failure,
    },

    /// Trigger programs must be called before the change is made: the
    /// operation is resumed once they were (`trg::Mode::Defer`).
    #[error("trigger programs are due")]
    TriggersDue {
        /// The calls, in order.
        calls: Vec<crate::trg::Call>,
    },

    /// A change a trigger fires for, made where no trigger program can be
    /// called.
    #[error("file {file} has triggers, and this function cannot call trigger programs")]
    TriggerNotCallable {
        /// The file.
        file: String,
    },

    /// A new record format a dependent logical file cannot be re-derived
    /// over: it uses a field the format drops or changes past what the
    /// logical field can take.
    #[error("logical file {dependent} uses field {field} of {file}, which the change {what}")]
    DependentUses {
        /// The physical file.
        file: String,
        /// The logical file.
        dependent: String,
        /// The physical file's field.
        field: String,
        /// `drops` or `changes`.
        what: &'static str,
    },

    /// A long operation ended at one of its pauses ([`crate::Pause`]).
    #[error("the operation was ended before it finished")]
    Ended,
}

impl DbError {
    /// The message ID a later phase sends for this error, if any.
    #[must_use]
    pub fn msgid(&self) -> Option<&'static str> {
        Some(match self {
            Self::Store(e) => return e.msgid(),
            Self::Journal(e) => return e.msgid(),
            Self::NotAFile { .. } => "CPF9812",
            Self::MemberNotFound { .. } => "CPF9815",
            Self::MemberExists { .. } => "CPF5812",
            Self::TooManyMembers { .. } => "CPF7306",
            Self::RecordNotFound { .. } | Self::RecordDeleted { .. } => "CPF5006",
            Self::DuplicateKey { .. } => "CPF5026",
            Self::DataMapping { .. } => "CPF5029",
            Self::PathInvalid { .. } | Self::DuplicateKeys { .. } => "CPF5090",
            Self::LevelCheck { .. } => "CPF4131",
            Self::RecordLocked { .. } => "CPF5027",
            Self::RecordLockedInJob { .. } => "CPF5032",
            Self::FileLocked { .. } => "CPF4128",
            Self::NoLockedRecord { .. } => "CPF501B",
            Self::ShareMismatch { .. } => "CPF4123",
            Self::Copy { .. } => "CPF2817",
            Self::CommitNeedsJournal { .. }
            | Self::RuleNeedsJournal { .. }
            | Self::VersioningNeedsJournal { .. } => "CPF4328",
            Self::SystemTimeConflict { .. } => "CPF503B",
            Self::CommitOpen => "CPF4293",
            Self::CommitNotActive => "CPF8350",
            Self::CommitActive => "CPF8351",
            Self::CommitFilesOpen => "CPF8355",
            Self::Corrupt { .. } => "CPF3113",
            Self::CheckViolation { .. } => "CPF502F",
            Self::RefNoParent { .. } => "CPF502D",
            Self::RefRestricted { .. } => "CPF503A",
            Self::CheckPending { .. } => "CPF523B",
            Self::Constraint { msgid, .. } => msgid,
            Self::Trigger { .. } => "CPF32C6",
            Self::TriggerFailed { .. } | Self::TriggerNotCallable { .. } => "CPF502B",
            Self::MemberFull { .. }
            | Self::RecordLength { .. }
            | Self::HasDependents { .. }
            | Self::DependentUses { .. }
            | Self::IdentityExhausted { .. }
            | Self::Closed
            | Self::TriggersDue { .. }
            | Self::Ended
            | Self::Definition { .. } => return None,
        })
    }
}
