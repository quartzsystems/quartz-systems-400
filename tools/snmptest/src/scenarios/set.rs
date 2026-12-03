// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The set suite: `sysContact` and `sysLocation` set, read back by another
//! session, and restored.

use super::{Ctx, Lines, Scenario};
use crate::Error;
use crate::client::Session;
use crate::error::{fail, skip};
use crate::target::Suite;
use crate::wire::{Oid, Value, mib, status};

/// The set suite.
pub const LIST: [Scenario; 3] = [
    sc("set-contact", |c| {
        set_one(c, mib::SYS_CONTACT, "sysContact")
    }),
    sc("set-location", |c| {
        set_one(c, mib::SYS_LOCATION, "sysLocation")
    }),
    sc("set-two-at-once", two_at_once),
];

const fn sc(name: &'static str, run: fn(&Ctx) -> Lines) -> Scenario {
    Scenario {
        name,
        suite: Suite::Set,
        run,
    }
}

/// A session that may write: the write community, else `-u`'s user.
fn writer(c: &Ctx) -> Result<(Session, String), Error> {
    if let Some(w) = &c.t.write_community {
        return Ok((
            c.community(crate::wire::Version::V2c, w)?,
            "the write community".into(),
        ));
    }
    if let Some(u) = c.t.user.as_ref().and(c.t.single_user()) {
        return Ok((c.v3(u)?, format!("user {}", u.name)));
    }
    skip("no --write-community and no -u user to write as")
}

fn set_ok(s: &mut Session, vbs: &[(Oid, Value)]) -> Result<(), Error> {
    let p = s.set(vbs.to_vec())?;
    if p.error_status != 0 {
        return fail(format!(
            "set: {} at {}",
            status::name(p.error_status),
            p.error_index
        ));
    }
    if p.varbinds != vbs {
        return fail("set: the Response's bindings differ from the request's");
    }
    Ok(())
}

fn set_one(c: &Ctx, oid: &[u32], name: &str) -> Lines {
    let (mut w, who) = writer(c)?;
    let mut r = c.v2c()?;
    let oid = Oid::new(oid);
    let old = r.get_one(&oid)?;
    let new = Value::OctetString(format!("snmptest {} {}", name, c.tag).into_bytes());
    set_ok(&mut w, &[(oid.clone(), new.clone())])?;
    let seen = r.get_one(&oid);
    let back = w.get_one(&oid);
    let restored = set_ok(&mut w, &[(oid.clone(), old.clone())]);
    let after = r.get_one(&oid)?;
    restored?;
    if seen? != new || back? != new {
        return fail(format!("{name} not read back as set"));
    }
    if after != old {
        return fail(format!("{name} not restored: {after}"));
    }
    Ok(vec![format!(
        "{name} set by {who}, read back by both sessions, restored to {old}"
    )])
}

fn two_at_once(c: &Ctx) -> Lines {
    let (mut w, who) = writer(c)?;
    let mut r = c.v2c()?;
    let (co, lo) = (Oid::new(mib::SYS_CONTACT), Oid::new(mib::SYS_LOCATION));
    let (c0, l0) = (r.get_one(&co)?, r.get_one(&lo)?);
    // One bad binding refuses the whole request (RFC 3416 4.2.5).
    let bad = w.set(vec![
        (co.clone(), Value::OctetString(b"snmptest partial".to_vec())),
        (Oid::new(mib::SYS_DESCR), Value::OctetString(b"x".to_vec())),
    ])?;
    if bad.error_status == 0 || bad.error_index != 2 {
        return fail(format!(
            "set of sysContact and sysDescr: {} at {}",
            status::name(bad.error_status),
            bad.error_index
        ));
    }
    if r.get_one(&co)? != c0 {
        return fail("sysContact changed though the request was refused");
    }
    // A wrong type is wrongType (v2c) with nothing changed.
    let wt = w.set(vec![(co.clone(), Value::Integer(5))])?;
    if wt.error_status != status::WRONG_TYPE && w.version() != crate::wire::Version::V1 {
        return fail(format!(
            "sysContact as INTEGER: {}",
            status::name(wt.error_status)
        ));
    }
    let both = vec![
        (co.clone(), Value::OctetString(b"snmptest both".to_vec())),
        (lo.clone(), Value::OctetString(b"snmptest both".to_vec())),
    ];
    set_ok(&mut w, &both)?;
    let ok = r.get_one(&co)? == Value::OctetString(b"snmptest both".to_vec())
        && r.get_one(&lo)? == Value::OctetString(b"snmptest both".to_vec());
    set_ok(&mut w, &[(co, c0), (lo, l0)])?;
    if !ok {
        return fail("two bindings set together not read back");
    }
    Ok(vec![format!(
        "by {who}: refused whole at index 2 ({}), wrongType for an INTEGER, both set and restored",
        status::name(bad.error_status)
    )])
}
