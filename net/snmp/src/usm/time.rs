// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Timeliness (RFC 3414 §3.2 step 7): the authoritative engine's window
//! and a non-authoritative engine's notion of each remote engine's
//! clock.

use std::collections::HashMap;
use std::time::Instant;

use super::params::MAX_BOOTS;

/// The window either side of the authoritative engine's time, seconds.
pub const TIME_WINDOW: u32 = 150;

/// An engine's ID, boots and time as a message carries them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EngineState {
    /// `snmpEngineID`.
    pub id: Vec<u8>,
    /// `snmpEngineBoots`.
    pub boots: u32,
    /// `snmpEngineTime`, seconds since the last boot.
    pub time: u32,
}

/// Whether a message's boots and time are in the local (authoritative)
/// engine's window (step 7a).
#[must_use]
pub fn in_local_window(local: &EngineState, boots: u32, time: u32) -> bool {
    local.boots < MAX_BOOTS && boots == local.boots && local.time.abs_diff(time) <= TIME_WINDOW
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    boots: u32,
    time: u32,
    latest: u32,
    at: Instant,
}

impl Entry {
    fn time_at(&self, now: Instant) -> u32 {
        let secs = now.saturating_duration_since(self.at).as_secs();
        u32::try_from(u64::from(self.time) + secs)
            .unwrap_or(MAX_BOOTS)
            .min(MAX_BOOTS)
    }
}

/// What a manager (or trap receiver) knows of remote engines' clocks.
#[derive(Clone, Debug, Default)]
pub struct TimeCache {
    entries: HashMap<Vec<u8>, Entry>,
}

impl TimeCache {
    /// An empty cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The engine's boots and its time now, as estimated.
    #[must_use]
    pub fn get(&self, id: &[u8]) -> Option<(u32, u32)> {
        self.get_at(id, Instant::now())
    }

    fn get_at(&self, id: &[u8], now: Instant) -> Option<(u32, u32)> {
        self.entries.get(id).map(|e| (e.boots, e.time_at(now)))
    }

    /// Takes the engine's boots and time as they are now (discovery, or
    /// a Report after `notInTimeWindow`).
    pub fn set(&mut self, id: &[u8], boots: u32, time: u32) {
        self.set_at(id, boots, time, Instant::now());
    }

    fn set_at(&mut self, id: &[u8], boots: u32, time: u32, now: Instant) {
        self.entries.insert(
            id.to_vec(),
            Entry {
                boots,
                time,
                latest: time,
                at: now,
            },
        );
    }

    /// Forgets an engine.
    pub fn forget(&mut self, id: &[u8]) {
        self.entries.remove(id);
    }

    /// Step 7b for an authenticated message: moves the cache forward
    /// when the message is newer, then says whether it is in the window.
    pub fn check(&mut self, id: &[u8], boots: u32, time: u32) -> bool {
        self.check_at(id, boots, time, Instant::now())
    }

    pub(crate) fn check_at(&mut self, id: &[u8], boots: u32, time: u32, now: Instant) -> bool {
        let Some(e) = self.entries.get(id).copied() else {
            self.set_at(id, boots, time, now);
            return true;
        };
        if boots > e.boots || (boots == e.boots && time > e.latest) {
            self.set_at(id, boots, time, now);
        }
        let (cb, ct) = self.get_at(id, now).unwrap_or((boots, time));
        !(cb == MAX_BOOTS || boots < cb || (boots == cb && time.saturating_add(TIME_WINDOW) < ct))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn local_window() {
        let l = EngineState {
            id: vec![1; 5],
            boots: 3,
            time: 1000,
        };
        assert!(in_local_window(&l, 3, 1150));
        assert!(in_local_window(&l, 3, 850));
        assert!(!in_local_window(&l, 3, 1151));
        assert!(!in_local_window(&l, 3, 849));
        assert!(!in_local_window(&l, 2, 1000));
        let stuck = EngineState {
            boots: MAX_BOOTS,
            ..l
        };
        assert!(!in_local_window(&stuck, MAX_BOOTS, 1000));
    }

    #[test]
    fn remote_clock_moves_forward_only() {
        let mut c = TimeCache::new();
        let t0 = Instant::now();
        let id = b"remote";
        assert!(c.check_at(id, 5, 100, t0));
        // 200 seconds on, the engine is estimated at 300.
        let t1 = t0 + Duration::from_secs(200);
        assert_eq!(c.get_at(id, t1), Some((5, 300)));
        // A later time is taken as the engine's now.
        assert!(c.check_at(id, 5, 400, t1));
        assert!(!c.check_at(id, 5, 249, t1));
        assert!(c.check_at(id, 5, 250, t1));
        assert!(!c.check_at(id, 4, 300, t1));
        // A newer boot is taken.
        assert!(c.check_at(id, 6, 1, t1));
        assert_eq!(c.get_at(id, t1), Some((6, 1)));
    }
}
