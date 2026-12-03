// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The errors suite: what the agent refuses, how, and what it counts.

use std::time::Duration;

use super::{Ctx, Lines, Scenario};
use crate::Error;
use crate::client::{How, walk};
use crate::error::fail;
use crate::target::Suite;
use crate::wire::{Message, Oid, Pdu, PduKind, Value, Version, mib, msg, status};

/// The errors suite.
pub const LIST: [Scenario; 6] = [
    sc("bad-community", bad_community),
    sc("bad-version", bad_version),
    sc("no-such", no_such),
    sc("v1-counter64", v1_counter64),
    sc("not-writable", not_writable),
    sc("malformed", malformed),
];

const fn sc(name: &'static str, run: fn(&Ctx) -> Lines) -> Scenario {
    Scenario {
        name,
        suite: Suite::Errors,
        run,
    }
}

fn o(a: &[u32]) -> Oid {
    Oid::new(a)
}

/// Sends `b` and fails if anything comes back within the timeout.
fn expect_silence(c: &Ctx, what: &str, b: &[u8]) -> Result<(), Error> {
    let mut s = c.v2c()?;
    s.send_raw(b)?;
    if let Some(r) = s.recv_raw(c.t.timeout)? {
        return fail(format!("{what}: answered with {} bytes", r.len()));
    }
    Ok(())
}

fn bad_community(c: &Ctx) -> Lines {
    let before = c.counter(mib::SNMP_IN_BAD_COMMUNITY_NAMES)?;
    let bad = format!("snmptest-wrong-{}", c.tag);
    let mut s = c.community(Version::V2c, &bad)?;
    s.retries = 0;
    match s.get(&[o(mib::SYS_DESCR)]) {
        Err(e) if e.is_timeout() => {}
        Ok(p) => return fail(format!("answered: {}", status::name(p.error_status))),
        Err(e) => return Err(e),
    }
    let after = c.counter_grew(mib::SNMP_IN_BAD_COMMUNITY_NAMES, before)?;
    Ok(vec![format!(
        "no answer; snmpInBadCommunityNames {before} -> {after}"
    )])
}

fn bad_version(c: &Ctx) -> Lines {
    let before = c.counter(mib::SNMP_IN_BAD_VERSIONS)?;
    let mut b = msg::encode(&Message::Community {
        version: Version::V2c,
        community: c.t.community.as_bytes().to_vec(),
        pdu: Pdu::request(PduKind::Get, 4242, &[o(mib::SYS_DESCR)]),
    })?;
    // The version is the third byte after a short sequence header: 02 01 01.
    if b[2..5] != [0x02, 0x01, 0x01] {
        return fail("unexpected encoding of the version");
    }
    b[4] = 2; // SNMPv2u, which no agent speaks
    expect_silence(c, "version 2", &b)?;
    let after = c.counter_grew(mib::SNMP_IN_BAD_VERSIONS, before)?;
    Ok(vec![format!(
        "version 2: no answer; snmpInBadVersions {before} -> {after}"
    )])
}

fn no_such(c: &Ctx) -> Lines {
    let mut s = c.v2c()?;
    let obj = o(&[1, 3, 6, 1, 2, 1, 1, 99, 0]);
    let inst = o(&[1, 3, 6, 1, 2, 1, 1, 1, 99]);
    let p = s.get(&[obj.clone(), inst.clone(), o(mib::SYS_DESCR)])?;
    if p.error_status != 0 {
        return fail(format!("v2c: {}", status::name(p.error_status)));
    }
    let vals: Vec<&Value> = p.varbinds.iter().map(|(_, v)| v).collect();
    if vals.len() != 3
        || *vals[0] != Value::NoSuchObject
        || *vals[1] != Value::NoSuchInstance
        || vals[2].type_name() != "OCTET-STRING"
    {
        return fail(format!(
            "v2c: {vals:?} (noSuchObject, noSuchInstance, a string wanted)"
        ));
    }
    let mut lines = vec![format!("v2c: {obj} noSuchObject, {inst} noSuchInstance")];
    match c.v1() {
        Ok(mut s1) => {
            let p = s1.get(&[o(mib::SYS_DESCR), inst.clone()])?;
            if p.error_status != status::NO_SUCH_NAME || p.error_index != 2 {
                return fail(format!(
                    "v1: {} at {} (noSuchName at 2 wanted)",
                    status::name(p.error_status),
                    p.error_index
                ));
            }
            lines.push("v1: noSuchName at 2".into());
        }
        Err(Error::Skip(_)) => lines.push("v1: skipped".into()),
        Err(e) => return Err(e),
    }
    Ok(lines)
}

fn v1_counter64(c: &Ctx) -> Lines {
    let mut s1 = c.v1()?;
    let mut s2 = c.v2c()?;
    let hc = o(mib::IFX_ENTRY).child(&[6]);
    let w2 = walk(&mut s2, &hc, How::Next)?;
    let Some((first, _)) = w2.rows.first() else {
        return fail("ifHCInOctets has no rows by v2c");
    };
    // A Get of a Counter64 by v1 is noSuchName (RFC 3584 4.2.2.1).
    let p = s1.get(std::slice::from_ref(first))?;
    if p.error_status != status::NO_SUCH_NAME || p.error_index != 1 {
        return fail(format!(
            "v1 get {first}: {} at {}",
            status::name(p.error_status),
            p.error_index
        ));
    }
    // A v1 walk of ifXEntry skips the Counter64 columns.
    let entry = o(mib::IFX_ENTRY);
    let w1 = walk(&mut s1, &entry, How::Next)?;
    if let Some((x, _)) = w1
        .rows
        .iter()
        .find(|(_, v)| matches!(v, Value::Counter64(_)))
    {
        return fail(format!("v1 walk returned Counter64 {x}"));
    }
    let w2all = walk(&mut s2, &entry, How::Bulk(c.t.max_reps))?;
    let expect: Vec<&Oid> = w2all
        .rows
        .iter()
        .filter(|(_, v)| !matches!(v, Value::Counter64(_)))
        .map(|(o, _)| o)
        .collect();
    let got: Vec<&Oid> = w1.rows.iter().map(|(o, _)| o).collect();
    if got != expect {
        return fail(format!(
            "v1 walk of ifXEntry: {} objects, v2c's without Counter64: {}",
            got.len(),
            expect.len()
        ));
    }
    Ok(vec![format!(
        "v1 get {first}: noSuchName; v1 walk of ifXEntry {} objects, {} Counter64 skipped",
        got.len(),
        w2all.rows.len() - got.len()
    )])
}

fn not_writable(c: &Ctx) -> Lines {
    let (community, has_write) = match &c.t.write_community {
        Some(w) => (w.clone(), true),
        None => (c.t.community.clone(), false),
    };
    let mut s = c.community(Version::V2c, &community)?;
    let descr = o(mib::SYS_DESCR);
    let p = s.set(vec![(
        descr.clone(),
        Value::OctetString(b"snmptest".to_vec()),
    )])?;
    let ok2 = if has_write {
        vec![status::NOT_WRITABLE]
    } else {
        vec![
            status::NOT_WRITABLE,
            status::NO_ACCESS,
            status::AUTHORIZATION_ERROR,
        ]
    };
    if !ok2.contains(&p.error_status) || p.error_index != 1 {
        return fail(format!(
            "v2c set sysDescr.0: {} at {}",
            status::name(p.error_status),
            p.error_index
        ));
    }
    let mut lines = vec![format!(
        "v2c set sysDescr.0 ({}): {}",
        if has_write {
            "write community"
        } else {
            "read community"
        },
        status::name(p.error_status)
    )];
    match c.community(Version::V1, &community) {
        Ok(mut s1) => {
            let p = s1.set(vec![(descr, Value::OctetString(b"snmptest".to_vec()))])?;
            if p.error_status != status::NO_SUCH_NAME || p.error_index != 1 {
                return fail(format!(
                    "v1 set sysDescr.0: {} at {} (noSuchName at 1 wanted)",
                    status::name(p.error_status),
                    p.error_index
                ));
            }
            lines.push("v1 set sysDescr.0: noSuchName".into());
        }
        Err(Error::Skip(_)) => lines.push("v1: skipped".into()),
        Err(e) => return Err(e),
    }
    Ok(lines)
}

/// Packets an agent must drop as unparseable.
pub fn garbage(community: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
    let good = msg::encode(&Message::Community {
        version: Version::V2c,
        community: community.to_vec(),
        pdu: Pdu::request(PduKind::Get, 777, &[Oid::new(mib::SYS_DESCR)]),
    })
    .unwrap_or_default();
    if good.len() < 16 || good.len() > 127 {
        return Vec::new();
    }
    let mut long_len = good.clone();
    long_len[1] = 0x7f;
    let mut bad_pdu = good.clone();
    let at = 5 + community.len() + 2;
    if let Some(b) = bad_pdu.get_mut(at) {
        *b = 0xaf; // a context tag no PDU has
    }
    let mut bad_oid = good.clone();
    if let Some(i) = bad_oid.windows(2).position(|w| w == [0x06, 0x08]) {
        bad_oid[i + 1] = 0x40;
    }
    vec![
        ("truncated", good[..good.len() / 2].to_vec()),
        ("length past the end", long_len),
        ("unknown PDU tag", bad_pdu),
        ("OID length past its sequence", bad_oid),
        ("not BER at all", b"GET / HTTP/1.0\r\n\r\n".to_vec()),
        ("an empty sequence", vec![0x30, 0x00]),
    ]
}

fn malformed(c: &Ctx) -> Lines {
    let before = c.counter(mib::SNMP_IN_ASN_PARSE_ERRS)?;
    let mut s = c.v2c()?;
    let list = garbage(c.t.community.as_bytes());
    for (what, b) in &list {
        s.send_raw(b)?;
        if let Some(r) = s.recv_raw(Duration::from_millis(300))? {
            return fail(format!("{what}: answered with {} bytes", r.len()));
        }
    }
    let after = c.counter_grew(mib::SNMP_IN_ASN_PARSE_ERRS, before)?;
    // Still answering.
    s.get_one(&o(mib::SYS_DESCR))?;
    Ok(vec![format!(
        "{} malformed packets dropped; snmpInASNParseErrs {before} -> {after}; still answering",
        list.len()
    )])
}
