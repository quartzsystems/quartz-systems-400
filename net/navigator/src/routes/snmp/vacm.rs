// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `/snmp/vacm`: the VACM rules, which say what `SNMPv3` users may see;
//! `/snmp/vacm/add` (`ADDVACSNMP`), `/snmp/vacm/<n>` a rule's values
//! (`CHGVACSNMP`) and `/snmp/vacm/<n>/confirm` its removal
//! (`RMVVACSNMP`).

use qsweb::http::{Form, Response};
use qsweb::partials::{
    Button, Cell, Col, List, Prop, PropGroup, actions, buttons, form, input, list_table, mono,
    props_table,
};
use snmp::config::Rule;
use snmp::config::rule::{Object, RuleAccess, Views};

use super::{GROUP, change, hint, index, page, snmp_tabs, view};
use crate::env::snmp::{AdminError, Change, message};
use crate::routes::Rq;
use crate::routes::common::{Confirm, confirm_in, pick, strings};

const VIEWS: &[&str] = &[
    "*ALL",
    "*READ",
    "*WRITE",
    "*NOTIFY",
    "*READ *WRITE",
    "*READ *NOTIFY",
    "*WRITE *NOTIFY",
];

fn objects(r: &Rule) -> String {
    if r.objects.is_empty() {
        "*ALL".into()
    } else {
        r.objects
            .iter()
            .map(Object::keyword)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn users(r: &Rule) -> String {
    if r.users.is_empty() {
        "*ALL".into()
    } else {
        r.users.join(" ")
    }
}

/// Route `/snmp/vacm/...`.
pub fn route(rq: &Rq<'_>, rest: &[&str]) -> Response {
    let v = match view(rq) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let all = v.config.rules;
    match rest {
        [] => list(rq, &all),
        ["add"] => edit(rq, None, ""),
        [n, more @ ..] => {
            let Some(r) = index(n, all.len()).map(|i| &all[i]) else {
                return rq.not_found(&format!("VACM rule {n}"));
            };
            match more {
                [] => edit(rq, Some(r), &format!("/snmp/vacm/{n}")),
                ["confirm"] => remove(rq, r),
                _ => rq.not_found(&format!("VACM rule {n}")),
            }
        }
    }
}

fn list(rq: &Rq<'_>, all: &[Rule]) -> Response {
    if rq.post() {
        if rq.form().has("add") {
            return rq.redirect("/snmp/vacm/add");
        }
        return rq.redirect("/snmp/vacm");
    }
    let rows = all
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let l = |t: &str| rq.ctx.url(&format!("/snmp/vacm/{i}{t}"));
            vec![
                Cell::act(actions(&[(l(""), "Properties"), (l("/confirm"), "Remove")])),
                Cell::mono(&r.name),
                Cell::mono(r.access.keyword()),
                Cell::mono(&r.views.keyword()),
                Cell::mono(&objects(r)),
                Cell::mono(&users(r)),
            ]
        })
        .collect();
    let list = List {
        cols: ["Actions", "Rule", "Access", "Views", "Objects", "Users"]
            .iter()
            .map(|l| Col::plain(l))
            .collect(),
        rows,
        empty: "No VACM rules are defined; SNMPv3 users see nothing.".into(),
        keep: Vec::new(),
    };
    let body = format!(
        "{}{}{}",
        snmp_tabs(rq, 4),
        list_table(&list),
        form(
            &rq.ctx,
            "",
            &buttons(&[
                Button::new("add", "Add rule..."),
                Button::new("refresh", "Refresh"),
            ])
        )
    );
    page(
        rq,
        &["VACM rules"],
        "SNMP VACM rules",
        body,
        "snmpvacm",
        true,
    )
}

/// The rule the form describes, over `base`.
fn posted(f: &Form, base: Option<&Rule>) -> Result<Rule, AdminError> {
    let mut r = base
        .cloned()
        .unwrap_or_else(|| Rule::new(f.str("name").trim()));
    r.access = RuleAccess::parse(f.str("acctype")).unwrap_or(RuleAccess::Include);
    let v: Vec<&str> = f.str("viewtype").split_whitespace().collect();
    r.views = Views::parse(&v).unwrap_or(Views::ALL);
    let words = |k: &str| -> Vec<String> {
        f.str(k)
            .split([' ', ','])
            .filter(|w| !w.is_empty() && !w.eq_ignore_ascii_case("*ALL"))
            .map(ToString::to_string)
            .collect()
    };
    r.objects = words("objid")
        .iter()
        .map(|o| Object::parse(o).map_err(|e| AdminError::of_refusal(&e)))
        .collect::<Result<_, _>>()?;
    r.users = words("usrname");
    Ok(r)
}

fn rows(r: &Rule, add: bool) -> Vec<Prop> {
    vec![
        if add {
            Prop::new("Rule", input("name", &r.name, 32)).required()
        } else {
            Prop::new("Rule", mono(&r.name))
        },
        Prop::new(
            "Access",
            pick(
                "acctype",
                &strings(&["*INCLUDE", "*EXCLUDE"]),
                r.access.keyword(),
            ),
        ),
        Prop::new(
            "Views",
            format!(
                "{}{}",
                pick("viewtype", &strings(VIEWS), &r.views.keyword()),
                hint("read for gets, write for sets, notify for traps")
            ),
        ),
        Prop::new(
            "Objects",
            format!(
                "{}{}",
                input("objid", &objects(r), 60),
                hint("object IDs or *SYSTEM, *IFCTBL, *IP, *TCP, *UDP, *HOSTRSC ...; *ALL")
            ),
        ),
        Prop::new(
            "Users",
            format!(
                "{}{}",
                input("usrname", &users(r), 60),
                hint("SNMPv3 users, spaces between; *ALL")
            ),
        ),
    ]
}

fn form_page(rq: &Rq<'_>, r: Option<&Rule>, typed: Option<&Rule>) -> Response {
    let blank = Rule::new("");
    let add = r.is_none();
    let shown = typed.or(r).unwrap_or(&blank);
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
    let title = match r {
        None => "Add VACM rule".to_string(),
        Some(r) => format!("VACM rule {}", r.name),
    };
    page(rq, &["VACM rules", &title], &title, body, "snmpvacm", false)
}

/// The Add form or a rule's values (`here` its route), and their posts.
fn edit(rq: &Rq<'_>, r: Option<&Rule>, here: &str) -> Response {
    if !rq.post() {
        return form_page(rq, r, None);
    }
    let f = rq.form();
    if f.has("cancel") {
        return rq.redirect("/snmp/vacm");
    }
    let to = match posted(&f, r) {
        Ok(to) => to,
        Err(e) => {
            rq.flash(message(&e));
            return form_page(rq, r, None);
        }
    };
    let (ch, function) = if r.is_some() {
        (Change::ChangeRule(to.clone()), "Change VACM rule")
    } else {
        (Change::AddRule(to.clone()), "Add VACM rule")
    };
    let back = match r {
        Some(_) if f.has("apply") => here.to_string(),
        _ => "/snmp/vacm".to_string(),
    };
    match change(rq, &ch, function, "VACM rules", &back) {
        Ok(resp) => resp,
        Err(m) => {
            rq.flash(m);
            form_page(rq, r, Some(&to))
        }
    }
}

fn remove(rq: &Rq<'_>, r: &Rule) -> Response {
    let ch = Change::RemoveRule {
        name: r.name.clone(),
    };
    if rq.post() {
        if rq.form().has("cancel") {
            return rq.redirect("/snmp/vacm");
        }
        return match change(rq, &ch, "Remove VACM rule", "VACM rules", "/snmp/vacm") {
            Ok(resp) => resp,
            Err(m) => rq.done("/snmp/vacm", m),
        };
    }
    confirm_in(
        rq,
        GROUP,
        &Confirm {
            what: "Remove VACM Rule",
            crumb: &["SNMP", "VACM rules"],
            sentence: "What the rule let its users see is no longer theirs to see, unless another rule allows it. Press OK to remove the rule listed below, or Cancel to return.".into(),
            cols: &["Rule", "Access", "Objects", "Users"],
            rows: vec![vec![
                mono(&r.name),
                mono(r.access.keyword()),
                mono(&objects(r)),
                mono(&users(r)),
            ]],
            options: String::new(),
            command: ch.command().text(),
        },
    )
}
