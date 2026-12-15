// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The storage service's `NETSTAT` views and `CHKCMNTRC`'s messages as
//! the diagnostics' rows.

use netdiag::model::{Connection, Neighbour, Trace};
use stg::tcp::PanelData;
use sysapi::netsts::Neighbor;

type Row = Vec<(String, String)>;

fn get<'a>(row: &'a [(String, String)], k: &str) -> &'a str {
    row.iter()
        .find(|(n, _)| n == k)
        .map_or("", |(_, v)| v.trim())
}

fn list<'a>(d: &'a PanelData, name: &str) -> &'a [Row] {
    d.1.iter()
        .find(|(n, _)| n == name)
        .map_or(&[], |(_, r)| r.as_slice())
}

/// The rows of a `CNN` (`prefix` `C`) or `CNN6` (`Z`) view, each with
/// its key for option 8.
pub fn connections(d: &PanelData, prefix: char) -> Vec<(Connection, String)> {
    let rows = d.1.iter().flat_map(|(_, r)| r.iter());
    rows.map(|r| {
        let f = |k: &str| get(r, &format!("{prefix}{k}")).to_string();
        let c = Connection {
            protocol: f("TYPE"),
            local: f("LADR"),
            local_port: f("LPORTN"),
            remote: f("RADR"),
            remote_port: f("RPORTN"),
            state: f("STATE"),
            user: f("USER"),
            job: String::new(),
            idle: f("IDLE"),
        };
        (c, f("KEY"))
    })
    .collect()
}

/// The first job of option 8's view, `number/user/name`.
pub fn first_job(d: &PanelData) -> Option<String> {
    let r = list(d, "JOBS").first()?;
    let (n, u, nbr) = (get(r, "JNAME"), get(r, "JUSER"), get(r, "JNBR"));
    (!n.is_empty()).then(|| format!("{nbr}/{u}/{n}"))
}

/// Whether the `NBR` view knew the line asked for.
pub fn line_ok(d: &PanelData) -> bool {
    get(&d.0, "LINEOK") == "1"
}

/// Whether the neighbour lists show an entry (as `QtocLstPhyIfcARPTbl`
/// does): resolved, resolving or failed, not multicast.
fn listed(n: &Neighbor) -> bool {
    n.nud != 0 && n.nud & 0x40 == 0 && n.addr.is_some()
}

fn entries(d: &PanelData) -> Vec<Neighbor> {
    list(d, "NBRS")
        .iter()
        .map(|r| Neighbor::from_row(r))
        .filter(listed)
        .collect()
}

/// The lines with neighbours, in order.
pub fn lines(d: &PanelData) -> Vec<String> {
    let mut v: Vec<String> = entries(d)
        .into_iter()
        .map(|n| n.line)
        .filter(|l| !l.is_empty())
        .collect();
    v.sort();
    v.dedup();
    v
}

/// The reachability as the page words it.
fn state(nud: u16) -> &'static str {
    match nud {
        s if s & 0x80 != 0 => "Permanent",
        s if s & 0x02 != 0 => "Complete",
        s if s & 0x04 != 0 => "Stale",
        s if s & 0x08 != 0 => "Delay",
        s if s & 0x10 != 0 => "Probe",
        s if s & 0x01 != 0 => "Incomplete",
        s if s & 0x20 != 0 => "Failed",
        _ => "Unknown",
    }
}

/// The neighbours of `line` (`*ALL`: every line).
pub fn neighbours(d: &PanelData, line: &str) -> Vec<Neighbour> {
    entries(d)
        .into_iter()
        .filter(|n| line == "*ALL" || n.line == line)
        .map(|n| {
            let mac: Vec<String> = n.lladdr.iter().map(|b| format!("{b:02X}")).collect();
            Neighbour {
                line: n.line.clone(),
                addr: n.addr.map(|a| a.to_string()).unwrap_or_default(),
                mac: mac.join(":"),
                state: state(n.nud).into(),
                kind: if n.router {
                    "Router"
                } else if n.nud & 0x80 != 0 {
                    "Static"
                } else {
                    "Dynamic"
                }
                .into(),
                age: n.age,
            }
        })
        .collect()
}

/// `CHKCMNTRC`'s `CPF39A5` lines: `Communications trace OBJ type TY is
/// STATUS.`
pub fn traces(text: &str) -> Vec<Trace> {
    text.lines()
        .filter_map(|l| {
            let rest = l.trim().strip_prefix("CPF39A5")?.trim();
            let rest = rest.strip_prefix("Communications trace ")?;
            let (obj, rest) = rest.split_once(" type ")?;
            let (ty, status) = rest.split_once(" is ")?;
            Some(Trace {
                line: obj.trim().to_string(),
                kind: ty.trim().to_string(),
                status: status.trim().trim_end_matches('.').to_string(),
            })
        })
        .collect()
}
