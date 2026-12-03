// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Row and column access control: `CREATE`, `ALTER` and `DROP`
//! `PERMISSION` and `MASK`.

use super::expr::Expr;
use super::{Ident, ObjectName};

/// A permission or mask statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControlStmt {
    /// `CREATE [OR REPLACE] PERMISSION | MASK`.
    Create(Box<CreateControl>),
    /// `ALTER PERMISSION | MASK name ENABLE | DISABLE | REGENERATE`.
    Alter {
        /// A mask (else a permission).
        mask: bool,
        /// Its name.
        name: ObjectName,
        /// `Some(true)` `ENABLE`, `Some(false)` `DISABLE`, `None`
        /// `REGENERATE`.
        enable: Option<bool>,
    },
    /// `DROP PERMISSION | MASK name`.
    Drop {
        /// A mask.
        mask: bool,
        /// Its name.
        name: ObjectName,
    },
}

/// `CREATE PERMISSION name ON t [[AS] c] FOR ROWS WHERE cond ENFORCED FOR
/// ALL ACCESS [ENABLE | DISABLE]` or `CREATE MASK name ON t [[AS] c] FOR
/// COLUMN col RETURN case [ENABLE | DISABLE]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateControl {
    /// `OR REPLACE`.
    pub replace: bool,
    /// Its name.
    pub name: ObjectName,
    /// The table.
    pub table: ObjectName,
    /// The table's correlation name.
    pub correlation: Option<Ident>,
    /// A mask's column; `None` for a permission.
    pub column: Option<Ident>,
    /// The search condition or the `CASE` expression.
    pub rule: Expr,
    /// The rule as written.
    pub rule_text: String,
    /// `ENABLE` (else `DISABLE`, the default).
    pub enable: bool,
}
