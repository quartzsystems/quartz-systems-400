// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Every scenario, in the order they run, and what they share.

pub mod errors;
pub mod read;
pub mod set;
pub mod structure;
pub mod traps;
pub mod v3;

use std::cell::RefCell;
use std::collections::HashSet;
use std::net::SocketAddr;
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::client::{Session, resolve};
use crate::error::skip;
use crate::notify::Notification;
use crate::target::{Suite, Target};
use crate::usm::{Level, User};
use crate::wire::{Oid, Value, Version};
use crate::{Error, Outcome, Report};

/// What a scenario returns: the lines it observed.
pub type Lines = Result<Vec<String>, Error>;

/// One scenario.
#[derive(Clone, Copy)]
pub struct Scenario {
    /// Its name.
    pub name: &'static str,
    /// Its suite.
    pub suite: Suite,
    /// The scenario.
    pub run: fn(&Ctx) -> Lines,
}

impl std::fmt::Debug for Scenario {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

/// Every scenario.
pub fn all() -> Vec<Scenario> {
    let mut v = Vec::new();
    v.extend(read::LIST);
    v.extend(errors::LIST);
    v.extend(v3::LIST);
    v.extend(set::LIST);
    v.extend(traps::LIST);
    v.extend(structure::LIST);
    v
}

/// The names of every scenario with their suite.
pub fn names() -> Vec<String> {
    all()
        .iter()
        .map(|s| format!("{} {}", s.name, s.suite.name()))
        .collect()
}

/// What every scenario sees.
pub struct Ctx {
    /// The command line.
    pub t: Target,
    /// The agent's address.
    pub peer: SocketAddr,
    /// A tag unique to this run.
    pub tag: String,
    /// The notifications the traps suite collected, once.
    pub(crate) notes: RefCell<Option<Result<Vec<Notification>, String>>>,
}

impl Ctx {
    /// The context of `t`.
    pub fn new(t: Target) -> Result<Ctx, Error> {
        let host = t.host.clone().unwrap_or_default();
        let peer = resolve(&host, 161)?;
        Ok(Ctx {
            t,
            peer,
            tag: format!("{}", std::process::id()),
            notes: RefCell::new(None),
        })
    }

    /// A session with `community` at `v`.
    pub fn community(&self, v: Version, community: &str) -> Result<Session, Error> {
        if v == Version::V1 && !self.t.v1 {
            return skip("--no-v1");
        }
        let mut s = Session::community(self.peer, v, community, self.t.timeout)?;
        s.retries = self.t.retries;
        Ok(s)
    }

    /// A v2c session with the read community.
    pub fn v2c(&self) -> Result<Session, Error> {
        self.community(Version::V2c, &self.t.community)
    }

    /// A v1 session with the read community (skip with `--no-v1`).
    pub fn v1(&self) -> Result<Session, Error> {
        self.community(Version::V1, &self.t.community)
    }

    /// A v3 session as `u` at its own level.
    pub fn v3(&self, u: &User) -> Result<Session, Error> {
        let mut s = Session::v3(self.peer, u.clone(), self.t.timeout)?;
        s.retries = self.t.retries;
        Ok(s)
    }

    /// A user of `--users` at `level` or above; skip without one.
    pub fn user_at(&self, level: Level) -> Result<&User, Error> {
        if let Some(u) = self.t.single_user()
            && u.level() >= level
        {
            return Ok(u);
        }
        match self.t.users.iter().find(|u| u.level() >= level) {
            Some(u) => Ok(u),
            None => skip(format!("no --users at {}", level.name())),
        }
    }

    /// A counter's value, read with the read community.
    pub fn counter(&self, oid: &[u32]) -> Result<u64, Error> {
        let mut s = self.v2c()?;
        let v = s.get_one(&Oid::new(oid))?;
        v.as_u64()
            .ok_or_else(|| Error::Check(format!("{}: {v} is not a counter", Oid::new(oid))))
    }

    /// Waits until `oid` grows past `before` (counters move after the
    /// message is dropped); the value seen last.
    pub fn counter_grew(&self, oid: &[u32], before: u64) -> Result<u64, Error> {
        let mut last = before;
        for _ in 0..10 {
            last = self.counter(oid)?;
            if last > before {
                return Ok(last);
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        Err(Error::Check(format!(
            "{} stayed at {last} (was {before})",
            Oid::new(oid)
        )))
    }
}

/// Fails unless `v` is of type `ty`.
pub fn want_type(what: &str, v: &Value, ty: &str) -> Result<(), Error> {
    if v.type_name() == ty {
        Ok(())
    } else {
        Err(Error::Check(format!("{what}: {v}, not {ty}")))
    }
}

/// Runs the scenarios the command line chose, in order.
pub fn run(c: &Ctx) -> Report {
    let only: HashSet<&str> = c.t.only.iter().map(String::as_str).collect();
    let mut rep = Report::default();
    for s in all() {
        let chosen = if only.is_empty() {
            c.t.suites.contains(&s.suite)
        } else {
            only.contains(s.name)
        };
        if !chosen {
            continue;
        }
        let outcome = if c.t.skip.iter().any(|n| n == s.name) {
            Outcome::Skip("left out by --skip".into())
        } else {
            match catch_unwind(AssertUnwindSafe(|| (s.run)(c))) {
                Ok(Ok(lines)) => Outcome::Ok(lines),
                Ok(Err(Error::Skip(why))) => Outcome::Skip(why),
                Ok(Err(e)) => Outcome::Fail(e.to_string()),
                Err(p) => Outcome::Fail(format!(
                    "panicked: {}",
                    p.downcast_ref::<String>()
                        .map(String::as_str)
                        .or_else(|| p.downcast_ref::<&str>().copied())
                        .unwrap_or("?")
                )),
            }
        };
        rep.push(s.name, outcome);
    }
    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique() {
        let n = names();
        let set: HashSet<_> = all().iter().map(|s| s.name).collect();
        assert_eq!(set.len(), n.len());
    }
}
