// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The runs: each tool runs on a thread of its own while its user's
//! page (or client) asks how far it has got. A run is stopped when its
//! user cancels it or when it reaches [`crate::check::LIMITS`]'s time
//! limit; a user has at most a few going at once and starts at most so
//! many a minute. Ended runs are kept a while for their pages, then
//! forgotten.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::check::{self, LIMITS};
use crate::model::{Fact, Hop, Line, Refusal, Run, State, Tool, Why};
use crate::msg;

/// How long an ended run stays.
const KEEP: Duration = Duration::from_secs(600);
/// Most runs a user keeps, ended ones first to go.
const KEEP_PER_USER: usize = 20;

/// What runs the tools.
pub trait Engines: Send + Sync {
    /// Run `tool`, telling `out` what it produces as it goes; `Err` with
    /// the escape message it ended with. A run looks at
    /// [`Sink::stopped`] between steps and returns when it is.
    fn run(&self, tool: &Tool, out: &Sink) -> Result<(), Line>;
}

/// Starts within a window, by key: the rate limit.
#[derive(Debug)]
pub struct RateLimit {
    window: Duration,
    max: usize,
    seen: HashMap<String, VecDeque<Instant>>,
}

impl RateLimit {
    /// At most `max` in each `window`.
    pub fn new(max: usize, window: Duration) -> Self {
        Self {
            window,
            max,
            seen: HashMap::new(),
        }
    }

    /// Count one for `key` at `now`, unless it is over the limit.
    pub fn admit(&mut self, key: &str, now: Instant) -> bool {
        let window = self.window;
        self.seen
            .retain(|_, q| q.back().is_some_and(|t| now.duration_since(*t) < window));
        let q = self.seen.entry(key.to_string()).or_default();
        while q.front().is_some_and(|t| now.duration_since(*t) >= window) {
            q.pop_front();
        }
        if q.len() >= self.max {
            return false;
        }
        q.push_back(now);
        true
    }
}

/// The rate limit's refusal.
pub fn too_fast(max: usize) -> Refusal {
    let n = max.to_string();
    Refusal::new(
        Why::Busy,
        msg::TOO_FAST,
        &[&n],
        format!(
            "Too many diagnostics were started; at most {n} may start in a minute. Wait and try again."
        ),
    )
}

struct Entry {
    run: Run,
    begun: Instant,
    ended: Option<Instant>,
    cancel: Arc<AtomicBool>,
    deadline: Instant,
}

impl Entry {
    /// Stop it at its time limit when that has passed.
    fn expire(&mut self, now: Instant) {
        if self.run.state == State::Running && now >= self.deadline {
            self.cancel.store(true, Ordering::SeqCst);
            self.end(State::TimedOut, now);
            let (id, secs) = (self.run.id.to_string(), LIMITS.run_secs.to_string());
            self.run.lines.push(Line::new(
                msg::TIMED_OUT,
                format!("Diagnostic {id} stopped at its limit of {secs} seconds."),
            ));
        }
    }

    fn end(&mut self, state: State, now: Instant) {
        self.run.state = state;
        self.ended = Some(now);
        self.run.elapsed_ms = millis(now.duration_since(self.begun));
    }

    fn snapshot(&self, now: Instant) -> Run {
        let mut r = self.run.clone();
        if r.state == State::Running {
            r.elapsed_ms = millis(now.duration_since(self.begun));
        }
        r
    }
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

#[derive(Default)]
struct Table {
    next: u32,
    runs: Vec<Entry>,
    starts: Option<RateLimit>,
}

fn lock(t: &Mutex<Table>) -> MutexGuard<'_, Table> {
    t.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Where a run puts what it produces.
#[derive(Clone)]
pub struct Sink {
    table: Arc<Mutex<Table>>,
    id: u32,
    cancel: Arc<AtomicBool>,
}

impl Sink {
    fn with(&self, f: impl FnOnce(&mut Run)) {
        let mut t = lock(&self.table);
        let now = Instant::now();
        if let Some(e) = t.runs.iter_mut().find(|e| e.run.id == self.id) {
            e.expire(now);
            if e.run.state == State::Running {
                f(&mut e.run);
            }
        }
    }

    /// A message.
    pub fn line(&self, l: Line) {
        self.with(|r| r.lines.push(l));
    }

    /// A trace route's hop.
    pub fn hop(&self, h: Hop) {
        self.with(|r| r.hops.push(h));
    }

    /// A line of a lookup's answer.
    pub fn text(&self, s: impl Into<String>) {
        let s = s.into();
        self.with(|r| r.text.push(s));
    }

    /// A result.
    pub fn fact(&self, label: &str, value: impl Into<String>) {
        let f = Fact {
            label: label.into(),
            value: value.into(),
        };
        self.with(|r| r.facts.push(f));
    }

    /// Whether the run is to stop: cancelled, or past its time limit.
    pub fn stopped(&self) -> bool {
        if self.cancel.load(Ordering::SeqCst) {
            return true;
        }
        let mut t = lock(&self.table);
        let now = Instant::now();
        if let Some(e) = t.runs.iter_mut().find(|e| e.run.id == self.id) {
            e.expire(now);
        }
        self.cancel.load(Ordering::SeqCst)
    }

    /// The flag [`Sink::stopped`] reads, for an engine that polls.
    pub fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
    }
}

/// The runs of a process.
#[derive(Clone)]
pub struct Jobs {
    table: Arc<Mutex<Table>>,
    engines: Arc<dyn Engines>,
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn not_found(id: u32) -> Refusal {
    let n = id.to_string();
    Refusal::new(
        Why::NotFound,
        msg::NO_RUN,
        &[&n],
        format!("Diagnostic {n} is not known; it may have ended some time ago."),
    )
}

impl Jobs {
    /// Runs over `engines`.
    pub fn new(engines: Arc<dyn Engines>) -> Self {
        Self {
            table: Arc::new(Mutex::new(Table::default())),
            engines,
        }
    }

    /// Start `tool` for `owner`: its number. The tool is checked again
    /// against the limits; a user with too many going, or who started
    /// too many this minute, is refused.
    pub fn start(&self, owner: &str, tool: &Tool) -> Result<u32, Refusal> {
        let tool = check::again(tool)?;
        let now = Instant::now();
        let mut t = lock(&self.table);
        t.runs.iter_mut().for_each(|e| e.expire(now));
        t.runs
            .retain(|e| e.ended.is_none_or(|x| now.duration_since(x) < KEEP));
        let going = t
            .runs
            .iter()
            .filter(|e| e.run.owner == owner && e.run.state == State::Running)
            .count();
        if going >= LIMITS.running {
            let n = LIMITS.running.to_string();
            return Err(Refusal::new(
                Why::Busy,
                msg::TOO_MANY,
                &[owner, &n],
                format!(
                    "User {owner} already has {n} diagnostics running. Wait for one to end, or cancel one."
                ),
            ));
        }
        let limit = t
            .starts
            .get_or_insert_with(|| RateLimit::new(LIMITS.per_minute, Duration::from_secs(60)));
        if !limit.admit(owner, now) {
            return Err(too_fast(LIMITS.per_minute));
        }
        // Forget the user's oldest ended runs beyond the number kept.
        let mine: Vec<u32> = t
            .runs
            .iter()
            .filter(|e| e.run.owner == owner && e.ended.is_some())
            .map(|e| e.run.id)
            .collect();
        if mine.len() >= KEEP_PER_USER {
            let drop = &mine[..=mine.len() - KEEP_PER_USER];
            t.runs.retain(|e| !drop.contains(&e.run.id));
        }
        t.next = t.next.wrapping_add(1).max(1);
        let id = t.next;
        let cancel = Arc::new(AtomicBool::new(false));
        t.runs.push(Entry {
            run: Run {
                id,
                owner: owner.to_string(),
                tool: Some(tool.clone()),
                state: State::Running,
                started: unix_now(),
                ..Run::default()
            },
            begun: now,
            ended: None,
            cancel: Arc::clone(&cancel),
            deadline: now + Duration::from_secs(LIMITS.run_secs),
        });
        drop(t);
        let sink = Sink {
            table: Arc::clone(&self.table),
            id,
            cancel,
        };
        let engines = Arc::clone(&self.engines);
        let table = Arc::clone(&self.table);
        let spawned = std::thread::Builder::new()
            .name(format!("netdiag-{id}"))
            .spawn(move || {
                let r = engines.run(&tool, &sink);
                let mut t = lock(&table);
                let now = Instant::now();
                if let Some(e) = t.runs.iter_mut().find(|e| e.run.id == id) {
                    e.expire(now);
                    if e.run.state == State::Running {
                        match r {
                            Ok(()) => e.end(State::Done, now),
                            Err(l) => {
                                e.run.lines.push(l);
                                e.end(State::Failed, now);
                            }
                        }
                    }
                }
            });
        if spawned.is_err() {
            let mut t = lock(&self.table);
            t.runs.retain(|e| e.run.id != id);
            return Err(Refusal::new(
                Why::Failed,
                "CPF9898",
                &["The diagnostic could not be started."],
                "The diagnostic could not be started.",
            ));
        }
        Ok(id)
    }

    /// Run `id` of `owner` as it stands.
    pub fn get(&self, owner: &str, id: u32) -> Result<Run, Refusal> {
        let now = Instant::now();
        let mut t = lock(&self.table);
        let e = t
            .runs
            .iter_mut()
            .find(|e| e.run.id == id && e.run.owner == owner)
            .ok_or_else(|| not_found(id))?;
        e.expire(now);
        Ok(e.snapshot(now))
    }

    /// Cancel run `id` of `owner`; an ended one stays as it ended.
    pub fn cancel(&self, owner: &str, id: u32) -> Result<Run, Refusal> {
        let now = Instant::now();
        let mut t = lock(&self.table);
        let e = t
            .runs
            .iter_mut()
            .find(|e| e.run.id == id && e.run.owner == owner)
            .ok_or_else(|| not_found(id))?;
        e.expire(now);
        if e.run.state == State::Running {
            e.cancel.store(true, Ordering::SeqCst);
            e.end(State::Cancelled, now);
            let n = id.to_string();
            e.run.lines.push(Line::new(
                msg::CANCELLED,
                format!("Diagnostic {n} was cancelled."),
            ));
        }
        Ok(e.snapshot(now))
    }

    /// `owner`'s runs, newest first.
    pub fn list(&self, owner: &str) -> Vec<Run> {
        let now = Instant::now();
        let mut t = lock(&self.table);
        let mut v: Vec<Run> = t
            .runs
            .iter_mut()
            .filter(|e| e.run.owner == owner)
            .map(|e| {
                e.expire(now);
                e.snapshot(now)
            })
            .collect();
        v.reverse();
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Ping;

    /// Two lines, then waits to be stopped when the host says so.
    struct Fake;

    impl Engines for Fake {
        fn run(&self, tool: &Tool, out: &Sink) -> Result<(), Line> {
            out.line(Line::new("TCP3204", "Checking."));
            if tool.subject() == "slow" {
                while !out.stopped() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                out.line(Line::new("TCP3206", "dropped after the stop"));
                return Ok(());
            }
            if tool.subject() == "bad" {
                return Err(Line::new("TCP3202", "No address."));
            }
            out.line(Line::new("TCP3210", "1 of 1."));
            Ok(())
        }
    }

    fn ping(host: &str) -> Tool {
        Tool::Ping(Ping {
            host: host.into(),
            ..Ping::default()
        })
    }

    fn wait(j: &Jobs, owner: &str, id: u32) -> Run {
        for _ in 0..400 {
            let r = j.get(owner, id).unwrap();
            if r.state.ended() {
                return r;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("run {id} did not end");
    }

    #[test]
    fn a_run_ends_with_its_lines() {
        let j = Jobs::new(Arc::new(Fake));
        let id = j.start("QSECOFR", &ping("router")).unwrap();
        let r = wait(&j, "QSECOFR", id);
        assert_eq!(r.state, State::Done);
        assert_eq!(r.lines.len(), 2);
        assert_eq!(j.get("QPGMR", id).unwrap_err().id, msg::NO_RUN);
    }

    #[test]
    fn an_escape_fails_it() {
        let j = Jobs::new(Arc::new(Fake));
        let id = j.start("U", &ping("bad")).unwrap();
        let r = wait(&j, "U", id);
        assert_eq!(r.state, State::Failed);
        assert_eq!(r.lines.last().unwrap().id, "TCP3202");
    }

    #[test]
    fn cancel_stops_it_and_later_lines_are_dropped() {
        let j = Jobs::new(Arc::new(Fake));
        let id = j.start("U", &ping("slow")).unwrap();
        let r = j.cancel("U", id).unwrap();
        assert_eq!(r.state, State::Cancelled);
        std::thread::sleep(Duration::from_millis(50));
        let r = j.get("U", id).unwrap();
        assert_eq!(r.lines.last().unwrap().id, msg::CANCELLED);
        assert!(r.lines.iter().all(|l| l.id != "TCP3206"));
    }

    #[test]
    fn two_at_once_then_busy() {
        let j = Jobs::new(Arc::new(Fake));
        let a = j.start("U", &ping("slow")).unwrap();
        let b = j.start("U", &ping("slow")).unwrap();
        assert_eq!(j.start("U", &ping("slow")).unwrap_err().id, msg::TOO_MANY);
        assert!(j.start("V", &ping("router")).is_ok());
        j.cancel("U", a).unwrap();
        j.cancel("U", b).unwrap();
    }

    #[test]
    fn the_rate_limit() {
        let mut r = RateLimit::new(2, Duration::from_secs(60));
        let t = Instant::now();
        assert!(r.admit("s", t));
        assert!(r.admit("s", t));
        assert!(!r.admit("s", t));
        assert!(r.admit("t", t));
        assert!(r.admit("s", t + Duration::from_secs(61)));
    }

    #[test]
    fn a_tool_past_the_limits_never_starts() {
        let j = Jobs::new(Arc::new(Fake));
        let t = Tool::Ping(Ping {
            host: "x".into(),
            packets: 500,
            ..Ping::default()
        });
        assert_eq!(j.start("U", &t).unwrap_err().id, "CPD0093");
    }
}
