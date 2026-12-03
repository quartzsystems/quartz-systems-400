// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `/snmp/com`: the communities; `/snmp/com/add` (`ADDCOMSNMP`),
//! `/snmp/com/<n>` a community's values (`CHGCOMSNMP`) and
//! `/snmp/com/<n>/confirm` its removal (`RMVCOMSNMP`).

use qsweb::html::esc;
use qsweb::http::{Form, Response};
use qsweb::partials::{
    Button, Cell, Col, List, Prop, PropGroup, actions, buttons, form, input, list_table, mono,
    props_table,
};
use snmp::config::community::{ComAccess, Manager};
use snmp::config::{Community, Inherit};

use super::{GROUP, change, hint, index, page, snmp_tabs, view, yes, yn};
use crate::env::snmp::Change;
use crate::routes::Rq;
use crate::routes::common::{Confirm, confirm_in, pick, strings};

/// Manager rows on the form.
const ROWS: usize = 4;

/// The managers a community answers, `*ANY` for every one.
fn managers(c: &Community) -> String {
    if c.managers.is_empty() {
        "*ANY".into()
    } else {
        c.managers
            .iter()
            .map(|m| format!("{} {}", m.address, m.mask))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Route `/snmp/com/...`.
pub fn route(rq: &Rq<'_>, rest: &[&str]) -> Response {
    let v = match view(rq) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let all = v.config.communities;
    match rest {
        [] => list(rq, &all),
        ["add"] => edit(rq, None, ""),
        [n, more @ ..] => {
            let Some(c) = index(n, all.len()).map(|i| &all[i]) else {
                return rq.not_found(&format!("community {n}"));
            };
            match more {
                [] => edit(rq, Some(c), &format!("/snmp/com/{n}")),
                ["confirm"] => remove(rq, c),
                _ => rq.not_found(&format!("community {n}")),
            }
        }
    }
}

fn list(rq: &Rq<'_>, all: &[Community]) -> Response {
    if rq.post() {
        if rq.form().has("add") {
            return rq.redirect("/snmp/com/add");
        }
        return rq.redirect("/snmp/com");
    }
    let rows = all
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let u = |t: &str| rq.ctx.url(&format!("/snmp/com/{i}{t}"));
            vec![
                Cell::act(actions(&[(u(""), "Properties"), (u("/confirm"), "Remove")])),
                Cell::mono(&c.name),
                Cell::text(yes(c.ascii)),
                Cell::mono(&managers(c)),
                Cell::mono(c.access.keyword()),
                Cell::mono(c.log_set.keyword()),
                Cell::mono(c.log_get.keyword()),
            ]
        })
        .collect();
    let list = List {
        cols: [
            "Actions",
            "Community",
            "ASCII",
            "Managers",
            "Object access",
            "Log sets",
            "Log gets",
        ]
        .iter()
        .map(|l| Col::plain(l))
        .collect(),
        rows,
        empty: "No communities are defined; SNMPv1 and SNMPv2c requests are refused.".into(),
        keep: Vec::new(),
    };
    let body = format!(
        "{}{}{}",
        snmp_tabs(rq, 2),
        list_table(&list),
        form(
            &rq.ctx,
            "",
            &buttons(&[
                Button::new("add", "Add community..."),
                Button::new("refresh", "Refresh"),
            ])
        )
    );
    page(
        rq,
        &["Communities"],
        "SNMP communities",
        body,
        "snmpcom",
        true,
    )
}

/// The community the form describes, over `base`.
fn posted(f: &Form, base: Option<&Community>) -> Community {
    let mut c = base
        .cloned()
        .unwrap_or_else(|| Community::new(f.str("name").trim(), f.str("ascii") != "*NO"));
    c.managers = (0..ROWS)
        .map(|i| Manager {
            address: f.str(&format!("a{i}")).trim().to_string(),
            mask: f.str(&format!("m{i}")).trim().to_string(),
        })
        .filter(|m| !m.address.is_empty())
        .map(|mut m| {
            if m.mask.is_empty() {
                m.mask = if m.address.contains(':') {
                    "FFFF:FFFF:FFFF:FFFF:FFFF:FFFF:FFFF:FFFF".into()
                } else {
                    "255.255.255.255".into()
                };
            }
            m
        })
        .collect();
    c.access = ComAccess::parse(f.str("objacc")).unwrap_or_default();
    c.log_set = Inherit::parse(f.str("logset")).unwrap_or_default();
    c.log_get = Inherit::parse(f.str("logget")).unwrap_or_default();
    c
}

fn rows(c: &Community, add: bool) -> Vec<Prop> {
    let inherit =
        |name: &str, v: Inherit| pick(name, &strings(&["*SNMPATR", "*YES", "*NO"]), v.keyword());
    let mut rows = if add {
        vec![
            Prop::new("Community", input("name", &c.name, 40)).required(),
            Prop::new(
                "Translate to ASCII",
                format!(
                    "{}{}",
                    yn("ascii", c.ascii),
                    hint("*YES: managers send the name in ASCII")
                ),
            ),
        ]
    } else {
        vec![
            Prop::new("Community", mono(&c.name)),
            Prop::new("Translate to ASCII", esc(yes(c.ascii))),
        ]
    };
    for i in 0..ROWS.max(c.managers.len()) {
        let m = c.managers.get(i);
        rows.push(Prop::new(
            &format!("Manager {}", i + 1),
            format!(
                "{} {}{}",
                input(&format!("a{i}"), m.map_or("", |m| &m.address), 39),
                input(&format!("m{i}"), m.map_or("", |m| &m.mask), 39),
                if i == 0 {
                    hint("address and mask; none: any manager")
                } else {
                    String::new()
                }
            ),
        ));
    }
    rows.push(Prop::new(
        "Object access",
        format!(
            "{}{}",
            pick(
                "objacc",
                &strings(&["*SNMPATR", "*READ", "*WRITE", "*NONE"]),
                c.access.keyword()
            ),
            hint("*SNMPATR: the attributes' object access")
        ),
    ));
    rows.push(Prop::new("Log set requests", inherit("logset", c.log_set)));
    rows.push(Prop::new("Log get requests", inherit("logget", c.log_get)));
    rows
}

fn form_page(rq: &Rq<'_>, c: Option<&Community>, typed: Option<&Community>) -> Response {
    let blank = Community::new("", true);
    let add = c.is_none();
    let shown = typed.or(c).unwrap_or(&blank);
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
            props_table(
                rq.ctx.product,
                &[PropGroup {
                    title: None,
                    rows: rows(shown, add),
                }],
                true
            ),
            buttons(&bs)
        ),
    );
    let title = match c {
        None => "Add SNMP community".to_string(),
        Some(c) => format!("Community {}", c.name),
    };
    page(rq, &["Communities", &title], &title, body, "snmpcom", false)
}

/// The Add form or a community's values (`here` its route), and their
/// posts.
fn edit(rq: &Rq<'_>, c: Option<&Community>, here: &str) -> Response {
    if !rq.post() {
        return form_page(rq, c, None);
    }
    let f = rq.form();
    if f.has("cancel") {
        return rq.redirect("/snmp/com");
    }
    let to = posted(&f, c);
    let (ch, function) = if c.is_some() {
        (Change::ChangeCommunity(to.clone()), "Change SNMP community")
    } else {
        (Change::AddCommunity(to.clone()), "Add SNMP community")
    };
    let back = match c {
        Some(_) if f.has("apply") => here.to_string(),
        _ => "/snmp/com".to_string(),
    };
    match change(rq, &ch, function, "Communities", &back) {
        Ok(r) => r,
        Err(m) => {
            rq.flash(m);
            form_page(rq, c, Some(&to))
        }
    }
}

fn remove(rq: &Rq<'_>, c: &Community) -> Response {
    let ch = Change::RemoveCommunity {
        name: c.name.clone(),
        ascii: c.ascii,
    };
    if rq.post() {
        if rq.form().has("cancel") {
            return rq.redirect("/snmp/com");
        }
        return match change(rq, &ch, "Remove SNMP community", "Communities", "/snmp/com") {
            Ok(r) => r,
            Err(m) => rq.done("/snmp/com", m),
        };
    }
    confirm_in(
        rq,
        GROUP,
        &Confirm {
            what: "Remove SNMP Community",
            crumb: &["SNMP", "Communities"],
            sentence: "Managers using the community can no longer reach the agent with it; the agent reads the change at once. Press OK to remove the community listed below, or Cancel to return.".into(),
            cols: &["Community", "Managers", "Object access"],
            rows: vec![vec![
                mono(&c.name),
                mono(&managers(c)),
                mono(c.access.keyword()),
            ]],
            options: String::new(),
            command: ch.command().text(),
        },
    )
}
