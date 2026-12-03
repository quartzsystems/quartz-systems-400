// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A procedure's result sets read by its caller's own statements:
//! `ASSOCIATE LOCATORS`, `ALLOCATE CURSOR` and `DESCRIBE PROCEDURE`. A
//! `CALL` leaves its sets in the caller's scope as cursors `RS#1` on
//! (`Session::called`); each set gets a locator here. The job keeps the
//! last call of each procedure, whichever scope made it: on the primary
//! a procedure may associate the sets of a call another made
//! (`tools/conformance/sql/cases/sqlpl/RSLOC`). A locator is the
//! procedure's number in the session plus the set's index times 65536,
//! so calling the same procedure again gives the same locators, as the
//! oracle does (`tools/conformance/rpg/b11sql/SQL076`). `ALLOCATE` gives
//! the set's cursor the program's name in the program's scope; another
//! procedure's call moves the sets not allocated out of the `RS#n` names
//! a requester reads.

use std::collections::HashMap;

use super::Scope;
use crate::sqlca::Sqlca;
use crate::value::Value;

/// One result set of a call.
#[derive(Clone, Debug)]
pub(super) struct Set {
    /// Its locator.
    pub locator: i64,
    /// The scope its cursor is in.
    pub scope: String,
    /// Its cursor there (`RS#n`, a hidden name, or the program's cursor
    /// once allocated).
    pub key: String,
    /// The procedure's own cursor.
    pub cursor: String,
    /// Whether `ALLOCATE` gave it a cursor.
    pub allocated: bool,
}

/// The result sets the last call of one procedure left.
#[derive(Clone, Debug)]
pub(super) struct Call {
    /// The procedure, `schema.name`.
    pub routine: String,
    /// Its sets in order.
    pub sets: Vec<Set>,
}

/// An SQLCA with a code and state of its own.
fn code(sqlcode: i32, state: &str, what: &str) -> Sqlca {
    Sqlca {
        sqlcode,
        sqlstate: state.into(),
        sqlerrmc: what.into(),
        ..Sqlca::default()
    }
}

/// A hidden cursor name for a set no longer under `RS#n`.
fn hidden(locator: i64) -> String {
    format!("*RS{locator}")
}

/// The locator of set `index` (from 0) of the procedure numbered `base`.
#[must_use]
pub(super) fn locator(base: i64, index: usize) -> i64 {
    base + (i64::try_from(index).unwrap_or(0) << 16)
}

/// Whether `routine` (`schema.name`) is the procedure named `name` as
/// a statement gives it: `name`, `schema.name` or `schema/name`.
#[must_use]
pub fn same_procedure(routine: &str, name: &str) -> bool {
    let norm = |s: &str| s.trim().trim_matches('"').to_ascii_uppercase();
    let (rs, rn) = routine.rsplit_once(['.', '/']).unwrap_or(("", routine));
    let (s, n) = name
        .rsplit_once(['.', '/'])
        .map_or((None, name), |(s, n)| (Some(s), n));
    norm(rn) == norm(n) && s.is_none_or(|s| norm(s) == norm(rs))
}

/// A call returned into `scope`: the same procedure's earlier sets that
/// were not allocated close, the other procedures' sets in that scope
/// leave the `RS#n` names, and `new` (the `RS#n` cursors just placed, in
/// order: name and the procedure's cursor) take locators from `base`.
pub(super) fn returned(
    calls: &mut Vec<Call>,
    scopes: &mut HashMap<String, Scope>,
    scope: &str,
    routine: &str,
    new: &[(String, String)],
    base: i64,
) {
    let mut kept = Vec::new();
    for mut c in std::mem::take(calls) {
        if c.routine == routine {
            for s in c.sets.iter().filter(|s| !s.allocated) {
                // The new sets take the `RS#n` names of this scope.
                if (s.scope != scope || !s.key.starts_with("RS#"))
                    && let Some(sc) = scopes.get_mut(&s.scope)
                {
                    sc.cursors.remove(&s.key);
                }
            }
            continue;
        }
        if let Some(sc) = scopes.get_mut(scope) {
            for s in &mut c.sets {
                if !s.allocated
                    && s.scope == scope
                    && s.key.starts_with("RS#")
                    && let Some(k) = sc.cursors.remove(&s.key)
                {
                    s.key = hidden(s.locator);
                    sc.cursors.insert(s.key.clone(), k);
                }
            }
        }
        kept.push(c);
    }
    *calls = kept;
    if new.is_empty() {
        return;
    }
    let sets = new
        .iter()
        .enumerate()
        .map(|(i, (key, cursor))| Set {
            locator: locator(base, i),
            scope: scope.to_string(),
            key: key.clone(),
            cursor: cursor.clone(),
            allocated: false,
        })
        .collect();
    calls.push(Call {
        routine: routine.to_string(),
        sets,
    });
}

/// The last call of a procedure: the one `resolved` (`schema.name`)
/// names when the name resolved to a procedure, else any whose name is
/// `name` as written.
pub(super) fn find<'a>(calls: &'a [Call], resolved: Option<&str>, name: &str) -> Option<&'a Call> {
    calls.iter().rev().find(|c| match resolved {
        Some(r) => c.routine.eq_ignore_ascii_case(r),
        None => same_procedure(&c.routine, name),
    })
}

/// `ASSOCIATE LOCATORS` of a call: `count` locators of its sets, in
/// order, 0 for each past its last; `SQL0494` when it returned more sets
/// than locators are given, `SQL0387` when fewer (SQLWARN0 stays blank,
/// as on the oracle).
pub(super) fn associate(c: &Call, count: usize) -> (Sqlca, Vec<Value>) {
    let row = (0..count)
        .map(|i| Value::int(c.sets.get(i).map_or(0, |s| s.locator)))
        .collect();
    let n = c.sets.len();
    let what = format!("{n} result sets, {count} locators");
    let ca = match n.cmp(&count) {
        std::cmp::Ordering::Greater => code(494, "01614", &what),
        std::cmp::Ordering::Less => code(387, "02001", &what),
        std::cmp::Ordering::Equal => Sqlca::default(),
    };
    (ca, row)
}

/// `ALLOCATE name CURSOR FOR RESULT SET locator` in `scope`: the set's
/// cursor takes the name there. `SQL0423` for a locator of no set (or
/// one whose cursor is gone), `SQL0499` for a set whose allocated cursor
/// is still open, `SQL0502` for a name already open. A set whose cursor
/// was closed may be allocated again, as the oracle allows; the cursor
/// stays closed.
pub(super) fn allocate(
    calls: &mut [Call],
    scopes: &mut HashMap<String, Scope>,
    scope: &str,
    name: &str,
    locator: i64,
) -> Sqlca {
    let bad = || code(-423, "0F001", &locator.to_string());
    let Some(set) = calls
        .iter_mut()
        .flat_map(|c| c.sets.iter_mut())
        .find(|s| s.locator == locator && locator != 0)
    else {
        return bad();
    };
    let open = |scopes: &HashMap<String, Scope>, sc: &str, k: &str| {
        scopes
            .get(sc)
            .and_then(|s| s.cursors.get(k))
            .is_some_and(|c| c.open)
    };
    if set.allocated && open(scopes, &set.scope, &set.key) {
        return code(-499, "24516", name);
    }
    if open(scopes, scope, name) {
        return code(-502, "24502", name);
    }
    let k = scopes
        .get_mut(&set.scope)
        .and_then(|s| s.cursors.remove(&set.key));
    match k {
        Some(k) => {
            scopes
                .entry(scope.to_string())
                .or_default()
                .cursors
                .insert(name.to_string(), k);
        }
        None if set.allocated => {}
        None => return bad(),
    }
    set.scope = scope.to_string();
    set.key = name.to_string();
    set.allocated = true;
    Sqlca::default()
}

/// `DESCRIBE PROCEDURE` of a call: one row per set: its locator, the
/// procedure's cursor and the rows it holds.
pub(super) fn describe(c: &Call, scopes: &HashMap<String, Scope>) -> Vec<Vec<Value>> {
    c.sets
        .iter()
        .map(|s| {
            let n = scopes
                .get(&s.scope)
                .and_then(|sc| sc.cursors.get(&s.key))
                .map_or(0, |k| k.rows.len().saturating_sub(k.pos));
            vec![
                Value::int(s.locator),
                Value::Str(s.cursor.clone()),
                Value::int(i64::try_from(n).unwrap_or(i64::MAX)),
            ]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn procedures_match_as_written() {
        assert!(same_procedure("QSTEST.RS76P", "RS76P"));
        assert!(same_procedure("QSTEST.RS76P", "qstest.rs76p"));
        assert!(same_procedure("QSTEST.RS76P", "QSTEST/RS76P"));
        assert!(!same_procedure("QSTEST.RS76P", "QGPL.RS76P"));
        assert!(!same_procedure("QSTEST.RS76P", "RS77P"));
    }

    #[test]
    fn locators_step_by_set() {
        assert_eq!(locator(1, 1) - locator(1, 0), 65536);
    }
}
