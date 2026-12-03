// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SNMP, in the Network group: `/snmp` (the agent and the trap manager:
//! Start, End), `/snmp/attrs` (`CHGSNMPA`), `/snmp/com` (communities),
//! `/snmp/usr` (`SNMPv3` users), `/snmp/vacm` (VACM rules) and
//! `/snmp/trap` (the trap managers and the local trap manager). Every
//! read and change goes through [`crate::env::snmp::SnmpAdmin`] as the
//! user; a change is the configuration command itself, so its checks,
//! messages and authority (`*IOSYSCFG`) are the command's. Navigator
//! checks `*IOSYSCFG` first before a change.

mod attrs;
mod com;
mod status;
mod trap;
mod usr;
mod vacm;

use qsweb::html::esc;
use qsweb::http::Response;
use qsweb::msg::Message;
use qsweb::partials::tabs;

use super::Rq;
use crate::env::snmp::{AdminError, Change, ErrorKind, View, done, message};
use crate::env::{Need, Target};

/// The tree's group.
const GROUP: &str = "Network";

/// The tree's item.
const ITEM: &str = "/snmp";

/// Route `segs` (the path's segments, `snmp` first).
pub fn route(rq: &Rq<'_>, segs: &[&str]) -> Response {
    match segs {
        ["snmp"] => status::show(rq),
        ["snmp", "agent" | "trpmgr", "confirm"] => status::act(rq, segs[1] == "agent"),
        ["snmp", "attrs"] => attrs::route(rq),
        ["snmp", "com", rest @ ..] => com::route(rq, rest),
        ["snmp", "usr", rest @ ..] => usr::route(rq, rest),
        ["snmp", "vacm", rest @ ..] => vacm::route(rq, rest),
        ["snmp", "trap", rest @ ..] => trap::route(rq, rest),
        _ => rq.not_found(&segs.join("/")),
    }
}

/// A page of the Network group, below SNMP.
fn page(rq: &Rq<'_>, crumb: &[&str], h1: &str, body: String, help: &str, item: bool) -> Response {
    let mut c = vec!["SNMP"];
    c.extend_from_slice(crumb);
    super::common::group_page(rq, GROUP, &c, h1, None, body, help, item.then_some(ITEM))
}

/// The SNMP tabs, `current` bold.
fn snmp_tabs(rq: &Rq<'_>, current: usize) -> String {
    tabs(
        &[
            ("Status", rq.ctx.url("/snmp")),
            ("Attributes", rq.ctx.url("/snmp/attrs")),
            ("Communities", rq.ctx.url("/snmp/com")),
            ("Users", rq.ctx.url("/snmp/usr")),
            ("VACM rules", rq.ctx.url("/snmp/vacm")),
            ("Trap managers", rq.ctx.url("/snmp/trap")),
        ],
        current,
    )
}

/// What a refused action named.
fn target(cmd: &str) -> Target {
    let mut t = Target::obj("QSYS", cmd, "*CMD");
    t.shown = cmd.to_string();
    t
}

/// Check `*IOSYSCFG`, which every command here needs.
fn need(rq: &Rq<'_>, function: &str, cmd: &str, crumb: &str) -> Result<(), Response> {
    rq.require(
        Need::IoSysCfg,
        function,
        &target(cmd),
        &[GROUP, "SNMP", crumb],
    )
}

/// A refusal: the Not authorized page when it is about authority,
/// else `back` with its message waiting.
fn fail(rq: &Rq<'_>, e: &AdminError, function: &str, cmd: &str, back: &str) -> Response {
    if e.kind == ErrorKind::NotAuthorized {
        return rq.refuse(
            message(e),
            Need::IoSysCfg,
            function,
            &target(cmd),
            &[GROUP, "SNMP"],
        );
    }
    rq.done(back, message(e))
}

/// The configuration and the jobs, or the page that says why not.
fn view(rq: &Rq<'_>) -> Result<View, Response> {
    rq.env()
        .snmp
        .read(rq.user())
        .map_err(|e| fail(rq, &e, "SNMP", "CHGSNMPA", "/home"))
}

/// Make `change` as the user. `Ok` is the page to go to; `Err` the
/// refusal's message, for the form to show again with what was typed.
fn change(
    rq: &Rq<'_>,
    c: &Change,
    function: &str,
    crumb: &str,
    back: &str,
) -> Result<Response, Message> {
    let cmd = c.command().verb.name();
    if let Err(r) = need(rq, function, cmd, crumb) {
        return Ok(r);
    }
    match rq.env().snmp.change(rq.user(), c) {
        Ok(d) => Ok(rq.done(back, done(&d))),
        Err(e) if e.kind == ErrorKind::NotAuthorized => Ok(fail(rq, &e, function, cmd, back)),
        Err(e) => Err(message(&e)),
    }
}

/// `*YES` or `*NO`.
fn yes(b: bool) -> &'static str {
    if b { "*YES" } else { "*NO" }
}

/// A `*YES`/`*NO` choice.
fn yn(name: &str, b: bool) -> String {
    super::common::pick(name, &super::common::strings(&["*NO", "*YES"]), yes(b))
}

/// A grey hint after a field.
fn hint(h: &str) -> String {
    format!(" <span class=\"small grey\">{}</span>", esc(h))
}

/// A password field, never filled.
fn password(name: &str) -> String {
    format!(
        "<input type=\"password\" name=\"{}\" size=\"30\">",
        esc(name)
    )
}

/// A time as the user's job shows it; blank for none.
fn when(rq: &Rq<'_>, secs: u64) -> String {
    if secs == 0 {
        String::new()
    } else {
        rq.when(secs)
    }
}

/// A list item's index in a path segment, if in range.
fn index(seg: &str, len: usize) -> Option<usize> {
    seg.parse::<usize>().ok().filter(|i| *i < len)
}
