// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `/snmp/trap`: the managers the agent sends traps to (`CHGSNMPA
//! TRPMGR`) and the trap manager on this system (`LCLTRPMGR`);
//! `/snmp/trap/add`, `/snmp/trap/<n>` and `/snmp/trap/<n>/confirm` add,
//! change and remove a manager, `/snmp/trap/local` changes the local
//! trap manager. Each is `CHGSNMPA` with the whole list.

use qsweb::html::esc;
use qsweb::http::{Form, Response};
use qsweb::partials::{
    Button, Cell, Col, List, Prop, PropGroup, actions, buttons, form, input, list_table, mono,
    props_table,
};
use snmp::config::Attributes;
use snmp::config::attrs::{LocalTrapManager, TrapKind, TrapManager};

use super::{GROUP, change, hint, index, page, snmp_tabs, view, yes, yn};
use crate::env::snmp::Change;
use crate::routes::Rq;
use crate::routes::common::{Confirm, confirm_in, pick, strings};

const KINDS: &[&str] = &["*TRAPV1", "*TRAPV3", "*INFORMV3"];

/// Route `/snmp/trap/...`.
pub fn route(rq: &Rq<'_>, rest: &[&str]) -> Response {
    let v = match view(rq) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let a = v.config.attrs;
    match rest {
        [] => list(rq, &a),
        ["local"] => local(rq, &a),
        ["add"] => edit(rq, &a, None, ""),
        [n, more @ ..] => {
            let Some(i) = index(n, a.trap_managers.len()) else {
                return rq.not_found(&format!("trap manager {n}"));
            };
            match more {
                [] => edit(rq, &a, Some(i), &format!("/snmp/trap/{n}")),
                ["confirm"] => remove(rq, &a, i),
                _ => rq.not_found(&format!("trap manager {n}")),
            }
        }
    }
}

fn local_group(l: &LocalTrapManager) -> PropGroup {
    PropGroup {
        title: Some("Trap manager on this system".into()),
        rows: vec![
            Prop::new("Start with the agent", esc(yes(l.start))),
            Prop::new("Forward traps received", esc(yes(l.forward))),
            Prop::new("SNMPv3 user", mono(l.user.as_deref().unwrap_or("*NONE"))),
            Prop::new(
                "Inform address",
                mono(l.inform_address.as_deref().unwrap_or("*NONE")),
            ),
        ],
    }
}

fn list(rq: &Rq<'_>, a: &Attributes) -> Response {
    if rq.post() {
        let f = rq.form();
        if f.has("add") {
            return rq.redirect("/snmp/trap/add");
        }
        if f.has("local") {
            return rq.redirect("/snmp/trap/local");
        }
        return rq.redirect("/snmp/trap");
    }
    let rows = a
        .trap_managers
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let l = |s: &str| rq.ctx.url(&format!("/snmp/trap/{i}{s}"));
            vec![
                Cell::act(actions(&[(l(""), "Properties"), (l("/confirm"), "Remove")])),
                Cell::mono(&t.address),
                Cell::mono(&t.mask),
                Cell::mono(t.kind.keyword()),
                Cell::mono(&t.name),
                Cell::text(if t.kind.v3() { "-" } else { yes(t.ascii) }),
            ]
        })
        .collect();
    let list = List {
        cols: [
            "Actions",
            "Address",
            "Mask",
            "Type",
            "Community or user",
            "ASCII",
        ]
        .iter()
        .map(|l| Col::plain(l))
        .collect(),
        rows,
        empty: "Traps are sent to no manager.".into(),
        keep: Vec::new(),
    };
    let body = format!(
        "{}{}{}{}",
        snmp_tabs(rq, 5),
        list_table(&list),
        props_table(rq.ctx.product, &[local_group(&a.local_trap_manager)], true),
        form(
            &rq.ctx,
            "",
            &buttons(&[
                Button::new("add", "Add trap manager..."),
                Button::new("local", "Local trap manager..."),
                Button::new("refresh", "Refresh"),
            ])
        )
    );
    page(
        rq,
        &["Trap managers"],
        "SNMP trap managers",
        body,
        "snmptrap",
        true,
    )
}

/// The manager the form describes.
fn posted(f: &Form) -> TrapManager {
    let t = |k: &str| f.str(k).trim().to_string();
    let address = t("address");
    let mask = match t("mask") {
        m if !m.is_empty() => m,
        _ if address.contains(':') => "FFFF:FFFF:FFFF:FFFF:FFFF:FFFF:FFFF:FFFF".into(),
        _ => "255.255.255.255".into(),
    };
    TrapManager {
        address,
        mask,
        name: t("name"),
        ascii: f.str("ascii") != "*NO",
        kind: TrapKind::parse(f.str("kind")).unwrap_or_default(),
    }
}

fn form_page(rq: &Rq<'_>, title: &str, t: &TrapManager, add: bool) -> Response {
    let rows = vec![
        Prop::new("Address", input("address", &t.address, 39)).required(),
        Prop::new(
            "Mask",
            format!(
                "{}{}",
                input("mask", &t.mask, 39),
                hint("blank: this address only")
            ),
        ),
        Prop::new(
            "Type",
            format!(
                "{}{}",
                pick("kind", &strings(KINDS), t.kind.keyword()),
                hint("*TRAPV1 with a community; SNMPv3 traps and informs as a user")
            ),
        ),
        Prop::new("Community or user", input("name", &t.name, 40)).required(),
        Prop::new(
            "Translate to ASCII",
            format!("{}{}", yn("ascii", t.ascii), hint("for a community")),
        ),
    ];
    let bs = if add {
        vec![Button::new("ok", "OK"), Button::new("cancel", "Cancel")]
    } else {
        vec![
            Button::new("apply", "Apply"),
            Button::new("ok", "OK"),
            Button::new("cancel", "Cancel"),
        ]
    };
    let body = form(
        &rq.ctx,
        "",
        &format!(
            "{}{}",
            props_table(rq.ctx.product, &[PropGroup { title: None, rows }], true),
            buttons(&bs)
        ),
    );
    page(
        rq,
        &["Trap managers", title],
        title,
        body,
        "snmptrap",
        false,
    )
}

/// `CHGSNMPA` with `a`; the form `retry` again on a refusal.
fn apply(
    rq: &Rq<'_>,
    a: Attributes,
    function: &str,
    back: &str,
    retry: impl FnOnce() -> Response,
) -> Response {
    match change(
        rq,
        &Change::Attributes(Box::new(a)),
        function,
        "Trap managers",
        back,
    ) {
        Ok(r) => r,
        Err(m) => {
            rq.flash(m);
            retry()
        }
    }
}

/// The Add form (`i` none) or a manager's values (`here` its route),
/// and their posts.
fn edit(rq: &Rq<'_>, a: &Attributes, i: Option<usize>, here: &str) -> Response {
    let title = match i {
        None => "Add trap manager".to_string(),
        Some(i) => format!("Trap manager {}", a.trap_managers[i].address),
    };
    if !rq.post() {
        let blank = TrapManager {
            address: String::new(),
            mask: String::new(),
            name: String::new(),
            ascii: true,
            kind: TrapKind::TrapV1,
        };
        let t = i.map_or(&blank, |i| &a.trap_managers[i]);
        return form_page(rq, &title, t, i.is_none());
    }
    let f = rq.form();
    if f.has("cancel") {
        return rq.redirect("/snmp/trap");
    }
    let t = posted(&f);
    let mut to = a.clone();
    match i {
        Some(i) => to.trap_managers[i] = t.clone(),
        None => to.trap_managers.push(t.clone()),
    }
    let back = match i {
        Some(_) if f.has("apply") => here.to_string(),
        _ => "/snmp/trap".to_string(),
    };
    let function = if i.is_some() {
        "Change trap manager"
    } else {
        "Add trap manager"
    };
    apply(rq, to, function, &back, || {
        form_page(rq, &title, &t, i.is_none())
    })
}

fn remove(rq: &Rq<'_>, a: &Attributes, i: usize) -> Response {
    let t = &a.trap_managers[i];
    let mut to = a.clone();
    to.trap_managers.remove(i);
    if rq.post() {
        if rq.form().has("cancel") {
            return rq.redirect("/snmp/trap");
        }
        return apply(rq, to, "Remove trap manager", "/snmp/trap", || {
            rq.redirect("/snmp/trap")
        });
    }
    confirm_in(
        rq,
        GROUP,
        &Confirm {
            what: "Remove Trap Manager",
            crumb: &["SNMP", "Trap managers"],
            sentence: "The agent no longer sends traps to the manager. Press OK to remove the trap manager listed below, or Cancel to return.".into(),
            cols: &["Address", "Mask", "Type", "Community or user"],
            rows: vec![vec![
                mono(&t.address),
                mono(&t.mask),
                mono(t.kind.keyword()),
                mono(&t.name),
            ]],
            options: String::new(),
            command: Change::Attributes(Box::new(to.clone())).command().text(),
        },
    )
}

fn local_form(rq: &Rq<'_>, l: &LocalTrapManager) -> Response {
    let rows = vec![
        Prop::new(
            "Start with the agent",
            format!(
                "{}{}",
                yn("start", l.start),
                hint("STRTCPSVR SERVER(*SNMP) starts it too")
            ),
        ),
        Prop::new(
            "Forward traps received",
            format!(
                "{}{}",
                yn("forward", l.forward),
                hint("to the agent's trap managers")
            ),
        ),
        Prop::new(
            "SNMPv3 user",
            format!(
                "{}{}",
                input("user", l.user.as_deref().unwrap_or(""), 32),
                hint("the user SNMPv3 traps are received as; blank: none")
            ),
        ),
        Prop::new(
            "Inform address",
            format!(
                "{}{}",
                input("inform", l.inform_address.as_deref().unwrap_or(""), 39),
                hint("where informs reach it; blank: none")
            ),
        ),
    ];
    let body = form(
        &rq.ctx,
        "",
        &format!(
            "{}{}",
            props_table(rq.ctx.product, &[PropGroup { title: None, rows }], true),
            buttons(&[Button::new("ok", "OK"), Button::new("cancel", "Cancel")])
        ),
    );
    let title = "Local trap manager";
    page(
        rq,
        &["Trap managers", title],
        title,
        body,
        "snmptrap",
        false,
    )
}

/// `/snmp/trap/local` and its posts.
fn local(rq: &Rq<'_>, a: &Attributes) -> Response {
    if !rq.post() {
        return local_form(rq, &a.local_trap_manager);
    }
    let f = rq.form();
    if f.has("cancel") {
        return rq.redirect("/snmp/trap");
    }
    let opt = |k: &str| {
        let t = f.str(k).trim();
        (!t.is_empty() && !t.eq_ignore_ascii_case("*NONE")).then(|| t.to_string())
    };
    let l = LocalTrapManager {
        start: f.str("start") == "*YES",
        forward: f.str("forward") == "*YES",
        user: opt("user"),
        inform_address: opt("inform"),
    };
    let mut to = a.clone();
    to.local_trap_manager = l.clone();
    apply(rq, to, "Change local trap manager", "/snmp/trap", || {
        local_form(rq, &l)
    })
}
