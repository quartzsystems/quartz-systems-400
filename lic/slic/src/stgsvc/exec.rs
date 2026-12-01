// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Console commands run in the service on a job's behalf: the object,
//! storage, database and ILE build commands. `slic` keeps its own; the
//! job keeps calls and the debugger.

use crate::ipl::system::System;
use crate::procs::svcjob::LOCAL;
use crate::svc;

/// Run one line; its output and whether it ended in error.
pub fn run_checked(system: &mut System, line: &str) -> (String, bool) {
    system.svc.failed = false;
    let text = run(system, line);
    (text, std::mem::take(&mut system.svc.failed))
}

/// Run one line; its output.
pub fn run(system: &mut System, line: &str) -> String {
    answer(system, line).unwrap_or_else(|e| {
        system.svc.failed = true;
        e
    })
}

/// Run one line; its output, `Err` when one of the words answered here
/// failed (the console's own set the flag in `svc::reply`).
fn answer(system: &mut System, line: &str) -> svc::Out {
    if let Some(reply) = svc::db::intercept(system, line) {
        return Ok(reply);
    }
    let word = line.split_whitespace().next().unwrap_or("");
    if word == "hw" {
        // The table is the hardware resource service's, here as in slic.
        return hwrsrc::client::table(true)
            .map(|t| t.dump())
            .map_err(|e| format!("CPF9898 hardware resource service: {e}\n"));
    }
    if LOCAL.contains(&word) {
        return Err(format!(
            "{word} is answered by the console, not the storage service\n"
        ));
    }
    let p = wm::cmd::Params::parse(line);
    let reset = p.upper("RESET").is_some_and(|r| r == "*YES");
    Ok(match word {
        "wrkactjob" => {
            let view = p.upper("VIEW").unwrap_or_else(|| "1".into());
            super::stats::wrkactjob(system, &view)
        }
        "wrksyssts" => super::stats::wrksyssts(system, reset),
        "wrkdsksts" => super::stats::wrkdsksts(system, reset),
        "wrksysact" => {
            super::stats::performance_tools(system).map_err(svc::err_line)?;
            super::stats::wrksysact(system)
        }
        "wmstats" => system.stats.report(),
        "dbgstall" if system.boot.svc => dbgstall(&p),
        "stgstat" => super::census::report(system),
        "tcp" => super::tcp::console(system, line)?,
        "dsplog" => super::hist::dsplog(system, &p).map_err(svc::err_line)?,
        _ => svc::reply(system, line),
    })
}

/// `dbgstall REQ(name) MS(n) [COUNT(n)]`: the slow request fault point
/// (dev builds). `MS(0)` disarms it.
fn dbgstall(p: &wm::cmd::Params) -> String {
    let req = p.kw("REQ").unwrap_or_default();
    let ms: u64 = p.kw("MS").and_then(|m| m.parse().ok()).unwrap_or(0);
    let count: u32 = p.kw("COUNT").and_then(|c| c.parse().ok()).unwrap_or(1);
    if req.is_empty() {
        return "dbgstall REQ(name|IFSDEV) MS(n) [COUNT(n)]\n".into();
    }
    let count = if ms == 0 { 0 } else { count };
    super::stall::arm(req, std::time::Duration::from_millis(ms), count);
    format!("fault point: {count} {req} request(s) wait {ms} ms\n")
}
