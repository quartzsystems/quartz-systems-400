// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The system time a change stamps a row begin with: local time to the
//! picosecond, never the same twice in a process (a time already given
//! moves on by one picosecond), so a history row's period has length.

use std::sync::Mutex;

use crate::record::datetime::{Date, Time};

/// A point in system time: Unix seconds of local time and the
/// picoseconds past them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct SysTime {
    /// Seconds.
    pub secs: u64,
    /// Picoseconds past them, below 10^12.
    pub picos: u64,
}

/// `9999-12-30-00.00.00.000000000000`: the row end of a current row.
pub const END_OF_TIME: &str = "9999-12-30-00.00.00.000000000000";

const PICOS: u64 = 1_000_000_000_000;

impl SysTime {
    /// As a `TIMESTAMP(12)` field holds it: `yyyy-mm-dd-hh.mm.ss.f{12}`.
    #[must_use]
    pub fn text(self) -> String {
        let d = Date::from_unix(self.secs);
        let t = Time::from_unix(self.secs);
        format!(
            "{:04}-{:02}-{:02}-{:02}.{:02}.{:02}.{:012}",
            d.year, d.month, d.day, t.hour, t.minute, t.second, self.picos
        )
    }

    /// The time one picosecond on.
    #[must_use]
    pub fn next(self) -> Self {
        if self.picos + 1 >= PICOS {
            Self {
                secs: self.secs + 1,
                picos: 0,
            }
        } else {
            Self {
                picos: self.picos + 1,
                ..self
            }
        }
    }
}

/// The process's local offset from UTC in seconds at a Unix time.
static OFFSET: std::sync::OnceLock<fn(u64) -> i64> = std::sync::OnceLock::new();

/// Make `f` the local offset system times follow (once per process).
pub fn set_local_offset(f: fn(u64) -> i64) {
    let _ = OFFSET.set(f);
}

/// The last time given.
static LAST: Mutex<SysTime> = Mutex::new(SysTime { secs: 0, picos: 0 });

/// A new system time: `fixed` local seconds (a fixed clock), else the
/// clock's; later than any given before.
#[must_use]
pub fn now(fixed: Option<u64>) -> SysTime {
    let t = if let Some(secs) = fixed {
        SysTime { secs, picos: 0 }
    } else {
        let d = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let off = OFFSET.get().map_or(0, |f| f(d.as_secs()));
        SysTime {
            secs: d.as_secs().saturating_add_signed(off),
            picos: u64::from(d.subsec_nanos()) * 1000,
        }
    };
    let mut last = LAST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let t = if t <= *last { last.next() } else { t };
    *last = t;
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_move_on() {
        let a = now(Some(86_400));
        let b = now(Some(86_400));
        assert!(b > a);
        assert_eq!(
            SysTime {
                secs: 86_400,
                picos: 5
            }
            .text(),
            "1970-01-02-00.00.00.000000000005"
        );
        assert_eq!(
            SysTime {
                secs: 0,
                picos: PICOS - 1
            }
            .next(),
            SysTime { secs: 1, picos: 0 }
        );
    }
}
