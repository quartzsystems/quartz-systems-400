// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! One error type for SQL. Each variant knows its `SQLCODE` and
//! `SQLSTATE`; the text is Quartz's.

/// Result with an [`SqlError`].
pub type Result<T> = std::result::Result<T, SqlError>;

/// Why a statement failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SqlError {
    /// The text does not parse.
    #[error("syntax error at line {line} column {col}: {found}; expected {expected}")]
    Syntax {
        /// Line, from 1.
        line: u32,
        /// Column, from 1.
        col: u32,
        /// What was there.
        found: String,
        /// What would have fitted.
        expected: String,
    },

    /// Valid SQL this release does not do.
    #[error("not supported: {what}")]
    Unsupported {
        /// The construct.
        what: String,
    },

    /// A name of more than two parts.
    #[error("qualified name {name} has too many parts")]
    ThreePartName {
        /// The name as written.
        name: String,
    },

    /// A name longer than its kind allows.
    #[error("the name {name} is longer than {max} characters")]
    NameTooLong {
        /// The name.
        name: String,
        /// The most characters allowed.
        max: usize,
    },

    /// A literal that cannot be a value.
    #[error("literal {text} is not valid: {what}")]
    Literal {
        /// The literal.
        text: String,
        /// What is wrong.
        what: String,
    },

    /// A table, index, schema or other object that does not exist.
    #[error("{kind} {name} not found")]
    ObjectNotFound {
        /// The name as written.
        name: String,
        /// What kind of object.
        kind: &'static str,
    },

    /// A column that no table in scope has.
    #[error("column {name} not found")]
    ColumnNotFound {
        /// The name.
        name: String,
    },

    /// A column more than one table in scope has.
    #[error("column {name} is ambiguous")]
    AmbiguousColumn {
        /// The name.
        name: String,
    },

    /// A value that cannot become the type needed.
    #[error("conversion: {what}")]
    Conversion {
        /// What failed.
        what: String,
    },

    /// Operands of types that do not go together.
    #[error("incompatible types: {what}")]
    TypeMismatch {
        /// Which.
        what: String,
    },

    /// A value too large for its target.
    #[error("overflow: {what}")]
    Overflow {
        /// What failed.
        what: String,
    },

    /// Null into a column that does not allow it.
    #[error("column {column} does not allow null")]
    NullNotAllowed {
        /// The column.
        column: String,
    },

    /// A duplicate key.
    #[error("duplicate key: {what}")]
    DuplicateKey {
        /// Which.
        what: String,
    },

    /// A unique index over rows that repeat its key: not created.
    #[error("the rows repeat a key of the unique index: {what}")]
    DuplicateRows {
        /// Which.
        what: String,
    },

    /// A row or object another job holds.
    #[error("locked: {what}")]
    Locked {
        /// Which.
        what: String,
    },

    /// A change under commitment control to an unjournaled table.
    #[error("{what}")]
    NotJournaled {
        /// Which.
        what: String,
    },

    /// A cursor used in the wrong state.
    #[error("cursor {cursor} {what}")]
    CursorState {
        /// The cursor.
        cursor: String,
        /// What is wrong.
        what: String,
    },

    /// A value was given for a `GENERATED ALWAYS` identity column.
    #[error("column {column} is an identity column the system generates")]
    IdentityValue {
        /// The column.
        column: String,
    },

    /// A scalar subquery with more than one row.
    #[error("the subquery returned more than one row")]
    TooManyRows,

    /// A division by zero.
    #[error("division by zero")]
    DivideByZero,

    /// Wrong number of values for the columns.
    #[error("{what}")]
    ValueCount {
        /// Which.
        what: String,
    },

    /// The user lacks the authority the statement needs.
    #[error("{what}")]
    NotAuthorized {
        /// What was refused.
        what: String,
    },

    /// The statement needed more working storage than one may hold.
    #[error("{what}")]
    ResourceLimit {
        /// What ran out.
        what: String,
    },

    /// The statement was ended by a cancel from outside it.
    #[error("the statement was cancelled")]
    Cancelled,
    /// Nested too deeply to run (`SQL0101`).
    #[error("the statement is too long or too complex")]
    TooComplex,

    /// Allowed only at the start of a unit of work: changes are not
    /// committed or rolled back.
    #[error("{what} is allowed only before the unit of work changes anything")]
    UnitOfWork {
        /// The statement.
        what: String,
    },

    /// An object of that name exists (`SQL0601`).
    #[error("{name} type {kind} already exists")]
    Exists {
        /// The name.
        name: String,
        /// Its type, `*FILE`, `*LIB`, ...
        kind: &'static str,
    },

    /// `FOR SYSTEM NAME` that cannot be given (`SQL7029`).
    #[error("system name {name} cannot be given here")]
    SystemName {
        /// The system name.
        name: String,
    },

    /// `RESTRICT` with dependents (`SQL0616`).
    #[error("{name} cannot be dropped with RESTRICT: {what} depend on it")]
    Restrict {
        /// The object.
        name: String,
        /// What depends on it.
        what: String,
    },

    /// A result column with no name where one is needed (`SQL0153`).
    #[error("a column list is needed: a result column has no name")]
    ColumnListRequired,

    /// The object is not valid where it was named (`SQL0079`, a declared
    /// temporary table outside `SESSION`/`QTEMP`).
    #[error("schema {schema} is not valid for {name}")]
    SchemaNotValid {
        /// The schema.
        schema: String,
        /// The object.
        name: String,
    },

    /// A row a view's check option refuses (`SQL0161`).
    #[error("the row does not satisfy the definition of view {view}")]
    CheckOption {
        /// The view.
        view: String,
    },

    /// A privilege the object does not have (`SQL0557`).
    #[error("privilege not valid for {name}")]
    PrivilegeNotValid {
        /// The object.
        name: String,
    },

    /// A privilege that cannot be granted on the object (`SQL7027`).
    #[error("the privileges cannot be granted on {name}")]
    CannotGrant {
        /// The object.
        name: String,
    },

    /// An error with IBM's own `SQLCODE` and `SQLSTATE` (the casting
    /// and data type codes: `SQL0420`, `SQL0180`, `SQL0404` ...).
    #[error("{what}")]
    Coded {
        /// The `SQLCODE`, negative.
        code: i32,
        /// The `SQLSTATE`.
        state: &'static str,
        /// What failed.
        what: String,
    },

    /// A constraint, identity or sequence refused the statement, with the
    /// SQLCODE and SQLSTATE IBM gives (`exec::cst`, `exec::seq`).
    #[error("{what}")]
    Integrity {
        /// The SQLCODE.
        sqlcode: i32,
        /// The SQLSTATE.
        sqlstate: &'static str,
        /// What happened.
        what: String,
    },

    /// A result longer than its type allows (`SQL0137`).
    #[error("the result is too long: {what}")]
    TooLong {
        /// Which.
        what: String,
    },

    /// An aggregate or OLAP specification where none may be (`SQL0120`).
    #[error("{what} is not allowed here")]
    Misplaced {
        /// Which.
        what: String,
    },

    /// `ORDER BY n` past the select list (`SQL0125`).
    #[error("ORDER BY column number {n} is not in the select list")]
    OrderByNumber {
        /// The number.
        n: String,
    },

    /// A keyword where none is expected (`SQL0199`).
    #[error("keyword {word} not expected at line {line} column {col}")]
    Keyword {
        /// The keyword.
        word: String,
        /// Line, from 1.
        line: u32,
        /// Column, from 1.
        col: u32,
    },

    /// A comparison other than = or <> between rows (`SQL0115`).
    #[error("comparison {op} is not valid between rows of values")]
    RowComparison {
        /// The operator.
        op: String,
    },

    /// Date, time or timestamp arithmetic that is not valid (`SQL0182`).
    #[error("date, time or timestamp expression not valid: {what}")]
    DateTimeExpr {
        /// Which.
        what: String,
    },

    /// A labeled duration where it cannot be (`SQL0187`).
    #[error("labeled duration not valid: {what}")]
    Duration {
        /// Which.
        what: String,
    },

    /// A recursive common table expression of a form Db2 for i does not
    /// allow: `UNION` without `ALL`, an ordering or limit (`SQL0342`), no
    /// column list (`SQL0343`), no initial rows (`SQL0346`).
    #[error("recursive common table expression {name}: {what}")]
    Recursion {
        /// The expression.
        name: String,
        /// What is wrong.
        what: String,
        /// The SQLCODE.
        code: i32,
    },

    /// The database failed in a way SQL has no code for.
    #[error("database error: {what}")]
    Database {
        /// Which.
        what: String,
        /// The CPF message, when there is one.
        msgid: Option<String>,
    },

    /// A condition `SIGNAL` raised, with the SQLSTATE the statement gave
    /// (`SQL0438`), or a procedure's error passed to its caller.
    #[error("{what}")]
    Signalled {
        /// The SQLCODE.
        code: i32,
        /// The SQLSTATE.
        state: String,
        /// The message text.
        what: String,
    },
}

/// `INSERTING`, `UPDATING` or `DELETING` read as a column: a trigger's
/// predicate outside a trigger, SQL0109 as pub400 gives it.
fn event_predicate(name: &str) -> bool {
    ["INSERTING", "UPDATING", "DELETING"]
        .iter()
        .any(|p| name.eq_ignore_ascii_case(p))
}

impl SqlError {
    /// The `SQLCODE`.
    #[must_use]
    pub fn sqlcode(&self) -> i32 {
        match self {
            Self::Syntax { .. } | Self::ThreePartName { .. } => -104,
            Self::Unsupported { .. } => -84,
            Self::NameTooLong { .. } => -107,
            Self::Literal { .. } | Self::Conversion { .. } => -302,
            Self::ObjectNotFound { .. } => -204,
            Self::ColumnNotFound { name } if event_predicate(name) => -109,
            Self::ColumnNotFound { .. } => -206,
            Self::AmbiguousColumn { .. } => -203,
            Self::TypeMismatch { .. } => -401,
            Self::NullNotAllowed { .. } => -407,
            Self::IdentityValue { .. } => -798,
            Self::DuplicateKey { .. } => -803,
            Self::DuplicateRows { .. } => -603,
            Self::Locked { .. } => -913,
            Self::NotJournaled { .. } => -7008,
            Self::TooManyRows => -811,
            Self::CursorState { .. } => -501,
            Self::Overflow { .. } | Self::DivideByZero => -802,
            Self::ValueCount { .. } => -117,
            Self::NotAuthorized { .. } => -551,
            Self::Cancelled => -952,
            Self::TooComplex => -101,
            Self::ResourceLimit { .. } => -904,
            Self::UnitOfWork { .. } => -428,
            Self::Exists { .. } => -601,
            Self::SystemName { .. } => -7029,
            Self::Restrict { .. } => -616,
            Self::ColumnListRequired => -153,
            Self::SchemaNotValid { .. } => -79,
            Self::CheckOption { .. } => -161,
            Self::PrivilegeNotValid { .. } => -557,
            Self::CannotGrant { .. } => -7027,
            Self::Integrity { sqlcode, .. } => *sqlcode,
            Self::TooLong { .. } => -137,
            Self::Misplaced { .. } => -120,
            Self::OrderByNumber { .. } => -125,
            Self::Keyword { .. } => -199,
            Self::RowComparison { .. } => -115,
            Self::DateTimeExpr { .. } => -182,
            Self::Duration { .. } => -187,
            Self::Database { .. } => -901,
            Self::Coded { code, .. }
            | Self::Recursion { code, .. }
            | Self::Signalled { code, .. } => *code,
        }
    }

    /// The `SQLSTATE`.
    #[must_use]
    pub fn sqlstate(&self) -> &str {
        match self {
            Self::Syntax { .. }
            | Self::ThreePartName { .. }
            | Self::Keyword { .. }
            | Self::RowComparison { .. } => "42601",
            Self::Unsupported { .. } => "42612",
            Self::NameTooLong { .. } => "42622",
            Self::Literal { .. } | Self::Conversion { .. } => "22018",
            Self::ObjectNotFound { .. } => "42704",
            Self::ColumnNotFound { name } if event_predicate(name) => "42601",
            Self::ColumnNotFound { .. } => "42703",
            Self::AmbiguousColumn { .. } => "42702",
            Self::TypeMismatch { .. } => "42818",
            Self::Overflow { .. } => "22003",
            Self::DivideByZero => "22012",
            Self::NullNotAllowed { .. } => "23502",
            Self::IdentityValue { .. } => "428C9",
            Self::DuplicateKey { .. } => "23505",
            Self::DuplicateRows { .. } => "23515",
            Self::Locked { .. } => "57033",
            Self::NotJournaled { .. } => "55019",
            Self::TooManyRows => "21000",
            Self::CursorState { .. } => "24501",
            Self::ValueCount { .. } => "42802",
            Self::NotAuthorized { .. } => "42501",
            Self::Cancelled => "57014",
            Self::TooComplex => "54001",
            Self::ResourceLimit { .. } => "57011",
            Self::UnitOfWork { .. } => "25001",
            Self::Exists { .. } => "42710",
            Self::SystemName { .. } => "428B8",
            Self::Restrict { .. } => "42893",
            Self::ColumnListRequired | Self::Recursion { code: -343, .. } => "42908",
            Self::SchemaNotValid { .. } => "58020",
            Self::CheckOption { .. } => "44000",
            Self::PrivilegeNotValid { .. } => "42852",
            Self::CannotGrant { .. } => "42984",
            Self::Integrity { sqlstate, .. } => sqlstate,
            Self::TooLong { .. } => "54006",
            Self::Misplaced { .. } => "42903",
            Self::OrderByNumber { .. } => "42805",
            Self::DateTimeExpr { .. } | Self::Duration { .. } => "42816",
            Self::Recursion { code: -346, .. } => "42836",
            Self::Recursion { .. } => "42925",
            Self::Database { .. } => "58004",
            Self::Coded { state, .. } => state,
            Self::Signalled { state, .. } => state,
        }
    }

    /// The message ID: `SQL` plus the code's four digits, `SQ` plus
    /// five (`SQ20365`).
    #[must_use]
    pub fn msgid(&self) -> String {
        let n = self.sqlcode().unsigned_abs();
        if n > 9999 {
            format!("SQ{n:05}")
        } else {
            format!("SQL{n:04}")
        }
    }
}
