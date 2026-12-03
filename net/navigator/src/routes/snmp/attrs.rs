// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `/snmp/attrs`: the agent's attributes as `CHGSNMPA` sets them, with
//! Apply and OK. The trap managers are on their own tab; the block
//! sizes and additional information keep their values.

use qsweb::http::{Form, Response};
use qsweb::partials::{Button, Prop, PropGroup, buttons, form, input, props_table};
use snmp::config::Access;
use snmp::config::Attributes;
use snmp::config::attrs::{Contact, Description, V3Mode};
use snmp::config::check::{self, to_hex};

use super::{change, hint, page, snmp_tabs, view, yn};
use crate::env::snmp::{AdminError, Change, ErrorKind, message};
use crate::routes::Rq;
use crate::routes::common::{pick, strings};

fn desc(d: &Description) -> String {
    match d {
        Description::None => "*NONE".into(),
        Description::SysGen => "*SYSGEN".into(),
        Description::Text(t) => t.clone(),
    }
}

fn contact(c: &Contact) -> String {
    match c {
        Contact::None => "*NONE".into(),
        Contact::CntInf => "*CNTINF".into(),
        Contact::Text(t) => t.clone(),
    }
}

fn special(t: &str) -> String {
    t.trim().to_ascii_uppercase()
}

fn parse_desc(t: &str) -> Description {
    match special(t).as_str() {
        "" | "*NONE" => Description::None,
        "*SYSGEN" => Description::SysGen,
        _ => Description::Text(t.trim().into()),
    }
}

fn parse_contact(t: &str) -> Contact {
    match special(t).as_str() {
        "" | "*NONE" => Contact::None,
        "*CNTINF" => Contact::CntInf,
        _ => Contact::Text(t.trim().into()),
    }
}

/// The attributes the form describes, over `base`.
fn posted(f: &Form, base: &Attributes) -> Result<Attributes, AdminError> {
    let mut a = base.clone();
    let b = |k: &str| f.str(k) == "*YES";
    let secs = |k: &str, kwd: &str| {
        f.str(k)
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(|| {
                AdminError::new(
                    ErrorKind::Invalid,
                    "CPF9898",
                    &format!("{kwd} must be a number of seconds from 1 to 65535."),
                )
            })
    };
    a.sysd = parse_desc(f.str("sysd"));
    a.contact = parse_contact(f.str("contact"));
    a.location = parse_contact(f.str("location"));
    a.auth_traps = b("auttrp");
    a.autostart = b("autostart");
    a.access = Access::parse(f.str("objacc")).unwrap_or(Access::Read);
    a.log_set = b("logset");
    a.log_get = b("logget");
    a.log_trap = b("logtrp");
    a.v3 = V3Mode::parse(f.str("v3")).unwrap_or_default();
    a.default_timeout = secs("dfttimeout", "DFTTIMEOUT")?;
    a.max_timeout = secs("maxtimeout", "MAXTIMEOUT")?;
    a.stats_interval = secs("stcitv", "STCTIMITV")?;
    let id = f.str("engid").trim();
    a.engine_id = if id.is_empty() || id.eq_ignore_ascii_case("*SYSGEN") {
        None
    } else {
        Some(check::engine_id(id).map_err(|r| AdminError::of_refusal(&r))?)
    };
    Ok(a)
}

#[allow(clippy::too_many_lines)] // one row per attribute
fn rows(a: &Attributes) -> Vec<PropGroup> {
    let num = |name: &str, v: u16| input(name, &v.to_string(), 5);
    vec![
        PropGroup {
            title: Some("System".into()),
            rows: vec![
                Prop::new(
                    "System description",
                    format!(
                        "{}{}",
                        input("sysd", &desc(&a.sysd), 50),
                        hint("*SYSGEN: made by the system; *NONE")
                    ),
                ),
                Prop::new(
                    "Contact",
                    format!(
                        "{}{}",
                        input("contact", &contact(&a.contact), 50),
                        hint("*CNTINF: the contact information; *NONE")
                    ),
                ),
                Prop::new(
                    "Location",
                    format!(
                        "{}{}",
                        input("location", &contact(&a.location), 50),
                        hint("*CNTINF: the contact information; *NONE")
                    ),
                ),
            ],
        },
        PropGroup {
            title: Some("Agent".into()),
            rows: vec![
                Prop::new(
                    "Start with TCP/IP",
                    format!(
                        "{}{}",
                        yn("autostart", a.autostart),
                        hint("with STRTCP and STRTCPSVR SERVER(*AUTOSTART)")
                    ),
                ),
                Prop::new(
                    "SNMP versions",
                    format!(
                        "{}{}",
                        pick(
                            "v3",
                            &strings(&["*NO", "*YES", "*V3ONLY", "*V3AGENT"]),
                            a.v3.keyword()
                        ),
                        hint("*NO: v1 and v2c; *YES: v3 as well; *V3ONLY")
                    ),
                ),
                Prop::new(
                    "Object access",
                    format!(
                        "{}{}",
                        pick(
                            "objacc",
                            &strings(&["*READ", "*WRITE", "*NONE"]),
                            a.access.keyword()
                        ),
                        hint("for communities with access *SNMPATR")
                    ),
                ),
                Prop::new("Send authentication traps", yn("auttrp", a.auth_traps)),
                Prop::new(
                    "Engine ID",
                    format!(
                        "{}{}",
                        input(
                            "engid",
                            &a.engine_id
                                .as_deref()
                                .map_or_else(|| "*SYSGEN".into(), to_hex),
                            66
                        ),
                        hint("hexadecimal, 5 to 32 bytes; *SYSGEN")
                    ),
                ),
            ],
        },
        PropGroup {
            title: Some("Logging".into()),
            rows: vec![
                Prop::new("Log set requests", yn("logset", a.log_set)),
                Prop::new("Log get requests", yn("logget", a.log_get)),
                Prop::new("Log traps", yn("logtrp", a.log_trap)),
            ],
        },
        PropGroup {
            title: Some("Times (seconds)".into()),
            rows: vec![
                Prop::new("Default time-out", num("dfttimeout", a.default_timeout)),
                Prop::new("Maximum time-out", num("maxtimeout", a.max_timeout)),
                Prop::new("Statistics interval", num("stcitv", a.stats_interval)),
            ],
        },
    ]
}

fn form_page(rq: &Rq<'_>, a: &Attributes) -> Response {
    let body = format!(
        "{}{}",
        snmp_tabs(rq, 1),
        form(
            &rq.ctx,
            "",
            &format!(
                "{}{}",
                props_table(rq.ctx.product, &rows(a), true),
                buttons(&[
                    Button::new("apply", "Apply"),
                    Button::new("ok", "OK"),
                    Button::new("cancel", "Cancel"),
                ])
            )
        )
    );
    page(
        rq,
        &["Attributes"],
        "SNMP attributes",
        body,
        "snmpattrs",
        true,
    )
}

/// `/snmp/attrs` and its posts.
pub fn route(rq: &Rq<'_>) -> Response {
    let v = match view(rq) {
        Ok(v) => v,
        Err(r) => return r,
    };
    if !rq.post() {
        return form_page(rq, &v.config.attrs);
    }
    let f = rq.form();
    if f.has("cancel") {
        return rq.redirect("/snmp");
    }
    let back = if f.has("apply") {
        "/snmp/attrs"
    } else {
        "/snmp"
    };
    let a = match posted(&f, &v.config.attrs) {
        Ok(a) => a,
        Err(e) => {
            rq.flash(message(&e));
            return form_page(rq, &v.config.attrs);
        }
    };
    match change(
        rq,
        &Change::Attributes(Box::new(a.clone())),
        "Change SNMP attributes",
        "Attributes",
        back,
    ) {
        Ok(r) => r,
        Err(m) => {
            rq.flash(m);
            form_page(rq, &a)
        }
    }
}
