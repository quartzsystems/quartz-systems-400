// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `SYSTOOLS.PING`: `PING`'s echo requests as one row. The host sends
//! them (the storage service, over `nettools`) and the statement gives
//! the others turns while they are out. `RESULT` is `SUCCESS` when any
//! reply came and `FAILURE` when none did; the round trips are null
//! then. A remote system that does not resolve, or `*INTNETADR` with no
//! address, names no system (SQL0443, `42704`); an argument out of
//! `PING`'s ranges is SQL0171.

use std::net::IpAddr;

use store::txn::Txn;

use super::super::super::SqlContext;
use super::host::{PingRequest, PingResult};
use super::{Args, Out, ask};
use crate::error::{Result, SqlError};

fn bad(what: impl Into<String>) -> SqlError {
    SqlError::Coded {
        code: -171,
        state: "42815",
        what: what.into(),
    }
}

fn no_system(what: impl Into<String>) -> SqlError {
    SqlError::Coded {
        code: -443,
        state: "42704",
        what: what.into(),
    }
}

/// An integer argument within `lo..=hi`, `dft` when null.
fn ranged(args: &Args, name: &str, dft: i64, lo: i64, hi: i64) -> Result<i64> {
    let n = args.int(name).unwrap_or(dft);
    if (lo..=hi).contains(&n) {
        Ok(n)
    } else {
        Err(bad(format!("{name} {n} is outside {lo} to {hi}")))
    }
}

/// Whether `a` is of the family `fmt` asks for.
fn fits(fmt: &str, a: IpAddr) -> bool {
    match fmt {
        "*IP4" => a.is_ipv4(),
        "*IP6" => a.is_ipv6(),
        _ => true,
    }
}

/// The table function's one row.
pub fn rows(txn: &mut Txn<'_>, ctx: &SqlContext, args: &Args, out: &mut Out) -> Result<()> {
    let text = |n: &str| {
        args.text(n)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let rmtsys = text("REMOTE_SYSTEM").unwrap_or_else(|| "*INTNETADR".into());
    let given = text("REMOTE_IP_ADDRESS");
    let fmt = text("ADDRESS_VERSION_FORMAT")
        .unwrap_or_else(|| "*CALC".into())
        .to_ascii_uppercase();
    if !matches!(fmt.as_str(), "*CALC" | "*IP4" | "*IP6") {
        return Err(bad(format!("ADDRESS_VERSION_FORMAT {fmt}")));
    }
    let count = ranged(args, "NUMBER_PACKETS_TO_SEND", 5, 1, 999)?;
    let len = ranged(args, "PACKET_LENGTH_TO_SEND", 256, 8, 65_500)?;
    let wait = ranged(args, "WAIT_TIME", 1, 1, 120)?;
    let local = match text("LOCAL_IP_ADDRESS") {
        None => None,
        Some(l) if l.eq_ignore_ascii_case("*ANY") => None,
        Some(l) => Some(
            l.parse::<IpAddr>()
                .map_err(|_| bad(format!("LOCAL_IP_ADDRESS {l}")))?,
        ),
    };
    let by_address = rmtsys.eq_ignore_ascii_case("*INTNETADR");
    let addr = if by_address {
        let Some(a) = given else {
            return Err(no_system("REMOTE_IP_ADDRESS is needed with *INTNETADR"));
        };
        let a = a
            .parse::<IpAddr>()
            .map_err(|_| bad(format!("REMOTE_IP_ADDRESS {a}")))?;
        if !fits(&fmt, a) {
            return Err(bad(format!("{a} is not an {fmt} address")));
        }
        a
    } else {
        if given.is_some() {
            return Err(bad("REMOTE_IP_ADDRESS is used only with *INTNETADR"));
        }
        let found = ask(txn, ctx, "the resolver", |h| h.dns_lookup(&rmtsys, None))?
            .map_err(|e| no_system(format!("{rmtsys} was not found: {e}")))?;
        found
            .addrs
            .into_iter()
            .find(|a| fits(&fmt, *a))
            .ok_or_else(|| no_system(format!("{rmtsys} has no {fmt} address")))?
    };
    let req = PingRequest {
        addr,
        local,
        count: u32::try_from(count).unwrap_or(5),
        len: usize::try_from(len).unwrap_or(256),
        wait: u32::try_from(wait).unwrap_or(1),
    };
    let r = send(txn, ctx, &req)?;
    out.row();
    let ok = u32::try_from(r.times.len()).unwrap_or(u32::MAX);
    out.text("RESULT", if ok > 0 { "SUCCESS" } else { "FAILURE" });
    out.int(
        "PERCENT_SUCCESSFUL",
        (ok * 100).checked_div(r.sent).unwrap_or(0),
    );
    out.int("PACKETS_SENT", r.sent);
    out.int("RESPONSES_RETURNED", ok);
    if let (Some(min), Some(max)) = (r.times.iter().min(), r.times.iter().max()) {
        let sum: u64 = r.times.iter().map(|t| u64::from(*t)).sum();
        out.int("ROUND_TRIP_AVG", sum / u64::from(ok));
        out.int("ROUND_TRIP_MIN", *min);
        out.int("ROUND_TRIP_MAX", *max);
    }
    if !by_address {
        out.text("REMOTE_HOST_NAME", rmtsys);
    }
    out.text("REMOTE_IP_ADDRESS", addr.to_string());
    Ok(())
}

/// The host's echo requests, the others taking turns meanwhile.
fn send(txn: &mut Txn<'_>, ctx: &SqlContext, req: &PingRequest) -> Result<PingResult> {
    let h = super::host(ctx)?;
    if ctx.yielder.is_some() {
        txn.commit_part()?;
    }
    let suspended = txn.suspend();
    let y = ctx.yielder.clone().filter(|_| suspended);
    let mut stopped = false;
    let r = {
        let mut turn = || match &y {
            Some(y) => {
                if SqlContext::give_turn(y) {
                    stopped = true;
                    None
                } else {
                    Some(true)
                }
            }
            None => Some(false),
        };
        h.ping(req, &mut turn)
    };
    if suspended {
        txn.resume()?;
    }
    if stopped {
        return Err(SqlError::Cancelled);
    }
    r.ok_or_else(|| super::unreachable_here("the network"))?
        .map_err(|e| SqlError::Coded {
            code: -443,
            state: "38501",
            what: e,
        })
}
