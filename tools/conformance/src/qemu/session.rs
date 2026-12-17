// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! One running guest: serial in and out with expect-style matching.

use std::io::Write;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use crate::error::HarnessError;
use crate::qemu::{self, Launch};

/// The service console prompt.
pub const PROMPT: &str = "QS400-SVC> ";

/// A guest under test.
pub struct Session {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: Receiver<String>,
    buf: String,
    /// `buf` may hold a log line from another process.
    logs: bool,
    /// Everything received so far.
    pub log: String,
    started: Instant,
}

impl Session {
    /// Launch QEMU.
    pub fn spawn(launch: &Launch) -> Result<Self, HarnessError> {
        let _ = std::fs::remove_file(&launch.qmp);
        let mut child = Command::new(&launch.qemu)
            .args(qemu::args(launch))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| HarnessError::Spawn {
                qemu: launch.qemu.clone(),
                source,
            })?;
        let rx = qemu::serial::stream(child.stdout.take(), child.stderr.take());
        let stdin = child.stdin.take();
        Ok(Self {
            child,
            stdin,
            rx,
            buf: String::new(),
            logs: false,
            log: String::new(),
            started: Instant::now(),
        })
    }

    /// QEMU's process ID.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Seconds since launch.
    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// Wait until `needle` appears. Everything up to and including it is
    /// consumed; the text before it is returned.
    pub fn expect(&mut self, needle: &str, timeout: Duration) -> Result<String, String> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(i) = self.buf.find(needle) {
                let before = self.buf[..i].to_string();
                self.buf.drain(..i + needle.len());
                self.logs = self.logs && holds_log(&self.buf);
                return Ok(before);
            }
            if self.logs
                && let Some((start, end)) = find_around_logs(&self.buf, needle)
            {
                let before = self.buf[..start].to_string();
                self.buf.drain(..end);
                self.logs = holds_log(&self.buf);
                return Ok(before);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(format!("`{needle}` did not appear within {timeout:?}"));
            }
            match self.rx.recv_timeout(remaining) {
                Ok(chunk) => {
                    // Only the new text, and a marker split across chunks.
                    let mut from = self.buf.len().saturating_sub(LOG_MARK_MAX);
                    while !self.buf.is_char_boundary(from) {
                        from -= 1;
                    }
                    self.buf.push_str(&chunk);
                    self.logs = self.logs || holds_log(&self.buf[from..]);
                    self.log.push_str(&chunk);
                }
                Err(RecvTimeoutError::Timeout) => {
                    return Err(format!("`{needle}` did not appear within {timeout:?}"));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(format!("qemu exited before `{needle}` appeared"));
                }
            }
        }
    }

    /// Wait for each needle in turn. Returns when each appeared.
    pub fn expect_in_order(
        &mut self,
        needles: &[&str],
        timeout: Duration,
    ) -> Result<Vec<(String, Duration)>, String> {
        let deadline = Instant::now() + timeout;
        let mut seen = Vec::with_capacity(needles.len());
        for n in needles {
            self.expect(n, deadline.saturating_duration_since(Instant::now()))?;
            seen.push(((*n).to_string(), self.elapsed()));
        }
        Ok(seen)
    }

    /// Type a line on the serial console.
    pub fn send(&mut self, line: &str) -> Result<(), String> {
        let stdin = self.stdin.as_mut().ok_or("serial input closed")?;
        stdin
            .write_all(format!("{line}\n").as_bytes())
            .and_then(|()| stdin.flush())
            .map_err(|e| format!("serial write: {e}"))
    }

    /// Run a service console command: send it, wait for the next prompt,
    /// return the output with the echoed command line removed.
    pub fn command(&mut self, line: &str, timeout: Duration) -> Result<String, String> {
        self.send(line)?;
        let out = self.expect(PROMPT, timeout)?;
        let mut lines = out.lines();
        // The tty echoes what was typed; drop that first line.
        if let Some(first) = lines.next()
            && !first.trim().ends_with(line.trim())
        {
            return Ok(out);
        }
        Ok(lines.collect::<Vec<_>>().join("\n"))
    }

    /// Drop pending output (used before a fresh command).
    pub fn discard(&mut self) {
        while let Ok(chunk) = self.rx.try_recv() {
            self.log.push_str(&chunk);
        }
        self.buf.clear();
        self.logs = false;
    }

    /// Kill the guest and reap it.
    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.discard();
    }

    /// Wait for QEMU to exit on its own.
    pub fn wait_exit(&mut self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if let Ok(Some(_)) = self.child.try_wait() {
                self.discard();
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Who writes log lines to the serial console from another process.
const LOG_SOURCES: [&str; 3] = ["qsjob: ", "qsstg: ", "slic: "];

/// The longest of them, less one: how far back a split one can start.
const LOG_MARK_MAX: usize = 6;

/// Whether `text` holds the start of a log line.
fn holds_log(text: &str) -> bool {
    LOG_SOURCES.iter().any(|s| text.contains(s))
}

/// Find `needle` with any whole log line another process wrote into the
/// middle of an output line left out. Returns the match's start and end in
/// `buf`. It runs on every chunk while a long output with log lines
/// arrives, so it copies whole pieces.
fn find_around_logs(buf: &str, needle: &str) -> Option<(usize, usize)> {
    if needle.is_empty() {
        return None;
    }
    // The pieces of `buf` kept, as (start in buf, start in kept).
    let mut pieces = Vec::new();
    let mut kept = String::with_capacity(buf.len());
    let mut from = 0;
    let mut i = 0;
    while let Some(off) = buf[i..].find(": ") {
        let colon = i + off;
        i = colon + 2;
        let Some(src) = LOG_SOURCES.iter().find(|s| buf[..colon + 2].ends_with(*s)) else {
            continue;
        };
        let at = colon + 2 - src.len();
        if at == 0 || at < from || buf[..at].ends_with('\n') {
            continue;
        }
        let Some(nl) = buf[at..].find('\n') else {
            break;
        };
        pieces.push((from, kept.len()));
        kept.push_str(&buf[from..at]);
        from = at + nl + 1;
        i = from;
    }
    pieces.push((from, kept.len()));
    kept.push_str(&buf[from..]);
    let start = kept.find(needle)?;
    let end = start + needle.len();
    let to_buf = |k: usize, at_end: bool| {
        let (b, s) = pieces
            .iter()
            .rev()
            .find(|(_, s)| if at_end { *s < k } else { *s <= k })
            .copied()
            .unwrap_or((0, 0));
        b + (k - s)
    };
    Some((to_buf(start, false), to_buf(end, true)))
}

#[cfg(test)]
mod tests {
    use super::{find_around_logs, holds_log};

    #[test]
    fn a_log_line_cut_into_output() {
        let buf = "CHAIN #3 => 00000 ORDNO=1003qsjob: QTCPWRK: TCP1A0B Interface \
                   10.0.2.15 is now Active.\n AMOUNT=1000.00\nnext";
        let needle = "CHAIN #3 => 00000 ORDNO=1003 AMOUNT=1000.00";
        let (start, end) = find_around_logs(buf, needle).unwrap();
        assert_eq!(start, 0);
        assert_eq!(&buf[end..], "\nnext");
    }

    #[test]
    fn a_log_line_at_a_line_start_is_kept() {
        let buf = "a\nqsjob: x\nb";
        assert!(find_around_logs(buf, "a\nb").is_none());
        assert_eq!(find_around_logs(buf, "qsjob: x"), Some((2, 10)));
    }

    #[test]
    fn an_unfinished_log_line_is_kept() {
        assert!(find_around_logs("ab qsstg: half", "ab half").is_none());
    }

    #[test]
    fn two_log_lines_in_a_long_output() {
        let mut buf = "x".repeat(200_000);
        buf.push_str("\nA=1slic: one\n B=2qsstg: two\n C=3\nrest");
        assert!(holds_log(&buf));
        let started = std::time::Instant::now();
        for _ in 0..1000 {
            assert!(find_around_logs(&buf, "QS400-SVC> ").is_none());
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        let (start, end) = find_around_logs(&buf, "A=1 B=2 C=3").unwrap();
        assert_eq!(start, 200_001);
        assert_eq!(&buf[end..], "\nrest");
    }
}
