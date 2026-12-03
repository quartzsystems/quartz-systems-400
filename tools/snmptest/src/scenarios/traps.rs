// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The traps suite: the notifications the agent sends to `--trap-port`.
//! The first of its scenarios listens for `--trap-wait` (or until every
//! notification of `--expect-traps` came), causing `authenticationFailure`
//! itself; the rest of what is expected is caused by the caller (an agent
//! restarted, an interface ended, a trap manager entry for informs).

use std::net::SocketAddr;
use std::time::Instant;

use super::{Ctx, Lines, Scenario};
use crate::error::{fail, skip};
use crate::notify::{Notification, Receiver};
use crate::target::Suite;
use crate::wire::{PduKind, Version, mib};

/// The traps suite.
pub const LIST: [Scenario; 6] = [
    sc("trap-coldStart", |c| expect(c, "coldStart")),
    sc("trap-warmStart", |c| expect(c, "warmStart")),
    sc("trap-linkDown", |c| expect(c, "linkDown")),
    sc("trap-linkUp", |c| expect(c, "linkUp")),
    sc("trap-authenticationFailure", |c| {
        expect(c, "authenticationFailure")
    }),
    sc("trap-inform", |c| expect(c, "inform")),
];

const fn sc(name: &'static str, run: fn(&Ctx) -> Lines) -> Scenario {
    Scenario {
        name,
        suite: Suite::Traps,
        run,
    }
}

fn matches(n: &Notification, kind: &str) -> bool {
    if kind == "inform" {
        n.kind == PduKind::Inform && n.acked
    } else {
        n.generic_name() == Some(kind)
    }
}

fn collect(c: &Ctx) -> Result<Vec<Notification>, String> {
    let any: SocketAddr = if c.peer.is_ipv4() {
        ([0, 0, 0, 0], c.t.trap_port).into()
    } else {
        (std::net::Ipv6Addr::UNSPECIFIED, c.t.trap_port).into()
    };
    let mut r = Receiver::bind(any, c.t.users.clone()).map_err(|e| format!("bind {any}: {e}"))?;
    if c.t
        .expect_traps
        .iter()
        .any(|k| k == "authenticationFailure")
    {
        let mut s = c
            .community(Version::V2c, &format!("snmptest-wrong-{}", c.tag))
            .map_err(|e| e.to_string())?;
        s.retries = 0;
        let _ = s.get(&[crate::wire::Oid::new(mib::SYS_DESCR)]);
    }
    let end = Instant::now() + c.t.trap_wait;
    let mut got: Vec<Notification> = Vec::new();
    loop {
        let all =
            c.t.expect_traps
                .iter()
                .all(|k| got.iter().any(|n| matches(n, k)));
        let left = end.saturating_duration_since(Instant::now());
        if all || left.is_zero() {
            return Ok(got);
        }
        match r.recv(left) {
            Ok(Some(n)) => got.push(n),
            Ok(None) => return Ok(got),
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn expect(c: &Ctx, kind: &str) -> Lines {
    if !c.t.expect_traps.iter().any(|k| k == kind) {
        return skip("not in --expect-traps");
    }
    if c.notes.borrow().is_none() {
        let r = collect(c);
        *c.notes.borrow_mut() = Some(r);
    }
    let notes = c.notes.borrow();
    let got = match notes.as_ref() {
        Some(Ok(v)) => v,
        Some(Err(e)) => return fail(e.clone()),
        None => unreachable!(),
    };
    let seen: Vec<String> = got
        .iter()
        .filter(|n| matches(n, kind))
        .map(Notification::line)
        .collect();
    if seen.is_empty() {
        let all: Vec<String> = got.iter().map(Notification::line).collect();
        return fail(format!(
            "none on port {} in {:?}; received {}",
            c.t.trap_port,
            c.t.trap_wait,
            if all.is_empty() {
                "nothing".into()
            } else {
                all.join("; ")
            }
        ));
    }
    Ok(seen)
}
