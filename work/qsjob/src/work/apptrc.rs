// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A server job's side of `TRCTCPAPP`: whether its application is
//! traced (asked of the service at most every two seconds), and its
//! records sent over the link (`apptrc_on`, `apptrc_emit`). Records
//! made before the session's user is known wait until it is, so a
//! trace's `USER` sees them.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use stg::trace::AppRec;
use stg::{Client, Link};

/// `*FTP`'s number.
pub const FTP: u8 = 1;
/// `*TELNET`'s number.
pub const TELNET: u8 = 4;
/// `*NTP`'s number.
pub const NTP: u8 = 18;

/// How often the service is asked again.
const RECHECK: Duration = Duration::from_secs(2);
/// Records held for an unknown user at most.
const HELD: usize = 64;

/// The direction of a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// From the peer.
    In,
    /// To the peer.
    Out,
    /// Something the server did.
    Event,
}

/// One server's tracer.
pub struct Tracer {
    app: u8,
    job: String,
    user: Option<String>,
    remote: String,
    local: String,
    on: bool,
    asked: Option<Instant>,
    held: Vec<AppRec>,
}

fn now_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_micros()).unwrap_or(u64::MAX))
}

impl Tracer {
    /// For application `app` in job `number/user/name`.
    pub fn new(app: u8, job: &str) -> Self {
        Self {
            app,
            job: job.to_string(),
            user: None,
            remote: String::new(),
            local: String::new(),
            on: false,
            asked: None,
            held: Vec::new(),
        }
    }

    /// The connection's two ends.
    pub fn ends(&mut self, remote: &str, local: &str) {
        self.remote = remote.to_string();
        self.local = local.to_string();
    }

    /// The session's user is known (blank for none): held records go.
    pub fn user(&mut self, link: &mut Link, user: &str) {
        self.user = Some(user.trim().to_ascii_uppercase());
        let u = self.user.clone().unwrap_or_default();
        let mut held = std::mem::take(&mut self.held);
        for r in &mut held {
            r.user.clone_from(&u);
        }
        self.send(link, held);
    }

    /// Whether the application is traced now.
    pub fn on(&mut self, link: &mut Link) -> bool {
        let stale = self.asked.is_none_or(|t| t.elapsed() >= RECHECK);
        if stale {
            self.asked = Some(Instant::now());
            let app = self.app;
            self.on = link.with(|l| l.apptrc_on(app));
        }
        self.on
    }

    /// A record, when the application is traced.
    pub fn record(&mut self, link: &mut Link, dir: Dir, text: &str) {
        if !self.on(link) {
            return;
        }
        let r = AppRec {
            time: now_us(),
            job: self.job.clone(),
            user: self.user.clone().unwrap_or_default(),
            remote: self.remote.clone(),
            local: self.local.clone(),
            dir: match dir {
                Dir::In => 0,
                Dir::Out => 1,
                Dir::Event => 2,
            },
            text: text.trim_end_matches(['\r', '\n']).to_string(),
        };
        if self.user.is_none() {
            if self.held.len() < HELD {
                self.held.push(r);
            }
            return;
        }
        self.send(link, vec![r]);
    }

    /// The session ends: what is held goes without a user.
    pub fn finish(&mut self, link: &mut Link) {
        let held = std::mem::take(&mut self.held);
        self.send(link, held);
        self.user = None;
    }

    fn send(&mut self, link: &mut Link, recs: Vec<AppRec>) {
        if recs.is_empty() || !self.on {
            return;
        }
        let app = self.app;
        self.on = link.with(|l| l.apptrc_emit(app, recs));
    }
}
