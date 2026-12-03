// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A path's changes to a table with system-time columns: the row begin,
//! row end and transaction start ID values put in each record written,
//! and for a versioned table the history rows of each update and delete,
//! written to the history file in the same commit cycle (`temporal`).

use std::sync::Arc;

use store::txn::Txn;

use super::Odp;
use crate::error::{DbError, Result};
use crate::file::FileDesc;
use crate::format::FormatDef;
use crate::member::Member;
use crate::temporal::{self, SysTime, Temporal, clock};

/// What a change to a member with system-time columns needs from it.
pub(super) struct Stamp {
    t: Arc<Temporal>,
    file: FileDesc,
    fmt: FormatDef,
    jrn: crate::journal::JrnCtx,
    /// The change's system time.
    pub now: SysTime,
}

/// Whether the change keeps history (versioning is on).
pub(super) fn versioned(s: &Stamp) -> bool {
    s.t.history.is_some()
}

impl Odp {
    /// Make system times start from `secs` local seconds (a fixed clock);
    /// `None` for the system clock.
    pub fn set_clock(&mut self, secs: Option<u64>) {
        self.clock = secs;
    }

    /// The system time of a change: the commit cycle's (its first
    /// change's), else a time of its own.
    fn system_time(&self) -> SysTime {
        let fixed = self.clock;
        match &self.cmt {
            Some(c) => c.borrow_mut().system_time(|| clock::now(fixed)),
            None => clock::now(fixed),
        }
    }

    /// A change to `m` begins: its system time, when `m` has system-time
    /// columns. An update or delete of a versioned table needs it and
    /// its history file journaled (the history file named first, as the
    /// pub400 names it).
    pub(super) fn stamp_for(
        &self,
        txn: &mut Txn<'_>,
        m: &Member,
        keeps_history: bool,
    ) -> Result<Option<Stamp>> {
        let Some(t) = &m.temporal else {
            return Ok(None);
        };
        if keeps_history && let Some(h) = t.history {
            let hd = temporal::history_desc(txn, &m.file, h)?;
            for d in [&hd, &m.file] {
                if !temporal::journaled(d) {
                    return Err(DbError::VersioningNeedsJournal {
                        file: d.name().to_string(),
                    });
                }
            }
        }
        Ok(Some(Stamp {
            t: t.clone(),
            file: m.file.clone(),
            fmt: m.format().clone(),
            jrn: m.jrn,
            now: self.system_time(),
        }))
    }

    /// The record as written: its system-time columns stamped.
    pub(super) fn stamped(s: &Stamp, data: &[u8], nulls: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
        let (mut d, mut n) = (data.to_vec(), nulls.to_vec());
        s.t.stamp(&s.fmt, &mut d, &mut n, s.now)?;
        Ok((d, n))
    }

    /// The history rows an update (`delete` false) or delete of `old`
    /// keeps, checked before the change: none for a row this commit
    /// cycle already wrote (its row begin is the cycle's time), and a
    /// row begun after this cycle's time is a conflict.
    pub(super) fn history_rows(
        s: &Stamp,
        old: (&[u8], &[u8]),
        delete: bool,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>> {
        if s.t.history.is_none() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        let now = s.now.text();
        let began = s.t.begin_of(&s.fmt, old.0).unwrap_or_default();
        let now = &now[..began.len().min(now.len())];
        if began.as_str() > now {
            return Err(DbError::SystemTimeConflict {
                file: s.file.name().to_string(),
            });
        }
        if began != now {
            out.push(temporal::history_row(&s.t, &s.fmt, old, None, s.now)?);
            if delete && s.t.extra_row {
                out.push(temporal::history_row(
                    &s.t,
                    &s.fmt,
                    old,
                    Some(s.now),
                    s.now,
                )?);
            }
        }
        Ok(out)
    }

    /// Write history rows to the history file under the path's commit
    /// cycle; each new record held as the path's own are.
    pub(super) fn write_history(
        &mut self,
        txn: &mut Txn<'_>,
        s: &Stamp,
        rows: &[(Vec<u8>, Vec<u8>)],
    ) -> Result<()> {
        let Some(h) = s.t.history else {
            return Ok(());
        };
        if rows.is_empty() {
            return Ok(());
        }
        let mut hm = temporal::open_history(txn, &s.file, h, s.jrn)?;
        let hf = hm.format();
        if hf.format.record_len != s.fmt.format.record_len || hf.null_map_len != s.fmt.null_map_len
        {
            return Err(DbError::Definition {
                what: format!("history file {h} does not hold {}'s records", s.file.name()),
            });
        }
        self.begin_change_on(txn, &mut hm)?;
        for (rec, nulls) in rows {
            let rrn = hm.write_new(txn, rec, nulls)?;
            self.hold_new(hm.id(), rrn);
        }
        Ok(())
    }
}
