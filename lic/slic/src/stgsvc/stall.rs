// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Stalls of the serve loop: a request that takes longer than
//! [`SLOW`] is logged with its name and time; one still running after
//! [`STUCK`] is logged from a watchdog thread with where the loop's
//! thread waits in the kernel and the page cache's dirty and writeback
//! sizes, so a stall shows its cause on the console log. A request marks
//! its steps ([`step`]): a stuck one is logged with the step it is in, a
//! slow one with the time of each.
//!
//! Nothing here ends a request: a slow one is waited for, however long
//! (`docs/STORAGE_SERVICE.md`, "Slow requests"). [`arm`] is the fault
//! point the tests use to make one slow.

use std::fmt::Write as _;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// A request this slow is logged when it ends.
const SLOW: Duration = Duration::from_secs(2);
/// A request still running this long is logged while it runs, again
/// each time as long again.
const STUCK: Duration = Duration::from_secs(5);

/// The request in progress.
static CURRENT: Mutex<Option<Current>> = Mutex::new(None);

/// A request in progress: its name, start and steps.
struct Current {
    label: String,
    at: Instant,
    /// The step it is in and since when; `None` before its first.
    step: Option<(&'static str, Instant)>,
    /// The steps it has finished, with their times.
    done: Vec<(&'static str, Duration)>,
}

impl Current {
    /// End the step it is in.
    fn close_step(&mut self) {
        if let Some((name, at)) = self.step.take() {
            self.done.push((name, at.elapsed()));
        }
    }
}

/// Steps kept for one request; a step past these is timed in the last.
const MAX_STEPS: usize = 32;
/// The loop's thread.
static TID: AtomicU64 = AtomicU64::new(0);

/// A `fmt::Write` that keeps the first `n` bytes and then stops the
/// formatting.
struct Cut(String, usize);

impl std::fmt::Write for Cut {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let room = self.1.saturating_sub(self.0.len());
        if s.len() <= room {
            self.0.push_str(s);
            return Ok(());
        }
        let mut end = room;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        self.0.push_str(&s[..end]);
        Err(std::fmt::Error)
    }
}

/// A request's name; an IFS request's operation or a command's name
/// with it.
fn label(req: &stg::Request) -> String {
    if let stg::Request::RunCmd { name, .. } | stg::Request::RunCmdCalling { name, .. } = req {
        return format!("{} {name}", req.name());
    }
    if let stg::Request::IfsReq { op } = req {
        let mut c = Cut(String::new(), 48);
        let _ = write!(c, "{op:?}");
        let s = c.0;
        let end = s.find([' ', '{', '(']).unwrap_or(s.len());
        return format!("IfsReq {}", &s[..end]);
    }
    req.name().to_string()
}

/// A request starts.
pub fn begin(req: &stg::Request) {
    let l = label(req);
    *CURRENT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Current {
        label: l.clone(),
        at: Instant::now(),
        step: None,
        done: Vec::new(),
    });
    // A command is armed by its request's name.
    let cmd = matches!(
        req,
        stg::Request::RunCmd { .. } | stg::Request::RunCmdCalling { .. }
    );
    hit(if cmd { req.name() } else { &l });
}

/// The request in progress enters step `name`: the step before it ends.
/// Nothing outside a request.
pub fn step(name: &'static str) {
    let mut cur = CURRENT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(c) = cur.as_mut() else {
        return;
    };
    if c.done.len() >= MAX_STEPS {
        return;
    }
    c.close_step();
    c.step = Some((name, Instant::now()));
}

/// The steps' times as the log shows them: `name ms, ...`.
fn steps_line(done: &[(&'static str, Duration)]) -> String {
    let mut s = String::new();
    for (i, (name, took)) in done.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        let _ = write!(s, "{name} {} ms", took.as_millis());
    }
    s
}

/// The fault point: what to delay, how long, how many more times.
struct Fault {
    name: String,
    wait: Duration,
    left: u32,
}

static FAULT: Mutex<Option<Fault>> = Mutex::new(None);

/// Arm the fault point (`dbgstall`, dev builds): the next `count`
/// requests named `name` (as the slow request line names them, or
/// `IFSDEV` for the IFS device's writes and flushes) wait `wait` first,
/// on the thread that runs them, as when the machine's disks stall.
pub fn arm(name: &str, wait: Duration, count: u32) {
    *FAULT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = (count > 0).then(|| Fault {
        name: name.to_string(),
        wait,
        left: count,
    });
}

/// Wait here when the fault point is armed for `name`.
pub fn hit(name: &str) {
    let wait = {
        let mut f = FAULT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(armed) = f.as_mut().filter(|a| a.name.eq_ignore_ascii_case(name)) else {
            return;
        };
        armed.left -= 1;
        let wait = armed.wait;
        if armed.left == 0 {
            *f = None;
        }
        wait
    };
    eprintln!("qsstg: fault point: {name} waits {} ms", wait.as_millis());
    std::thread::sleep(wait);
}

/// It ended: logged when slow.
pub fn end() {
    let done = CURRENT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some(mut c) = done {
        let took = c.at.elapsed();
        if took >= SLOW {
            eprintln!(
                "qsstg: slow request {}: {} ms; {}",
                c.label,
                took.as_millis(),
                memory()
            );
            c.close_step();
            if !c.done.is_empty() {
                eprintln!("qsstg:   steps {}", steps_line(&c.done));
            }
        }
    }
}

/// The free, cached, dirty and writeback sizes (`/proc/meminfo`).
pub fn memory() -> String {
    let m = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    m.lines()
        .filter(|l| {
            matches!(
                l.split_whitespace().next(),
                Some("MemFree:" | "Cached:" | "Dirty:" | "Writeback:")
            )
        })
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Where thread `tid` of this process waits: its name, state, wait
/// channel and kernel stack (innermost first) when the kernel shows them.
fn where_waits(tid: u64) -> (String, String, String, String) {
    let base = format!("/proc/self/task/{tid}");
    let read = |f: &str| std::fs::read_to_string(format!("{base}/{f}")).unwrap_or_default();
    let stat = read("stat");
    let state = stat
        .rsplit_once(") ")
        .and_then(|(_, r)| r.split_whitespace().next())
        .unwrap_or_default()
        .to_string();
    let stack: Vec<String> = read("stack")
        .lines()
        .filter_map(|l| l.split_whitespace().nth(1))
        .take(12)
        .map(str::to_string)
        .collect();
    (
        read("comm").trim().to_string(),
        state,
        read("wchan"),
        stack.join("<"),
    )
}

/// Start the watchdog: the calling thread is the loop's.
pub fn watch() {
    TID.store(
        u64::from(
            rustix::thread::gettid()
                .as_raw_nonzero()
                .get()
                .unsigned_abs(),
        ),
        Ordering::Relaxed,
    );
    let _ = std::thread::Builder::new()
        .name("qsstg-stall".into())
        .spawn(|| {
            let mut told: Option<Instant> = None;
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let cur = CURRENT
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .as_ref()
                    .map(|c| (c.label.clone(), c.at, c.step, steps_line(&c.done)));
                let Some((l, at, step, before)) = cur else {
                    told = None;
                    continue;
                };
                let long = at.elapsed();
                if long < STUCK || told.is_some_and(|t| t.elapsed() < STUCK) {
                    continue;
                }
                told = Some(Instant::now());
                let inside = step.map_or_else(String::new, |(name, since)| {
                    format!(" in {name} for {} ms", since.elapsed().as_millis())
                });
                eprintln!(
                    "qsstg: request {l} running {} ms{inside}; {}",
                    long.as_millis(),
                    memory()
                );
                if !before.is_empty() {
                    eprintln!("qsstg:   steps before {before}");
                }
                let me = TID.load(Ordering::Relaxed);
                if let Ok(d) = std::fs::read_dir("/proc/self/task") {
                    for t in d.flatten() {
                        if let Some(tid) =
                            t.file_name().to_str().and_then(|n| n.parse::<u64>().ok())
                        {
                            let (comm, state, wchan, stack) = where_waits(tid);
                            let lp = if tid == me { "loop" } else { "" };
                            eprintln!(
                                "qsstg:   {lp:4} {tid} {comm} {state} wchan {wchan} stack {stack}"
                            );
                        }
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fault_point_delays_only_its_request_as_often_as_armed() {
        let short = Duration::from_millis(25);
        arm("Ping", Duration::from_millis(60), 2);
        let t = Instant::now();
        hit("SbsState");
        assert!(t.elapsed() < short, "another request is not delayed");
        let t = Instant::now();
        hit("ping");
        hit("Ping");
        assert!(t.elapsed() >= Duration::from_millis(120), "both delayed");
        let t = Instant::now();
        hit("Ping");
        assert!(t.elapsed() < short, "disarmed after its count");
    }

    #[test]
    fn steps_are_timed_in_order_and_bounded() {
        step("outside");
        assert!(CURRENT.lock().unwrap().is_none(), "no request, no step");
        begin(&stg::Request::Breaks {});
        step("one");
        std::thread::sleep(Duration::from_millis(20));
        step("two");
        for _ in 0..MAX_STEPS + 5 {
            step("more");
        }
        let mut c = CURRENT.lock().unwrap().take().unwrap();
        c.close_step();
        assert_eq!(c.done.len(), MAX_STEPS + 1);
        assert_eq!(c.done[0].0, "one");
        assert!(c.done[0].1 >= Duration::from_millis(20));
        assert_eq!(c.done[1].0, "two");
        assert!(steps_line(&c.done[..2]).starts_with("one "));
        assert!(steps_line(&c.done[..2]).contains(" ms, two "));
    }

    #[test]
    fn a_command_is_named_with_its_request() {
        let r = stg::Request::RunCmdCalling {
            name: "CHGJOB".into(),
            segments: Vec::new(),
            specified: Vec::new(),
            typed: String::new(),
        };
        assert_eq!(label(&r), "RunCmdCalling CHGJOB");
    }
}
