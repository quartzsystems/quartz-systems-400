// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `snmptest bench`: GETs a second and the time of a whole walk, one
//! request at a time.

use std::time::Instant;

use crate::Error;
use crate::client::{How, Session, walk};
use crate::wire::{Oid, mib};

/// Runs the bench over `s`: one line a measurement.
pub fn run(
    s: &mut Session,
    requests: u32,
    root: &Oid,
    max_reps: i64,
) -> Result<Vec<String>, Error> {
    let mut lines = Vec::new();
    let descr = Oid::new(mib::SYS_DESCR);
    s.get_one(&descr)?;
    let t0 = Instant::now();
    for _ in 0..requests {
        s.get_one(&descr)?;
    }
    let e = t0.elapsed().as_secs_f64();
    lines.push(format!(
        "get: {requests} GETs of sysDescr.0 in {e:.2} s, {:.0} a second, {:.3} ms each",
        f64::from(requests) / e,
        e * 1000.0 / f64::from(requests).max(1.0)
    ));
    for how in [How::Next, How::Bulk(max_reps)] {
        let t0 = Instant::now();
        let w = walk(s, root, how)?;
        let e = t0.elapsed().as_secs_f64();
        let name = match how {
            How::Next => "GetNext".to_string(),
            How::Bulk(n) => format!("GetBulk {n}"),
        };
        lines.push(format!(
            "walk {root} by {name}: {} objects, {} requests, {e:.2} s, {:.0} objects a second",
            w.rows.len(),
            w.requests,
            w.rows.len() as f64 / e
        ));
    }
    Ok(lines)
}
