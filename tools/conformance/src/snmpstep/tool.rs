// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The host's side: `tools/snmptest` (outside the workspace, built here
//! once a run, or `QS400_SNMPTEST`), its runs, and a listener on the
//! host's trap port kept for the steps' length.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The binary once built.
static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The `snmptest` binary: `QS400_SNMPTEST`, or built into the target
/// directory.
pub(crate) fn binary() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("QS400_SNMPTEST") {
        return Ok(PathBuf::from(p));
    }
    if let Some(p) = BUILT.get() {
        return Ok(p.clone());
    }
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let target = crate::target_dir().join("snmptest");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let st = Command::new(cargo)
        .current_dir(&repo)
        .args([
            "build",
            "--release",
            "--locked",
            "--manifest-path",
            "tools/snmptest/Cargo.toml",
        ])
        .env("CARGO_TARGET_DIR", &target)
        .status()
        .map_err(|e| format!("cargo build snmptest: {e}"))?;
    if !st.success() {
        return Err("cargo build snmptest failed".into());
    }
    let p = target.join("release").join(if cfg!(windows) {
        "snmptest.exe"
    } else {
        "snmptest"
    });
    Ok(BUILT.get_or_init(|| p).clone())
}

/// One run of `snmptest`.
#[derive(Debug)]
pub(crate) struct Run {
    /// The command line, for the reports.
    pub line: String,
    /// Its exit code (`None`: killed at the limit).
    pub code: Option<i32>,
    /// What it printed.
    pub out: String,
    /// Its standard error.
    pub err: String,
}

impl Run {
    /// The run as text for an error.
    pub fn text(&self) -> String {
        format!(
            "{} (exit {:?})\n{}{}",
            self.line, self.code, self.out, self.err
        )
    }
}

/// Runs `snmptest args`, killed after `limit`.
pub(crate) fn run(args: &[String], limit: Duration) -> Result<Run, String> {
    let bin = binary()?;
    let line = format!("snmptest {}", args.join(" "));
    let mut child = Command::new(&bin)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{line}: {e}"))?;
    let out = reader(child.stdout.take().ok_or("no stdout")?);
    let err = reader(child.stderr.take().ok_or("no stderr")?);
    let end = Instant::now() + limit;
    let code = loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            break st.code();
        }
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    Ok(Run {
        line,
        code,
        out: out.join().unwrap_or_default(),
        err: err.join().unwrap_or_default(),
    })
}

fn reader(r: impl std::io::Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut s = String::new();
        let mut r = r;
        let _ = r.read_to_string(&mut s);
        s
    })
}

/// A scenario run read back.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Outcome {
    /// Scenarios that passed.
    pub ok: Vec<String>,
    /// `fail NAME: why` lines, with the indented lines after them.
    pub failed: Vec<String>,
    /// `skip NAME: why` lines.
    pub skipped: Vec<String>,
}

impl Outcome {
    /// From `snmptest`'s output.
    pub fn of(out: &str) -> Self {
        let mut o = Outcome::default();
        let mut in_fail = false;
        for l in out.lines() {
            if let Some(n) = l.strip_prefix("ok ") {
                o.ok.push(n.trim().to_string());
                in_fail = false;
            } else if l.starts_with("fail ") {
                o.failed.push(l.to_string());
                in_fail = true;
            } else if l.starts_with("skip ") {
                o.skipped.push(l.to_string());
                in_fail = false;
            } else if in_fail
                && l.starts_with("  ")
                && let Some(last) = o.failed.last_mut()
            {
                last.push('\n');
                last.push_str(l);
            }
        }
        o
    }
}

/// `snmptest listen` on the host's trap port for the steps' length: what
/// it printed so far, a line a notification (with its bindings indented
/// under it).
pub(crate) struct Listener {
    child: Child,
    lines: Arc<Mutex<Vec<String>>>,
}

impl Listener {
    /// Listens on `port` with `users` (`NAME:AUTH:PW:PRIV:PW`, for v3
    /// traps and informs), once it says so.
    pub fn start(port: u16, users: &str) -> Result<Self, String> {
        let bin = binary()?;
        let mut child = Command::new(&bin)
            .args(["listen", "--trap-port", &port.to_string(), "--users", users])
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("snmptest listen: {e}"))?;
        let lines = Arc::new(Mutex::new(Vec::new()));
        let out = child.stdout.take().ok_or("no stdout")?;
        let to = Arc::clone(&lines);
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                if let Ok(mut v) = to.lock() {
                    v.push(l);
                }
            }
        });
        let mut me = Self { child, lines };
        let end = Instant::now() + Duration::from_secs(20);
        while !me.text().contains("listening on") {
            if Instant::now() > end || me.child.try_wait().ok().flatten().is_some() {
                return Err(format!("snmptest listen on {port} did not start"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(me)
    }

    /// Everything printed so far.
    pub fn text(&self) -> String {
        self.lines.lock().map(|v| v.join("\n")).unwrap_or_default()
    }

    /// How many lines so far: a mark for [`Listener::wait`].
    pub fn mark(&self) -> usize {
        self.lines.lock().map_or(0, |v| v.len())
    }

    /// Waits up to `limit` for a notification line after `mark` holding
    /// every one of `needles`; the line and its bindings.
    pub fn wait(&self, mark: usize, needles: &[&str], limit: Duration) -> Result<String, String> {
        self.wait_in(mark, needles, limit, false)
    }

    /// As [`Listener::wait`], the needles in the line or its bindings.
    pub fn wait_block(
        &self,
        mark: usize,
        needles: &[&str],
        limit: Duration,
    ) -> Result<String, String> {
        self.wait_in(mark, needles, limit, true)
    }

    fn wait_in(
        &self,
        mark: usize,
        needles: &[&str],
        limit: Duration,
        block: bool,
    ) -> Result<String, String> {
        let end = Instant::now() + limit;
        loop {
            if let Ok(v) = self.lines.lock() {
                for (i, l) in v.iter().enumerate().skip(mark) {
                    if l.starts_with(' ') {
                        continue;
                    }
                    let mut s = l.clone();
                    for b in v[i + 1..].iter().take_while(|b| b.starts_with(' ')) {
                        s.push('\n');
                        s.push_str(b);
                    }
                    let hay = if block { s.as_str() } else { l.as_str() };
                    if needles.iter().all(|n| hay.contains(n)) {
                        return Ok(s);
                    }
                }
            }
            if Instant::now() > end {
                let seen: Vec<String> = self
                    .lines
                    .lock()
                    .map(|v| {
                        v.iter()
                            .skip(mark)
                            .filter(|l| !l.starts_with(' '))
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                return Err(format!(
                    "no notification with {needles:?} on the host's trap port in {limit:?}; received:\n{}",
                    seen.join("\n")
                ));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_outcomes() {
        let out =
            "ok system-group\n  sysDescr: x\nfail if-table: y\n  row 2\nskip v3-users: none\n";
        let o = Outcome::of(out);
        assert_eq!(o.ok, ["system-group"]);
        assert_eq!(o.failed, ["fail if-table: y\n  row 2"]);
        assert_eq!(o.skipped.len(), 1);
    }
}
