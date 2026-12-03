// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `/snmp/usr`: the `SNMPv3` users; `/snmp/usr/add` (`ADDUSRSNMP`),
//! `/snmp/usr/<n>` a user's values (`CHGUSRSNMP`) and
//! `/snmp/usr/<n>/confirm` its removal (`RMVUSRSNMP`). Passwords are
//! asked for, never shown: the keys made from them stay in the service.

use qsweb::html::esc;
use qsweb::http::{Form, Response};
use qsweb::partials::{
    Button, Cell, Col, List, Prop, PropGroup, actions, buttons, form, input, list_table, mono,
    props_table,
};
use snmp::config::user::{AuthProtocol, PrivProtocol, Secret, StorageType};
use snmp::config::{Inherit, User};

use super::{GROUP, change, hint, index, page, password, snmp_tabs, view};
use crate::env::snmp::Change;
use crate::routes::Rq;
use crate::routes::common::{Confirm, confirm_in, pick, strings};

const AUTH: &[&str] = &[
    "*HMACSHA",
    "*HMACSHA256",
    "*HMACSHA512",
    "*HMACMD5",
    "*NONE",
];
const PRIV: &[&str] = &["*CFBAES", "*CBCDES", "*NONE"];
const STORAGE: &[&str] = &["*NONVOLATILE", "*PERMANENT", "*READONLY"];

fn level(u: &User) -> &'static str {
    match u.level() {
        1 => "No authentication",
        2 => "Authentication, no privacy",
        _ => "Authentication and privacy",
    }
}

/// Route `/snmp/usr/...`.
pub fn route(rq: &Rq<'_>, rest: &[&str]) -> Response {
    let v = match view(rq) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let all = v.config.users;
    match rest {
        [] => list(rq, &all),
        ["add"] => edit(rq, None, ""),
        [n, more @ ..] => {
            let Some(u) = index(n, all.len()).map(|i| &all[i]) else {
                return rq.not_found(&format!("SNMP user {n}"));
            };
            match more {
                [] => edit(rq, Some(u), &format!("/snmp/usr/{n}")),
                ["confirm"] => remove(rq, u),
                _ => rq.not_found(&format!("SNMP user {n}")),
            }
        }
    }
}

fn list(rq: &Rq<'_>, all: &[User]) -> Response {
    if rq.post() {
        if rq.form().has("add") {
            return rq.redirect("/snmp/usr/add");
        }
        return rq.redirect("/snmp/usr");
    }
    let rows = all
        .iter()
        .enumerate()
        .map(|(i, u)| {
            let l = |t: &str| rq.ctx.url(&format!("/snmp/usr/{i}{t}"));
            vec![
                Cell::act(actions(&[(l(""), "Properties"), (l("/confirm"), "Remove")])),
                Cell::mono(&u.name),
                Cell::mono(u.auth.keyword()),
                Cell::mono(u.privacy.keyword()),
                Cell::text(level(u)),
                Cell::mono(u.storage.keyword()),
            ]
        })
        .collect();
    let list = List {
        cols: [
            "Actions",
            "User",
            "Authentication",
            "Privacy",
            "Security level",
            "Storage",
        ]
        .iter()
        .map(|l| Col::plain(l))
        .collect(),
        rows,
        empty: "No SNMPv3 users are defined.".into(),
        keep: Vec::new(),
    };
    let body = format!(
        "{}{}{}",
        snmp_tabs(rq, 3),
        list_table(&list),
        form(
            &rq.ctx,
            "",
            &buttons(&[
                Button::new("add", "Add user..."),
                Button::new("refresh", "Refresh"),
            ])
        )
    );
    page(rq, &["Users"], "SNMPv3 users", body, "snmpusr", true)
}

fn secret(f: &Form, k: &str) -> Secret {
    let t = f.str(k);
    if t.is_empty() {
        Secret::Absent
    } else {
        Secret::Given(t.to_string())
    }
}

/// The user the form describes, over `base`.
fn posted(f: &Form, base: Option<&User>) -> User {
    let mut u = base
        .cloned()
        .unwrap_or_else(|| User::new(f.str("name").trim()));
    u.auth = AuthProtocol::parse(f.str("autpcl")).unwrap_or(AuthProtocol::HmacSha);
    u.privacy = PrivProtocol::parse(f.str("pvypcl")).unwrap_or(PrivProtocol::CfbAes);
    u.storage = StorageType::parse(f.str("stgtype")).unwrap_or(StorageType::NonVolatile);
    u.log_set = Inherit::parse(f.str("logset")).unwrap_or_default();
    u.log_get = Inherit::parse(f.str("logget")).unwrap_or_default();
    u
}

fn rows(u: &User, add: bool) -> Vec<Prop> {
    let inherit =
        |name: &str, v: Inherit| pick(name, &strings(&["*SNMPATR", "*YES", "*NO"]), v.keyword());
    let keep = if add {
        String::new()
    } else {
        hint("blank: unchanged")
    };
    vec![
        if add {
            Prop::new("User", input("name", &u.name, 32)).required()
        } else {
            Prop::new("User", mono(&u.name))
        },
        Prop::new(
            "Authentication protocol",
            pick("autpcl", &strings(AUTH), u.auth.keyword()),
        ),
        Prop::new(
            "Authentication password",
            format!("{}{keep}", password("autpwd")),
        ),
        Prop::new(
            "Privacy protocol",
            format!(
                "{}{}",
                pick("pvypcl", &strings(PRIV), u.privacy.keyword()),
                hint("*CFBAES: AES-128")
            ),
        ),
        Prop::new(
            "Privacy password",
            format!(
                "{}{}",
                password("pvypwd"),
                if add {
                    hint("not the authentication password")
                } else {
                    hint("blank: unchanged")
                }
            ),
        ),
        Prop::new(
            "Storage type",
            pick("stgtype", &strings(STORAGE), u.storage.keyword()),
        ),
        Prop::new("Log set requests", inherit("logset", u.log_set)),
        Prop::new("Log get requests", inherit("logget", u.log_get)),
    ]
}

fn form_page(rq: &Rq<'_>, u: Option<&User>, typed: Option<&User>) -> Response {
    let blank = User::new("");
    let add = u.is_none();
    let shown = typed.or(u).unwrap_or(&blank);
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
    let title = match u {
        None => "Add SNMPv3 user".to_string(),
        Some(u) => format!("SNMPv3 user {}", u.name),
    };
    page(rq, &["Users", &title], &title, body, "snmpusr", false)
}

/// The Add form or a user's values (`here` its route), and their posts.
fn edit(rq: &Rq<'_>, u: Option<&User>, here: &str) -> Response {
    if !rq.post() {
        return form_page(rq, u, None);
    }
    let f = rq.form();
    if f.has("cancel") {
        return rq.redirect("/snmp/usr");
    }
    let to = posted(&f, u);
    let (auth, privacy) = (secret(&f, "autpwd"), secret(&f, "pvypwd"));
    let (ch, function) = if u.is_some() {
        (
            Change::ChangeUser {
                user: to.clone(),
                auth,
                privacy,
            },
            "Change SNMPv3 user",
        )
    } else {
        (
            Change::AddUser {
                user: to.clone(),
                auth,
                privacy,
            },
            "Add SNMPv3 user",
        )
    };
    let back = match u {
        Some(_) if f.has("apply") => here.to_string(),
        _ => "/snmp/usr".to_string(),
    };
    match change(rq, &ch, function, "Users", &back) {
        Ok(r) => r,
        Err(m) => {
            rq.flash(m);
            form_page(rq, u, Some(&to))
        }
    }
}

fn remove(rq: &Rq<'_>, u: &User) -> Response {
    let ch = Change::RemoveUser {
        name: u.name.clone(),
    };
    if rq.post() {
        if rq.form().has("cancel") {
            return rq.redirect("/snmp/usr");
        }
        return match change(rq, &ch, "Remove SNMPv3 user", "Users", "/snmp/usr") {
            Ok(r) => r,
            Err(m) => rq.done("/snmp/usr", m),
        };
    }
    confirm_in(
        rq,
        GROUP,
        &Confirm {
            what: "Remove SNMPv3 User",
            crumb: &["SNMP", "Users"],
            sentence: "Managers signing as the user can no longer reach the agent; VACM rules naming it stay. Press OK to remove the user listed below, or Cancel to return.".into(),
            cols: &["User", "Security level"],
            rows: vec![vec![mono(&u.name), esc(level(u))]],
            options: String::new(),
            command: ch.command().text(),
        },
    )
}
