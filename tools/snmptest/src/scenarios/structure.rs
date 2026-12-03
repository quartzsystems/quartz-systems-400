// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The structure suite: a walk compared with a recorded one by objects and
//! types (`crate::structure`).

use super::{Ctx, Lines, Scenario};
use crate::Error;
use crate::client::{How, walk};
use crate::error::{fail, skip};
use crate::structure::{Structure, compare};
use crate::target::Suite;

/// The structure suite.
pub const LIST: [Scenario; 1] = [Scenario {
    name: "structure",
    suite: Suite::Structure,
    run: structure,
}];

fn structure(c: &Ctx) -> Lines {
    let Some(path) = &c.t.record else {
        return skip("no --record");
    };
    let text = std::fs::read_to_string(path)
        .map_err(|e| Error::Usage(format!("{}: {e}", path.display())))?;
    let rec = Structure::parse(&text)?;
    let mut s = c.v2c()?;
    let w = walk(&mut s, &c.t.root, How::Bulk(c.t.max_reps))?;
    let mut live = Structure {
        entries: rec.entries.clone(),
        ..Structure::default()
    };
    live.add(&w.rows);
    let d = compare(&rec, &live, &c.t.ignore);
    let mut lines = vec![format!(
        "{} objects walked, {} in the record, {} in the walk",
        w.rows.len(),
        rec.objects.len(),
        live.objects.len()
    )];
    for o in &d.extra {
        lines.push(format!("extra {o}"));
    }
    if !d.missing.is_empty() || !d.types.is_empty() {
        let mut why: Vec<String> = d.missing.iter().map(|o| format!("missing {o}")).collect();
        why.extend(
            d.types
                .iter()
                .map(|(o, r, l)| format!("{o} is {l}, recorded {r}")),
        );
        return fail(format!("{} differences: {}", why.len(), why.join("; ")));
    }
    Ok(lines)
}
