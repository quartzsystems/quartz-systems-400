// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The read suite: the standard MIBs as a manager reads them.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use super::{Ctx, Lines, Scenario, want_type};
use crate::Error;
use crate::client::{How, Session, walk};
use crate::error::fail;
use crate::target::Suite;
use crate::usm::Level;
use crate::wire::{Oid, PduKind, Value, mib, status};

/// The read suite.
pub const LIST: [Scenario; 9] = [
    sc("system-group", system_group),
    sc("uptime-advances", uptime_advances),
    sc("if-table", if_table),
    sc("ip-tcp-udp", ip_tcp_udp),
    sc("host-resources", host_resources),
    sc("walk-next-bulk", walk_next_bulk),
    sc("end-of-mib", end_of_mib),
    sc("getbulk", getbulk),
    sc("too-big", too_big),
];

const fn sc(name: &'static str, run: fn(&Ctx) -> Lines) -> Scenario {
    Scenario {
        name,
        suite: Suite::Read,
        run,
    }
}

fn o(a: &[u32]) -> Oid {
    Oid::new(a)
}

fn ok_status(what: &str, p: &crate::wire::Pdu) -> Result<(), Error> {
    if p.error_status == 0 {
        Ok(())
    } else {
        fail(format!(
            "{what}: {} at {}",
            status::name(p.error_status),
            p.error_index
        ))
    }
}

fn system_group(c: &Ctx) -> Lines {
    let mut s = c.v2c()?;
    let want = [
        (mib::SYS_DESCR, "OCTET-STRING"),
        (mib::SYS_OBJECT_ID, "OID"),
        (mib::SYS_UP_TIME, "TimeTicks"),
        (mib::SYS_CONTACT, "OCTET-STRING"),
        (mib::SYS_NAME, "OCTET-STRING"),
        (mib::SYS_LOCATION, "OCTET-STRING"),
        (mib::SYS_SERVICES, "INTEGER"),
    ];
    let oids: Vec<Oid> = want.iter().map(|(a, _)| o(a)).collect();
    let p = s.get(&oids)?;
    ok_status("get system", &p)?;
    if p.varbinds.len() != want.len() {
        return fail(format!("{} bindings for {}", p.varbinds.len(), want.len()));
    }
    let mut lines = Vec::new();
    for ((oid, v), (a, ty)) in p.varbinds.iter().zip(want) {
        if oid.arcs() != a {
            return fail(format!("asked {}, answered {oid}", o(a)));
        }
        want_type(&oid.to_string(), v, ty)?;
        lines.push(format!("{oid} = {v}"));
    }
    if let Value::Integer(n) = p.varbinds[6].1
        && !(0..=127).contains(&n)
    {
        return fail(format!("sysServices {n} outside 0..127"));
    }
    let or = walk(&mut s, &o(mib::SYS_OR_TABLE), How::Bulk(c.t.max_reps))?;
    lines.push(format!("sysORTable: {} objects", or.rows.len()));
    Ok(lines)
}

fn uptime(s: &mut Session) -> Result<u32, Error> {
    match s.get_one(&o(mib::SYS_UP_TIME))? {
        Value::TimeTicks(t) => Ok(t),
        v => fail(format!("sysUpTime.0 = {v}")),
    }
}

fn uptime_advances(c: &Ctx) -> Lines {
    let mut s = c.v2c()?;
    let a = uptime(&mut s)?;
    std::thread::sleep(Duration::from_millis(1500));
    let b = uptime(&mut s)?;
    let d = i64::from(b) - i64::from(a);
    if !(100..=400).contains(&d) {
        return fail(format!("sysUpTime went from {a} to {b} in 1.5 s"));
    }
    Ok(vec![format!("sysUpTime {a} then {b} 1.5 s later")])
}

/// A table walked: column number to (index, value), in walk order.
type Table = BTreeMap<u32, Vec<(Vec<u32>, Value)>>;

/// Walks a table's entry and splits it by column.
pub fn table(c: &Ctx, s: &mut Session, entry: &[u32]) -> Result<Table, Error> {
    let w = walk(s, &o(entry), How::Bulk(c.t.max_reps))?;
    let mut t = Table::new();
    for (oid, v) in w.rows {
        let rest = oid.suffix(entry).unwrap_or_default();
        let Some((col, idx)) = rest.split_first() else {
            return fail(format!("{oid}: no column under the entry"));
        };
        if idx.is_empty() {
            return fail(format!("{oid}: a column with no index"));
        }
        t.entry(*col).or_default().push((idx.to_vec(), v));
    }
    Ok(t)
}

fn need_columns(name: &str, t: &Table, cols: &[(u32, &str)]) -> Result<(), Error> {
    let missing: Vec<String> = cols
        .iter()
        .filter(|(c, _)| !t.contains_key(c))
        .map(|(c, _)| c.to_string())
        .collect();
    if !missing.is_empty() {
        return fail(format!("{name}: columns {} missing", missing.join(",")));
    }
    for (col, ty) in cols {
        for (idx, v) in &t[col] {
            if v.type_name() != *ty {
                return fail(format!("{name} column {col} index {idx:?}: {v}, not {ty}"));
            }
        }
    }
    Ok(())
}

fn indexes(t: &Table, col: u32) -> BTreeSet<Vec<u32>> {
    t.get(&col)
        .map(|r| r.iter().map(|(i, _)| i.clone()).collect())
        .unwrap_or_default()
}

/// `ifInUnknownProtos`' column.
const IF_IN_UNKNOWN_PROTOS: u32 = 15;

/// Each ifTable column has ifIndex's rows, one arc each.
fn if_rows(t: &Table, rows: &BTreeSet<Vec<u32>>) -> Result<(), Error> {
    for (col, r) in t {
        let ix: BTreeSet<_> = r.iter().map(|(i, _)| i.clone()).collect();
        // ifInUnknownProtos is not present for an interface without
        // protocol multiplexing (RFC 2863): its rows are ifIndex's or fewer.
        let fits = if *col == IF_IN_UNKNOWN_PROTOS {
            ix.is_subset(rows)
        } else {
            ix == *rows
        };
        if !fits {
            return fail(format!("ifTable column {col} has other rows than ifIndex"));
        }
        if *col == IF_IN_UNKNOWN_PROTOS
            && let Some((i, v)) = r.iter().find(|(_, v)| v.type_name() != "Counter32")
        {
            return fail(format!(
                "ifTable column {col} index {i:?}: {v}, not Counter32"
            ));
        }
        if r.iter().any(|(i, _)| i.len() != 1) {
            return fail(format!(
                "ifTable column {col}: an index of more than one arc"
            ));
        }
    }
    Ok(())
}

fn if_table(c: &Ctx) -> Lines {
    let mut s = c.v2c()?;
    let n = s.get_one(&o(mib::IF_NUMBER))?;
    let t = table(c, &mut s, mib::IF_ENTRY)?;
    need_columns(
        "ifTable",
        &t,
        &[
            (1, "INTEGER"),
            (2, "OCTET-STRING"),
            (3, "INTEGER"),
            (4, "INTEGER"),
            (5, "Gauge32"),
            (6, "OCTET-STRING"),
            (7, "INTEGER"),
            (8, "INTEGER"),
            (9, "TimeTicks"),
            (10, "Counter32"),
            (11, "Counter32"),
            (13, "Counter32"),
            (14, "Counter32"),
            (16, "Counter32"),
            (17, "Counter32"),
            (19, "Counter32"),
            (20, "Counter32"),
        ],
    )?;
    let rows = indexes(&t, 1);
    if_rows(&t, &rows)?;
    for (i, v) in &t[&1] {
        if Value::Integer(i64::from(i[0])) != *v {
            return fail(format!("ifIndex.{} = {v}", i[0]));
        }
    }
    if n.as_u64() != Some(rows.len() as u64) {
        return fail(format!("ifNumber {n}, ifTable has {} rows", rows.len()));
    }
    let x = table(c, &mut s, mib::IFX_ENTRY)?;
    need_columns(
        "ifXTable",
        &x,
        &[
            (1, "OCTET-STRING"),
            (6, "Counter64"),
            (10, "Counter64"),
            (15, "Gauge32"),
        ],
    )?;
    for (col, r) in &x {
        if let Some((i, _)) = r.iter().find(|(i, _)| !rows.contains(i)) {
            return fail(format!(
                "ifXTable column {col} has row {i:?}, not in ifTable"
            ));
        }
    }
    // GetNext of one column agrees with the bulk walk.
    let one = walk(&mut s, &o(mib::IF_ENTRY).child(&[2]), How::Next)?;
    let names: Vec<Vec<u32>> = one
        .rows
        .iter()
        .filter_map(|(oid, _)| {
            oid.suffix(&o(mib::IF_ENTRY).child(&[2]).0)
                .map(<[u32]>::to_vec)
        })
        .collect();
    let bulk: Vec<Vec<u32>> = t[&2].iter().map(|(i, _)| i.clone()).collect();
    if names != bulk {
        return fail("ifDescr by GetNext differs from the GetBulk walk");
    }
    let descr: Vec<String> = t[&2]
        .iter()
        .map(|(i, v)| {
            format!(
                "{}={}",
                i[0],
                v.as_bytes()
                    .map(String::from_utf8_lossy)
                    .unwrap_or_default()
            )
        })
        .collect();
    Ok(vec![
        format!("ifNumber {n}; rows {}", descr.join(" ")),
        format!(
            "ifTable columns {:?}; ifXTable columns {:?}",
            t.keys().collect::<Vec<_>>(),
            x.keys().collect::<Vec<_>>()
        ),
    ])
}

fn ip_tcp_udp(c: &Ctx) -> Lines {
    let mut s = c.v2c()?;
    let mut lines = Vec::new();
    for (a, ty) in [
        (&[1, 3, 6, 1, 2, 1, 4, 1, 0][..], "INTEGER"),
        (&[1, 3, 6, 1, 2, 1, 4, 2, 0], "INTEGER"),
        (&[1, 3, 6, 1, 2, 1, 4, 3, 0], "Counter32"),
        (&[1, 3, 6, 1, 2, 1, 6, 1, 0], "INTEGER"),
        (&[1, 3, 6, 1, 2, 1, 6, 5, 0], "Counter32"),
        (&[1, 3, 6, 1, 2, 1, 6, 9, 0], "Gauge32"),
        (&[1, 3, 6, 1, 2, 1, 7, 1, 0], "Counter32"),
    ] {
        let v = s.get_one(&o(a))?;
        want_type(&o(a).to_string(), &v, ty)?;
    }
    let mut count = |entry: &[u32], name: &str, s: &mut Session| -> Result<usize, Error> {
        let t = table(c, s, entry)?;
        let n = t.values().next().map_or(0, Vec::len);
        lines.push(format!("{name}: {n} rows"));
        Ok(n)
    };
    let a4 = count(&[1, 3, 6, 1, 2, 1, 4, 20, 1], "ipAddrTable", &mut s)?;
    let a = count(&[1, 3, 6, 1, 2, 1, 4, 34, 1], "ipAddressTable", &mut s)?;
    if a4 + a == 0 {
        return fail("no addresses in ipAddrTable or ipAddressTable");
    }
    let tc = count(&[1, 3, 6, 1, 2, 1, 6, 13, 1], "tcpConnTable", &mut s)?;
    let tn = count(&[1, 3, 6, 1, 2, 1, 6, 19, 1], "tcpConnectionTable", &mut s)?;
    let tl = count(&[1, 3, 6, 1, 2, 1, 6, 20, 1], "tcpListenerTable", &mut s)?;
    if tc + tn + tl == 0 {
        return fail("no TCP connections or listeners");
    }
    // The agent's own UDP port is in udpTable or udpEndpointTable.
    let port = u32::from(c.t.agent_port.unwrap_or(c.peer.port()));
    let u = table(c, &mut s, &[1, 3, 6, 1, 2, 1, 7, 5, 1])?;
    let in_old = u
        .values()
        .next()
        .is_some_and(|r| r.iter().any(|(i, _)| i.last() == Some(&port)));
    let e = table(c, &mut s, &[1, 3, 6, 1, 2, 1, 7, 7, 1])?;
    let in_new = e.values().next().is_some_and(|r| {
        r.iter().any(|(i, _)| {
            let len = i.get(1).copied().unwrap_or(0) as usize;
            i.get(2 + len) == Some(&port)
        })
    });
    lines.push(format!(
        "udpTable: {} rows, udpEndpointTable: {} rows",
        u.values().next().map_or(0, Vec::len),
        e.values().next().map_or(0, Vec::len)
    ));
    if !in_old && !in_new {
        return fail(format!(
            "UDP port {port} not in udpTable or udpEndpointTable"
        ));
    }
    Ok(lines)
}

fn host_resources(c: &Ctx) -> Lines {
    let mut s = c.v2c()?;
    let v = s.get_one(&o(mib::HR_SYSTEM_UPTIME))?;
    want_type("hrSystemUptime.0", &v, "TimeTicks")?;
    let st = table(c, &mut s, &o(mib::HR_STORAGE_TABLE).child(&[1]).0)?;
    need_columns(
        "hrStorageTable",
        &st,
        &[
            (1, "INTEGER"),
            (2, "OID"),
            (3, "OCTET-STRING"),
            (4, "INTEGER"),
            (5, "INTEGER"),
            (6, "INTEGER"),
        ],
    )?;
    for ((i, size), (_, used)) in st[&5].iter().zip(&st[&6]) {
        if used.as_u64() > size.as_u64() {
            return fail(format!("hrStorage.{i:?}: used {used} above size {size}"));
        }
    }
    let run = table(c, &mut s, &o(mib::HR_SW_RUN_TABLE).child(&[1]).0)?;
    need_columns("hrSWRunTable", &run, &[(1, "INTEGER"), (2, "OCTET-STRING")])?;
    let inst = table(c, &mut s, &o(mib::HR_SW_INSTALLED_TABLE).child(&[1]).0)?;
    need_columns(
        "hrSWInstalledTable",
        &inst,
        &[(1, "INTEGER"), (2, "OCTET-STRING")],
    )?;
    let storage: Vec<String> = st[&3]
        .iter()
        .map(|(_, v)| {
            v.as_bytes()
                .map(String::from_utf8_lossy)
                .unwrap_or_default()
                .into_owned()
        })
        .collect();
    Ok(vec![
        format!("hrStorage: {}", storage.join(", ")),
        format!("hrSWRun: {} rows", run[&1].len()),
        format!("hrSWInstalled: {} rows", inst[&1].len()),
    ])
}

fn walk_next_bulk(c: &Ctx) -> Lines {
    let mut s = c.v2c()?;
    let root = o(&[1, 3, 6, 1, 2, 1, 1]);
    let a = walk(&mut s, &root, How::Next)?;
    let b = walk(&mut s, &root, How::Bulk(c.t.max_reps))?;
    let an: Vec<&Oid> = a.rows.iter().map(|(o, _)| o).collect();
    let bn: Vec<&Oid> = b.rows.iter().map(|(o, _)| o).collect();
    if an != bn {
        return fail(format!(
            "system by GetNext has {} objects, by GetBulk {}",
            an.len(),
            bn.len()
        ));
    }
    Ok(vec![format!(
        "system: {} objects in {} GetNext and {} GetBulk requests",
        an.len(),
        a.requests,
        b.requests
    )])
}

fn end_of_mib(c: &Ctx) -> Lines {
    let past = o(&[1, 3, 7]);
    let mut s = c.v2c()?;
    let p = s.get_next(std::slice::from_ref(&past))?;
    ok_status("getnext 1.3.7", &p)?;
    if p.varbinds != [(past.clone(), Value::EndOfMibView)] {
        return fail(format!("getnext 1.3.7: {:?}", p.varbinds));
    }
    let b = s.get_bulk(0, 3, std::slice::from_ref(&past))?;
    ok_status("getbulk 1.3.7", &b)?;
    if b.varbinds.is_empty() || b.varbinds.iter().any(|(_, v)| *v != Value::EndOfMibView) {
        return fail(format!("getbulk 1.3.7: {:?}", b.varbinds));
    }
    let mut lines = vec![format!(
        "v2c: endOfMibView by GetNext, {} by GetBulk",
        b.varbinds.len()
    )];
    match c.v1() {
        Ok(mut s1) => {
            let p = s1.get_next(std::slice::from_ref(&past))?;
            if p.error_status != status::NO_SUCH_NAME || p.error_index != 1 {
                return fail(format!(
                    "v1 getnext 1.3.7: {} at {}",
                    status::name(p.error_status),
                    p.error_index
                ));
            }
            lines.push("v1: noSuchName at 1".into());
        }
        Err(Error::Skip(_)) => lines.push("v1: skipped (--no-v1)".into()),
        Err(e) => return Err(e),
    }
    Ok(lines)
}

/// The names `GetNext` gives `n` times from `start`.
fn next_chain(s: &mut Session, start: &Oid, n: usize) -> Result<Vec<Oid>, Error> {
    let mut v = Vec::new();
    let mut at = start.clone();
    for _ in 0..n {
        let p = s.get_next(std::slice::from_ref(&at))?;
        ok_status("getnext", &p)?;
        let (name, val) = p
            .varbinds
            .into_iter()
            .next()
            .ok_or_else(|| Error::Check("empty".into()))?;
        if val == Value::EndOfMibView {
            break;
        }
        at = name.clone();
        v.push(name);
    }
    Ok(v)
}

fn getbulk(c: &Ctx) -> Lines {
    let mut s = c.v2c()?;
    let up = o(&[1, 3, 6, 1, 2, 1, 1, 3]);
    let descr = o(mib::IF_ENTRY).child(&[2]);
    let ty = o(mib::IF_ENTRY).child(&[3]);
    let p = s.get_bulk(1, 3, &[up.clone(), descr.clone(), ty.clone()])?;
    ok_status("getbulk 1 3", &p)?;
    let first = next_chain(&mut s, &up, 1)?;
    let d = next_chain(&mut s, &descr, 3)?;
    let t = next_chain(&mut s, &ty, 3)?;
    let mut want = first.clone();
    for r in 0..3 {
        want.extend(d.get(r).cloned());
        want.extend(t.get(r).cloned());
    }
    let got: Vec<Oid> = p.varbinds.iter().map(|(o, _)| o.clone()).collect();
    if got != want {
        return fail(format!(
            "non-repeaters 1, max-repetitions 3: {} bindings, not the {} GetNext gives",
            got.len(),
            want.len()
        ));
    }
    // max-repetitions 0: the non-repeaters only.
    let z = s.get_bulk(1, 0, &[up.clone(), descr.clone()])?;
    ok_status("getbulk 1 0", &z)?;
    if z.varbinds
        .iter()
        .map(|(o, _)| o.clone())
        .collect::<Vec<_>>()
        != first
    {
        return fail(format!("max-repetitions 0: {} bindings", z.varbinds.len()));
    }
    // More non-repeaters than bindings: each binding once.
    let m = s.get_bulk(5, 4, &[up.clone(), descr.clone()])?;
    ok_status("getbulk 5 4", &m)?;
    if m.varbinds.len() != 2 || m.varbinds[0].0 != first[0] || Some(&m.varbinds[1].0) != d.first() {
        return fail(format!(
            "non-repeaters 5 of 2: {} bindings",
            m.varbinds.len()
        ));
    }
    Ok(vec![format!(
        "1 non-repeater and 3 repetitions: {} bindings in GetNext's order; 0 repetitions; 5 non-repeaters of 2",
        got.len()
    )])
}

fn too_big(c: &Ctx) -> Lines {
    let u = c.user_at(Level::NoAuthNoPriv)?.clone();
    let mut s = c.v3(&u)?;
    let max = c.t.max_size;
    s.v3_state()?.max_size = max;
    let many = vec![o(mib::SYS_DESCR); 40];
    let p = s.get(&many)?;
    if p.error_status != status::TOO_BIG || p.error_index != 0 || !p.varbinds.is_empty() {
        return fail(format!(
            "40 x sysDescr.0 at msgMaxSize {max}: {} at {}, {} bindings (tooBig at 0 with none wanted)",
            status::name(p.error_status),
            p.error_index,
            p.varbinds.len()
        ));
    }
    if s.last_len > max as usize {
        return fail(format!("the tooBig answer is {} bytes", s.last_len));
    }
    let b = s.get_bulk(0, 100, &[o(mib::IF_ENTRY)])?;
    ok_status("getbulk 0 100", &b)?;
    if b.kind != PduKind::Response || b.varbinds.is_empty() || b.varbinds.len() >= 100 {
        return fail(format!(
            "getbulk at msgMaxSize {max}: {} bindings",
            b.varbinds.len()
        ));
    }
    if s.last_len > max as usize {
        return fail(format!("the GetBulk answer is {} bytes", s.last_len));
    }
    Ok(vec![
        format!("as {} at msgMaxSize {max}: tooBig with no bindings", u.name),
        format!(
            "GetBulk of 100 cut to {} bindings in {} bytes",
            b.varbinds.len(),
            s.last_len
        ),
    ])
}
