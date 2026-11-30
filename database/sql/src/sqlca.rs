// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The SQL communication area every statement fills: the fields a
//! program's SQLCA shows, with IBM's codes and states.

use crate::error::SqlError;
use crate::exec::Outcome;

/// The SQLCA.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sqlca {
    /// `SQLCODE`: 0, +100 for no rows, negative for an error.
    pub sqlcode: i32,
    /// `SQLSTATE`.
    pub sqlstate: String,
    /// `SQLERRD`; `[2]` is the row count.
    pub sqlerrd: [i32; 6],
    /// `SQLWARN0` to `SQLWARNA`.
    pub sqlwarn: [char; 11],
    /// `SQLERRMC`: the message tokens, here the message text.
    pub sqlerrmc: String,
    /// `SQLERRP`: the product and module.
    pub sqlerrp: String,
    /// A failure's message values, `&1` first ([`crate::run::values`]);
    /// none when the error does not hold those its message declares.
    pub values: Option<Vec<String>>,
    /// Where the text stopped parsing: line and column from 1, the
    /// column in characters.
    pub position: Option<(u32, u32)>,
}

impl Default for Sqlca {
    fn default() -> Self {
        Self {
            sqlcode: 0,
            sqlstate: "00000".into(),
            sqlerrd: [0; 6],
            sqlwarn: [' '; 11],
            sqlerrmc: String::new(),
            sqlerrp: "QSQ400".into(),
            values: None,
            position: None,
        }
    }
}

impl Sqlca {
    /// Success with `rows` affected or returned.
    #[must_use]
    pub fn rows(rows: u64) -> Self {
        let mut c = Self::default();
        c.sqlerrd[2] = i32::try_from(rows).unwrap_or(i32::MAX);
        c
    }

    /// `+100`: no row qualified.
    #[must_use]
    pub fn no_data() -> Self {
        Self {
            sqlcode: 100,
            sqlstate: "02000".into(),
            ..Self::default()
        }
    }

    /// From an error.
    #[must_use]
    pub fn from_error(e: &SqlError) -> Self {
        let mut c = Self {
            sqlcode: e.sqlcode(),
            sqlstate: e.sqlstate().into(),
            sqlerrmc: e.to_string(),
            position: position(e),
            ..Self::default()
        };
        let values = crate::run::values(e);
        let declared = crate::analysis::texts()
            .get(&c.msgid())
            .map_or(0, |m| m.vars.len());
        if !values.is_empty() || declared == 0 {
            c.values = Some(values);
        }
        c
    }

    /// From an outcome: a change of no rows and an empty result set are
    /// `+100`.
    #[must_use]
    pub fn from_outcome(o: &Outcome) -> Self {
        match o {
            Outcome::Count(0) => Self::no_data(),
            Outcome::Count(n) => Self::rows(*n),
            Outcome::Rows(rs) if rs.rows.is_empty() => Self::no_data(),
            Outcome::Rows(rs) => Self::rows(rs.rows.len() as u64),
            Outcome::Done => Self::default(),
        }
    }

    /// Whether the statement failed.
    #[must_use]
    pub fn is_error(&self) -> bool {
        self.sqlcode < 0
    }

    /// The message ID: `SQL` plus the code's four digits; `SQL0000` for
    /// success.
    #[must_use]
    pub fn msgid(&self) -> String {
        let n = self.sqlcode.unsigned_abs();
        if n > 9999 {
            format!("SQ{n:05}")
        } else {
            format!("SQL{n:04}")
        }
    }

    /// One line as a listing shows it.
    #[must_use]
    pub fn line(&self) -> String {
        if self.sqlcode == 0 {
            return format!("SQLCODE 0  rows {}", self.sqlerrd[2]);
        }
        format!(
            "{} SQLCODE {} SQLSTATE {}{}",
            self.msgid(),
            self.sqlcode,
            self.sqlstate,
            if self.sqlerrmc.is_empty() {
                String::new()
            } else {
                format!("  {}", self.sqlerrmc)
            }
        )
    }
}

/// Where a syntax error stopped; none for an error not placed in the
/// text (line 0).
fn position(e: &SqlError) -> Option<(u32, u32)> {
    match e {
        SqlError::Syntax { line, col, .. } | SqlError::Keyword { line, col, .. }
            if *line > 0 && *col > 0 =>
        {
            Some((*line, *col))
        }
        _ => None,
    }
}

/// A warning a statement that succeeded leaves: a positive `SQLCODE`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// The `SQLCODE`, positive.
    pub sqlcode: i32,
    /// The `SQLSTATE`, class `01`.
    pub sqlstate: String,
    /// The message tokens, here the text.
    pub text: String,
}

impl Warning {
    /// `SQL7905`: a table made in a library that is not a schema is not
    /// journaled.
    #[must_use]
    pub fn not_journaled(table: &str, library: &str) -> Self {
        Self {
            sqlcode: 7905,
            sqlstate: "01567".into(),
            text: format!("table {table} in {library} was made but is not journaled"),
        }
    }

    /// `SQL0569`: a privilege the user did not have was not revoked.
    #[must_use]
    pub fn not_all_revoked(object: &str) -> Self {
        Self {
            sqlcode: 569,
            sqlstate: "01006".into(),
            text: format!("not every privilege named was revoked from {object}"),
        }
    }

    /// A warning with a code and state of its own (`SIGNAL`).
    #[must_use]
    pub fn coded(sqlcode: i32, sqlstate: &str, text: &str) -> Self {
        Self {
            sqlcode,
            sqlstate: sqlstate.into(),
            text: text.into(),
        }
    }

    /// The SQLCA of a statement that succeeded with this warning.
    #[must_use]
    pub fn apply(&self, mut ca: Sqlca) -> Sqlca {
        if ca.sqlcode == 0 || ca.sqlcode == 100 {
            ca.sqlcode = self.sqlcode;
            ca.sqlstate.clone_from(&self.sqlstate);
            ca.sqlerrmc.clone_from(&self.text);
            ca.sqlwarn[0] = 'W';
        }
        ca
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::embed::Reply;

    fn failed(text: &str) -> Sqlca {
        Sqlca::from_error(&crate::parse(text, crate::Naming::Sql).unwrap_err())
    }

    #[test]
    fn a_syntax_error_carries_its_place_and_values() {
        // Columns count characters: `é` is two bytes, one column.
        let ca = failed("SELECT A\r\n  FROM T WHERE 'é' = A )");
        assert_eq!(ca.sqlcode, -104);
        assert_eq!(ca.position, Some((2, 24)));
        assert_eq!(ca.values, Some(vec!["2".into(), "24".into(), ")".into()]));
        // A CR alone ends a line too.
        assert_eq!(failed("SELECT A\rFROM T )").position, Some((2, 8)));
        assert_eq!(failed("SELECT A -- c\rFROM T )").position, Some((2, 8)));
        // Both cross to another process.
        let r = Reply {
            sqlca: ca.clone(),
            ..Reply::default()
        };
        assert_eq!(Reply::from_wire(&r.to_wire()).sqlca, ca);
    }

    #[test]
    fn other_errors_have_no_place() {
        let ca = Sqlca::from_error(&SqlError::ColumnNotFound { name: "X".into() });
        assert_eq!(ca.position, None);
        assert_eq!(ca.values, Some(vec!["X".into()]));
        // SIGNAL's text is SQL0438's one value.
        let ca = Sqlca::from_error(&SqlError::Signalled {
            code: -438,
            state: "75001".into(),
            what: "no stock".into(),
        });
        assert_eq!(ca.values, Some(vec!["no stock".into()]));
    }
}
