// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The v3 suite: discovery, the USM's Reports, the time window, and every
//! user of `--users` at its level.

use super::{Ctx, Lines, Scenario};
use crate::Error;
use crate::error::{fail, skip};
use crate::target::{Suite, hex};
use crate::usm::{Level, User, stats};
use crate::wire::{Oid, Value, mib};

/// The v3 suite.
pub const LIST: [Scenario; 8] = [
    sc("v3-discovery", discovery),
    sc("v3-unknown-user", unknown_user),
    sc("v3-unknown-engine", unknown_engine),
    sc("v3-wrong-digest", wrong_digest),
    sc("v3-unsupported-level", unsupported_level),
    sc("v3-decryption-error", decryption_error),
    sc("v3-time-window", time_window),
    sc("v3-users", users),
];

const fn sc(name: &'static str, run: fn(&Ctx) -> Lines) -> Scenario {
    Scenario {
        name,
        suite: Suite::V3,
        run,
    }
}

fn descr() -> Oid {
    Oid::new(mib::SYS_DESCR)
}

/// Fails unless `r` is a Report naming `want`; the counter's value.
fn expect_report(
    what: &str,
    r: Result<crate::wire::Pdu, Error>,
    want: &[u32],
) -> Result<String, Error> {
    match r {
        Err(Error::Report { oid, value }) if oid.arcs() == want => {
            if !matches!(value, Value::Counter32(_)) {
                return fail(format!("{what}: Report {oid} = {value}, not a Counter32"));
            }
            Ok(format!("{what}: Report {oid} = {value}"))
        }
        Err(Error::Report { oid, value }) => fail(format!(
            "{what}: Report {oid} = {value}, not {}",
            Oid::new(want)
        )),
        Ok(p) => fail(format!("{what}: answered ({} bindings)", p.varbinds.len())),
        Err(e) => fail(format!("{what}: {e}")),
    }
}

fn discovery(c: &Ctx) -> Lines {
    let mut s = c.v3(&User::no_auth(""))?;
    let (e, rep) = s.discover()?;
    let first = rep
        .varbinds
        .first()
        .map(|(o, _)| o.clone())
        .unwrap_or_default();
    if first.arcs() != stats::UNKNOWN_ENGINE_IDS {
        return fail(format!("discovery Report names {first}"));
    }
    if !(5..=32).contains(&e.id.len()) {
        return fail(format!("engine ID of {} bytes", e.id.len()));
    }
    if e.boots < 1 || e.time < 0 {
        return fail(format!("boots {} time {}", e.boots, e.time));
    }
    let mut lines = vec![format!(
        "engine {} boots {} time {}",
        hex(&e.id),
        e.boots,
        e.time
    )];
    // snmpEngineID.0 by v2c is the same engine.
    if let Ok(mut v2) = c.v2c()
        && let Ok(v) = v2.get_one(&Oid::new(mib::SNMP_ENGINE_ID))
    {
        if v.as_bytes() != Some(&e.id[..]) {
            return fail(format!(
                "snmpEngineID.0 is {v}, discovery gave {}",
                hex(&e.id)
            ));
        }
        lines.push("snmpEngineID.0 agrees".into());
    }
    Ok(lines)
}

fn unknown_user(c: &Ctx) -> Lines {
    let mut s = c.v3(&User::no_auth(&format!("snmptest-nobody-{}", c.tag)))?;
    s.discover()?;
    Ok(vec![expect_report(
        "unknown user",
        s.get(&[descr()]),
        stats::UNKNOWN_USER_NAMES,
    )?])
}

fn unknown_engine(c: &Ctx) -> Lines {
    let u = c.user_at(Level::NoAuthNoPriv)?.clone();
    let mut s = c.v3(&u)?;
    s.discover()?;
    s.v3_state()?.engine_override = Some(b"\x80\x00\x7e\xd9\x04snmptest-bogus".to_vec());
    Ok(vec![expect_report(
        &format!("{} with another engine ID", u.name),
        s.get(&[descr()]),
        stats::UNKNOWN_ENGINE_IDS,
    )?])
}

fn wrong_digest(c: &Ctx) -> Lines {
    let u = c.user_at(Level::AuthNoPriv)?.clone();
    let mut s = c.v3(&u)?;
    let (e, _) = s.discover()?;
    let wrong = User {
        auth_pw: format!("{}-wrong", u.auth_pw),
        ..u.clone()
    };
    let st = s.v3_state()?;
    st.level = Level::AuthNoPriv;
    st.keys_override = Some(wrong.keys(&e.id));
    Ok(vec![expect_report(
        &format!("{} with the wrong key", u.name),
        s.get(&[descr()]),
        stats::WRONG_DIGESTS,
    )?])
}

fn unsupported_level(c: &Ctx) -> Lines {
    // A user below authPriv asks for one level more than it has.
    let Some(u) =
        c.t.users
            .iter()
            .find(|u| u.level() == Level::AuthNoPriv)
            .or_else(|| c.t.users.iter().find(|u| u.level() == Level::NoAuthNoPriv))
            .cloned()
    else {
        return skip("no --users below authPriv");
    };
    let up = if u.level() == Level::AuthNoPriv {
        Level::AuthPriv
    } else {
        Level::AuthNoPriv
    };
    let mut s = c.v3(&u)?;
    s.discover()?;
    s.v3_state()?.level = up;
    Ok(vec![expect_report(
        &format!("{} at {}", u.name, up.name()),
        s.get(&[descr()]),
        stats::UNSUPPORTED_SEC_LEVELS,
    )?])
}

fn decryption_error(c: &Ctx) -> Lines {
    let u = c.user_at(Level::AuthPriv)?.clone();
    let mut s = c.v3(&u)?;
    let (e, _) = s.discover()?;
    s.v3_state()?.privacy_override = Some(vec![1, 2, 3, 4, 5, 6, 7]);
    let first = expect_report(
        &format!("{} with 7-byte privacy parameters", u.name),
        s.get(&[descr()]),
        stats::DECRYPTION_ERRORS,
    )?;
    // The wrong privacy key: garbage after decryption, a Report or nothing.
    let wrong = User {
        priv_pw: format!("{}-wrong", u.priv_pw),
        ..u.clone()
    };
    let mut keys = u.keys(&e.id);
    keys.privacy = wrong.keys(&e.id).privacy;
    let st = s.v3_state()?;
    st.privacy_override = None;
    st.keys_override = Some(keys);
    s.retries = 0;
    let second = match s.get(&[descr()]) {
        Err(Error::Report { oid, value }) if oid.arcs() == stats::DECRYPTION_ERRORS => {
            format!("wrong privacy key: Report {oid} = {value}")
        }
        Err(e) if e.is_timeout() => "wrong privacy key: no answer".into(),
        Err(e) => return fail(format!("wrong privacy key: {e}")),
        Ok(_) => return fail("wrong privacy key: answered"),
    };
    Ok(vec![first, second])
}

fn time_window(c: &Ctx) -> Lines {
    let u = c.user_at(Level::AuthNoPriv)?.clone();
    let mut s = c.v3(&u)?;
    s.discover()?;
    let st = s.v3_state()?;
    st.time_offset = 1000;
    st.resync = false;
    let first = expect_report(
        &format!("{} 1000 s ahead", u.name),
        s.get(&[descr()]),
        stats::NOT_IN_TIME_WINDOWS,
    )?;
    let st = s.v3_state()?;
    st.time_offset = -1000;
    st.resync = true;
    let v = s.get_one(&descr())?;
    let e = s
        .v3_state()?
        .engine
        .clone()
        .unwrap_or_else(|| unreachable!());
    Ok(vec![
        first,
        format!(
            "1000 s behind, resynchronized from the Report (boots {} time {}): {}",
            e.boots,
            e.time,
            v.type_name()
        ),
    ])
}

fn users(c: &Ctx) -> Lines {
    if c.t.users.is_empty() {
        return skip("no --users");
    }
    let mut lines = Vec::new();
    let mut bad = Vec::new();
    for u in &c.t.users {
        let r = c.v3(u).and_then(|mut s| s.get_one(&descr()));
        let what = format!(
            "{} {} {}/{}",
            u.name,
            u.level().name(),
            u.auth.name(),
            u.privacy.name()
        );
        match r {
            Ok(v) if v.type_name() == "OCTET-STRING" => lines.push(format!("{what}: ok")),
            Ok(v) => bad.push(format!("{what}: {v}")),
            Err(e) => bad.push(format!("{what}: {e}")),
        }
    }
    if !bad.is_empty() {
        return fail(format!(
            "{} of {}: {}",
            bad.len(),
            c.t.users.len(),
            bad.join("; ")
        ));
    }
    Ok(lines)
}
