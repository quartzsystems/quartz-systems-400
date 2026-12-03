// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SNMP's configuration commands (docs/SNMP.md section 3.4): `CHGSNMPA`,
//! `ADD/CHG/RMVCOMSNMP`, `ADD/CHG/RMVUSRSNMP` and `ADD/CHG/RMVVACSNMP`
//! over `QUSRSYS/QATOSCFG` (`stgsvc::snmp`), with IBM's message IDs;
//! each needs `*IOSYSCFG`. The prompt overrides' values for `CHGSNMPA`,
//! `CHGCOMSNMP`, `CHGUSRSNMP` and `CHGVACSNMP` (`QSPMTOVR`).

use cmd::Value;
use cmd::block::Parms;
use ifscmd::msg::INFO;
use ifscmd::{Msg, Reply};
use sec::profile::SpecialAuth;
use snmp::config::attrs::{
    AddInfo, Contact, Description, LocalTrapManager, TrapKind, TrapManager, V3Mode,
};
use snmp::config::community::{ComAccess, Manager};
use snmp::config::rule::{Object, RuleAccess, Views};
use snmp::config::user::{AuthProtocol, KeyType, PrivProtocol, Secret, StorageType};
use snmp::config::{Access, Attributes, Community, Config, Inherit, Refusal, Rule, User, check};
use stg::proto::CmdReply;

use super::stmfcmd::reply;
use crate::ipl::system::System;
use crate::stgsvc::snmp::{self as store, keys};

/// Run `name`, or `None` when it is not one of these commands.
pub fn run(system: &mut System, name: &str, parms: &Parms) -> Option<CmdReply> {
    let r = match name {
        "CHGSNMPA" => chgsnmpa(system, parms),
        "ADDCOMSNMP" => community(system, parms, Op::Add),
        "CHGCOMSNMP" => community(system, parms, Op::Change),
        "RMVCOMSNMP" => community(system, parms, Op::Remove),
        "ADDUSRSNMP" => user(system, parms, Op::Add),
        "CHGUSRSNMP" => user(system, parms, Op::Change),
        "RMVUSRSNMP" => user(system, parms, Op::Remove),
        "ADDVACSNMP" => rule(system, parms, Op::Add),
        "CHGVACSNMP" => rule(system, parms, Op::Change),
        "RMVVACSNMP" => rule(system, parms, Op::Remove),
        _ => return None,
    };
    Some(reply(r, ""))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Add,
    Change,
    Remove,
}

/// The configuration completed without a change.
const CHANGED: &str = "TCP401F";

// ---- messages

/// A message variable's layout.
#[derive(Clone, Copy)]
enum Var {
    C(usize),
    B2,
}

/// The variables of the messages a refusal names (`QTCPMSG`).
fn layout(id: &str) -> &'static [Var] {
    use Var::{B2, C};
    match id {
        "TCP4002" | "TCP4007" | "TCP400E" | "TCP4022" => &[C(4), C(15), C(45)],
        "TCP4004" => &[C(4), C(257)],
        "TCP4005" | "TCP4006" => &[C(4), C(255)],
        "TCP4008" => &[C(257), C(4), C(4), C(4)],
        "TCP4009" => &[C(257), C(4)],
        "TCP4019" => &[B2, B2],
        "TCP401A" | "TCP401B" | "TCP401C" | "TCP401D" | "TCP402A" | "TCP402B" | "TCP402C"
        | "TCP4023" | "TCP4027" | "TCP4028" | "TCP4029" => &[C(32)],
        "TCP4024" | "TCP4025" | "TCP4026" => &[C(34)],
        "TCP402D" => &[C(10), C(4)],
        "TCP4015" => &[C(100), C(200), C(300), C(300)],
        "TCP4016" => &[C(22)],
        "TCP4018" => &[C(15), C(15), C(45)],
        _ => &[],
    }
}

/// `id` with `data` laid out as its variables are.
fn msg(id: &str, data: &[&str]) -> Msg {
    layout(id)
        .iter()
        .enumerate()
        .fold(Msg::new(id), |m, (i, v)| {
            let d = data.get(i).copied().unwrap_or("");
            match v {
                Var::C(n) => m.chars(d, *n),
                Var::B2 => m.bin2(d.trim().parse().unwrap_or(0)),
            }
        })
}

/// `id`'s message data from `values`, laid out as its variables are.
pub fn message_data(id: &str, values: &[&str]) -> Vec<u8> {
    msg(id, values).data
}

/// `id`'s text in `QTCPMSG` with `data`, for a display's message line.
pub fn message_text(id: &str, data: &[&str]) -> String {
    super::certcmd::text(id, &msg(id, data).data)
}

fn refusal(r: &Refusal) -> Msg {
    let data: Vec<&str> = r.data.iter().map(String::as_str).collect();
    msg(r.id, &data)
}

/// A refusal as the command's escape.
fn refused(r: &Refusal) -> Reply {
    Reply::fail(refusal(r))
}

/// A refusal as the diagnostic before `escape` (the user commands').
fn refused_as(r: &Refusal, escape: &str, user: &str) -> Reply {
    Reply::fail(msg(escape, &[user])).diag(refusal(r))
}

/// `TCP4001`, the reason in the service's log.
fn store_failed(e: &str) -> Reply {
    eprintln!("qsstg: SNMP configuration: {e}");
    Reply::fail(Msg::new(store::CONFIG_FAILED))
}

fn authority() -> Option<Reply> {
    let p = crate::stgsvc::security::actor()?;
    (!p.has(SpecialAuth::IOSYSCFG)).then(|| Reply::fail(Msg::new("CPF222E").chars("*IOSYSCFG", 10)))
}

/// The configuration after `change` made its changes, kept.
fn with_config(
    system: &mut System,
    change: impl FnOnce(&mut System, &mut Config) -> Result<Reply, Reply>,
) -> Reply {
    if let Some(r) = authority() {
        return r;
    }
    let mut cfg = match store::load(system) {
        Ok(c) => c,
        Err(e) => return store_failed(&e),
    };
    let done = match change(system, &mut cfg) {
        Ok(r) => r,
        Err(r) => return r,
    };
    match store::save(system, &mut cfg) {
        Ok(()) => done,
        Err(e) => store_failed(&e),
    }
}

// ---- values

/// A value's text: a character value as typed, trailing blanks off.
fn text_of(v: Option<&Value>) -> String {
    match v {
        Some(Value::Char(s)) => s.trim_end().to_string(),
        Some(Value::Num(d)) => d.to_string(),
        Some(other) => other.source(),
        None => String::new(),
    }
}

/// A single value standing for the whole parameter (`*SAME`, `*NONE`,
/// `*ANY`, `*ALL`), uppercase.
fn single(parms: &Parms, kwd: &str) -> Option<String> {
    fn of(v: &Value) -> Option<String> {
        match v {
            Value::Char(s) if s.trim_start().starts_with('*') => {
                Some(s.trim().to_ascii_uppercase())
            }
            Value::Num(d) if d.to_string() == "-1" => Some("*SAME".into()),
            Value::Elems(e) => e.first().and_then(Option::as_ref).and_then(of),
            Value::List(l) if l.len() == 1 => of(&l[0]),
            _ => None,
        }
    }
    parms.get(kwd).and_then(of)
}

fn same(parms: &Parms, kwd: &str) -> bool {
    parms.get(kwd).is_none() || single(parms, kwd).as_deref() == Some("*SAME")
}

/// A restricted value, `None` for `*SAME` or no value.
fn word(parms: &Parms, kwd: &str) -> Option<String> {
    let w = parms.name(kwd);
    (!w.is_empty() && w != "*SAME").then_some(w)
}

fn yes_no(parms: &Parms, kwd: &str) -> Option<bool> {
    word(parms, kwd).map(|w| w == "*YES")
}

/// An integer, `None` for `*SAME` (-1).
fn number(parms: &Parms, kwd: &str) -> Option<i64> {
    parms.int(kwd).filter(|n| *n >= 0)
}

/// A password parameter: absent, `*SAME` or blank give none.
fn secret(parms: &Parms, kwd: &str) -> Secret {
    let t = parms.text(kwd);
    if t.is_empty() || t.eq_ignore_ascii_case("*SAME") || t == "''" {
        Secret::Absent
    } else {
        Secret::Given(t)
    }
}

/// The items of a list parameter.
fn items<'a>(parms: &'a Parms, kwd: &str) -> Vec<&'a Value> {
    parms.list(kwd)
}

fn elem(v: &Value, i: usize) -> String {
    match v {
        Value::Elems(e) => text_of(e.get(i).and_then(Option::as_ref)),
        other if i == 0 => text_of(Some(other)),
        _ => String::new(),
    }
}

/// `SYSD`'s, `SYSCONTACT`'s or `SYSLOC`'s text: `*NONE` maps to `''`.
fn is_none_text(t: &str) -> bool {
    t.is_empty() || t == "''" || t.eq_ignore_ascii_case("*NONE")
}

fn managers(parms: &Parms) -> Option<Vec<Manager>> {
    match single(parms, "INTNETADR").as_deref() {
        Some("*SAME") => None,
        Some("*ANY") => Some(Vec::new()),
        _ => Some(
            items(parms, "INTNETADR")
                .into_iter()
                .map(|v| Manager {
                    address: elem(v, 0),
                    mask: elem(v, 1),
                })
                .collect(),
        ),
    }
}

// ---- CHGSNMPA

fn chgsnmpa(system: &mut System, parms: &Parms) -> Reply {
    with_config(system, |system, cfg| {
        set_attrs(parms, cfg).map_err(|r| refused(&r))?;
        mirror(system, parms, &cfg.attrs);
        Ok(Reply::done(Msg::new(CHANGED)))
    })
}

/// `AUTOSTART` and `LCLTRPMGR` into `*SNMP`'s entry of the server table:
/// `STRTCP` reads the one, `STRTCPSVR *SNMP` starts the trap manager by
/// the other.
fn mirror(system: &mut System, parms: &Parms, a: &Attributes) {
    let autostart = yes_no(parms, "AUTOSTART");
    let mut bag = Vec::new();
    if !same(parms, "LCLTRPMGR") {
        let yes = |b: bool| if b { "*YES" } else { "*NO" }.to_string();
        bag.push(("LCLTRPMGR".to_string(), yes(a.local_trap_manager.start)));
        bag.push(("FWDTRP".to_string(), yes(a.local_trap_manager.forward)));
    }
    if autostart.is_none() && bag.is_empty() {
        return;
    }
    let op = stg::tcp::TcpOp::SetServer {
        server: "*SNMP".into(),
        autostart,
        bag,
    };
    if let stg::tcp::TcpReply::Failed { note } = crate::stgsvc::tcp::request(system, op) {
        eprintln!("qsstg: *SNMP's server entry: {}", note.line());
    }
}

fn set_attrs(parms: &Parms, cfg: &mut Config) -> Result<(), Refusal> {
    let a = &mut cfg.attrs;
    if !same(parms, "SYSD") {
        let t = parms.text("SYSD");
        a.sysd = if is_none_text(&t) {
            Description::None
        } else if t.eq_ignore_ascii_case("*SYSGEN") {
            Description::SysGen
        } else {
            Description::Text(t)
        };
    }
    for (kwd, slot) in [("SYSCONTACT", &mut a.contact), ("SYSLOC", &mut a.location)] {
        if !same(parms, kwd) {
            let t = parms.text(kwd);
            *slot = if is_none_text(&t) {
                Contact::None
            } else if t.eq_ignore_ascii_case("*CNTINF") {
                Contact::CntInf
            } else {
                Contact::Text(t)
            };
        }
    }
    for (kwd, slot) in [
        ("SNDAUTTRP", &mut a.auth_traps),
        ("AUTOSTART", &mut a.autostart),
        ("LOGSET", &mut a.log_set),
        ("LOGGET", &mut a.log_get),
        ("LOGTRP", &mut a.log_trap),
        ("ALWDUPID", &mut a.allow_dup_ids),
    ] {
        if let Some(y) = yes_no(parms, kwd) {
            *slot = y;
        }
    }
    if let Some(v) = word(parms, "OBJACC").and_then(|w| Access::parse(&w)) {
        a.access = v;
    }
    set_traps(parms, a);
    if let Some(v) = word(parms, "ALWSNMPV3").and_then(|w| V3Mode::parse(&w)) {
        a.v3 = v;
    }
    set_numbers(parms, a)?;
    let users: Vec<&str> = cfg.users.iter().map(|u| u.name.as_str()).collect();
    cfg.attrs.validate(&users)
}

/// `TRPMGR` and `LCLTRPMGR`.
fn set_traps(parms: &Parms, a: &mut Attributes) {
    match single(parms, "TRPMGR").as_deref() {
        Some("*SAME") => {}
        Some("*NONE") => a.trap_managers.clear(),
        _ if parms.get("TRPMGR").is_none() => {}
        _ => {
            a.trap_managers = items(parms, "TRPMGR")
                .into_iter()
                .map(|v| TrapManager {
                    address: elem(v, 0),
                    mask: elem(v, 1),
                    name: elem(v, 2),
                    ascii: !elem(v, 3).eq_ignore_ascii_case("*NO"),
                    kind: TrapKind::parse(&elem(v, 4)).unwrap_or_default(),
                })
                .collect();
        }
    }
    if !same(parms, "LCLTRPMGR") {
        let v = parms.get("LCLTRPMGR").cloned().unwrap_or(Value::Null);
        let opt = |s: String| (!s.is_empty() && !s.eq_ignore_ascii_case("*NONE")).then_some(s);
        a.local_trap_manager = LocalTrapManager {
            start: elem(&v, 0).eq_ignore_ascii_case("*YES"),
            forward: elem(&v, 1).eq_ignore_ascii_case("*YES"),
            user: opt(elem(&v, 2)),
            inform_address: opt(elem(&v, 3)),
        };
    }
}

/// The timeouts, the engine, the block sizes and the additional
/// information.
fn set_numbers(parms: &Parms, a: &mut Attributes) -> Result<(), Refusal> {
    let small = |n: i64| u16::try_from(n).unwrap_or(u16::MAX);
    if let Some(n) = number(parms, "DFTTIMEOUT") {
        a.default_timeout = small(n);
    }
    if let Some(n) = number(parms, "MAXTIMEOUT") {
        a.max_timeout = small(n);
    }
    if let Some(n) = number(parms, "STCTIMITV") {
        a.stats_interval = small(n);
    }
    if !same(parms, "SNMPENGID") {
        let t = parms.text("SNMPENGID");
        let id = if t.eq_ignore_ascii_case("*SYSGEN") {
            None
        } else {
            Some(check::engine_id(&t)?)
        };
        // A new engine ID starts the boots again (RFC 3414 2.2.2).
        if id != a.engine_id {
            a.engine_boots = 0;
        }
        a.engine_id = id;
    }
    if let Some(n) = number(parms, "SNMPENGB") {
        a.engine_boots = u32::try_from(n).unwrap_or(snmp::config::attrs::MAX_BOOTS);
    }
    if !same(parms, "BLKSIZE") && parms.get("BLKSIZE").is_some() {
        let v = parms.get("BLKSIZE").cloned().unwrap_or(Value::Null);
        let n = |i| elem(&v, i).trim().parse::<u32>().unwrap_or(0);
        a.block_size = (n(0), n(1));
    }
    if !same(parms, "ADLINF") && parms.get("ADLINF").is_some() {
        a.additional = items(parms, "ADLINF")
            .into_iter()
            .filter_map(|v| AddInfo::parse(&text_of(Some(v))))
            .fold(Vec::new(), |mut l, x| {
                if !l.contains(&x) {
                    l.push(x);
                }
                l
            });
    }
    Ok(())
}

// ---- communities

fn community(system: &mut System, parms: &Parms, op: Op) -> Reply {
    let name = parms.text("COM");
    let ascii = !parms.name("ASCIICOM").eq("*NO");
    with_config(system, |_, cfg| {
        let at = cfg
            .communities
            .iter()
            .position(|c| c.name == name && c.ascii == ascii);
        let done = |id: &str| {
            let flag = if ascii { "1" } else { "0" };
            Reply::done(
                Msg::new(id)
                    .chars(&name, 257)
                    .chars("", 4)
                    .bin2(i64::try_from(name.len()).unwrap_or(0))
                    .chars(flag, 1),
            )
        };
        let missing = || Reply::fail(msg("TCP4009", &[&name]));
        match (op, at) {
            (Op::Add, Some(_)) => Err(Reply::fail(msg("TCP4008", &[&name]))),
            (Op::Add, None) => {
                let mut c = Community::new(&name, ascii);
                set_community(parms, &mut c);
                c.validate().map_err(|r| refused(&r))?;
                cfg.communities.push(c);
                Ok(done("TCP4051"))
            }
            (Op::Change, Some(i)) => {
                let mut c = cfg.communities[i].clone();
                set_community(parms, &mut c);
                c.validate().map_err(|r| refused(&r))?;
                cfg.communities[i] = c;
                Ok(done("TCP4052"))
            }
            (Op::Remove, Some(i)) => {
                cfg.communities.remove(i);
                Ok(done("TCP4053"))
            }
            (_, None) => Err(missing()),
        }
    })
}

fn set_community(parms: &Parms, c: &mut Community) {
    if let Some(m) = managers(parms) {
        c.managers = m;
    }
    if let Some(a) = word(parms, "OBJACC").and_then(|w| ComAccess::parse(&w)) {
        c.access = a;
    }
    if let Some(v) = word(parms, "LOGSET").and_then(|w| Inherit::parse(&w)) {
        c.log_set = v;
    }
    if let Some(v) = word(parms, "LOGGET").and_then(|w| Inherit::parse(&w)) {
        c.log_get = v;
    }
}

// ---- users

fn user(system: &mut System, parms: &Parms, op: Op) -> Reply {
    let name = parms.text("USRNAME");
    let not = match op {
        Op::Add => "TCP4027",
        Op::Change => "TCP4028",
        Op::Remove => "TCP4029",
    };
    with_config(system, |system, cfg| {
        if let Err(r) = check::user_name("USRNAME", &name) {
            return Err(refused_as(&r, not, &name));
        }
        let at = cfg.users.iter().position(|u| u.name == name);
        let fail = |id: &'static str| refused_as(&Refusal::new(id, &[&name]), not, &name);
        match (op, at) {
            (Op::Add, Some(_)) => Err(fail("TCP402C")),
            (Op::Change | Op::Remove, None) => Err(fail("TCP4023")),
            (Op::Remove, Some(i)) => {
                let a = &cfg.attrs;
                let named = a
                    .trap_managers
                    .iter()
                    .any(|t| t.kind.v3() && t.name == name)
                    || a.local_trap_manager.user.as_deref() == Some(name.as_str());
                if named {
                    let r = Refusal::parm("USRNAME", check::reason::NO_SUCH_USER);
                    return Err(refused_as(&r, not, &name));
                }
                cfg.users.remove(i);
                Ok(Reply::done(msg("TCP4026", &[&name])))
            }
            (Op::Add, None) => {
                let mut u = User::new(&name);
                let warn = set_user(system, parms, cfg, &mut u, not)?;
                cfg.users.push(u);
                Ok(warn
                    .into_iter()
                    .fold(Reply::done(msg("TCP4024", &[&name])), |r, w| {
                        r.with(INFO, refusal(&w))
                    }))
            }
            (Op::Change, Some(i)) => {
                let mut u = cfg.users[i].clone();
                let warn = set_user(system, parms, cfg, &mut u, not)?;
                cfg.users[i] = u;
                Ok(warn
                    .into_iter()
                    .fold(Reply::done(msg("TCP4025", &[&name])), |r, w| {
                        r.with(INFO, refusal(&w))
                    }))
            }
        }
    })
}

/// The command's values set on `u`, its keys made from what was given;
/// the warnings to send.
fn set_user(
    system: &mut System,
    parms: &Parms,
    cfg: &Config,
    u: &mut User,
    not: &str,
) -> Result<Vec<Refusal>, Reply> {
    let old_auth = u.auth;
    if let Some(v) = word(parms, "AUTPCL").and_then(|w| AuthProtocol::parse(&w)) {
        u.auth = v;
    }
    if let Some(v) = word(parms, "PVYPCL").and_then(|w| PrivProtocol::parse(&w)) {
        u.privacy = v;
    }
    if let Some(v) = word(parms, "KEYTYPE").and_then(|w| KeyType::parse(&w)) {
        u.key_type = v;
    }
    if let Some(v) = word(parms, "STGTYPE").and_then(|w| StorageType::parse(&w)) {
        u.storage = v;
    }
    if let Some(v) = word(parms, "LOGSET").and_then(|w| Inherit::parse(&w)) {
        u.log_set = v;
    }
    if let Some(v) = word(parms, "LOGGET").and_then(|w| Inherit::parse(&w)) {
        u.log_get = v;
    }
    let a = secret(parms, "AUTPWD");
    let p = secret(parms, "PVYPWD");
    let engine = store::engine_id(system, cfg);
    // A key belongs to its hash: a new protocol needs the passwords again.
    let (has_a, has_p) = if u.auth == old_auth {
        keys::standing(&u.keys, u.key_type, &engine)
    } else {
        (false, false)
    };
    let warn = snmp::config::user::check_secrets(u, &a, &p, has_a, has_p)
        .map_err(|r| refused_as(&r, not, &u.name))?;
    let Some(sealer) = crate::stgsvc::certs::sealer(system) else {
        return Err(key_failed(&keys::KeyError::NoStash, not, &u.name));
    };
    let old = if u.auth == old_auth {
        u.keys.clone()
    } else {
        snmp::config::user::SealedKeys::default()
    };
    u.keys = keys::make(
        &sealer,
        &u.name,
        u.auth,
        u.privacy != PrivProtocol::None,
        u.key_type,
        (&a, &p),
        &engine,
        &old,
    )
    .map_err(|e| key_failed(&e, not, &u.name))?;
    Ok(warn)
}

fn key_failed(e: &keys::KeyError, not: &str, user: &str) -> Reply {
    let r = match e {
        keys::KeyError::NotHex | keys::KeyError::NoProtocol => {
            Refusal::parm("AUTPWD", check::reason::KEY)
        }
        keys::KeyError::Empty => Refusal::parm("AUTPWD", check::reason::PASSWORD_SHORT),
        keys::KeyError::NoStash | keys::KeyError::Seal => {
            eprintln!("qsstg: SNMP user {user}'s keys: {e:?}");
            return Reply::fail(msg(not, &[user])).diag(Msg::new(store::CONFIG_FAILED));
        }
    };
    refused_as(&r, not, user)
}

// ---- VACM rules

fn rule(system: &mut System, parms: &Parms, op: Op) -> Reply {
    let name = parms.name("RULNAME");
    with_config(system, |_, cfg| {
        let at = cfg
            .rules
            .iter()
            .position(|r| r.name.eq_ignore_ascii_case(&name));
        let no = |reason| Err(refused(&Refusal::parm("RULNAME", reason)));
        match (op, at) {
            (Op::Add, Some(_)) => no(check::reason::RULE_EXISTS),
            (Op::Change | Op::Remove, None) => no(check::reason::RULE_MISSING),
            (Op::Remove, Some(i)) => {
                cfg.rules.remove(i);
                Ok(Reply::done(Msg::new(CHANGED)))
            }
            (Op::Add, None) => {
                let mut r = Rule::new(&name);
                set_rule(parms, &mut r).map_err(|e| refused(&e))?;
                cfg.rules.push(r);
                Ok(Reply::done(Msg::new(CHANGED)))
            }
            (Op::Change, Some(i)) => {
                let mut r = cfg.rules[i].clone();
                set_rule(parms, &mut r).map_err(|e| refused(&e))?;
                cfg.rules[i] = r;
                Ok(Reply::done(Msg::new(CHANGED)))
            }
        }
    })
}

fn set_rule(parms: &Parms, r: &mut Rule) -> Result<(), Refusal> {
    if let Some(v) = word(parms, "ACCTYPE").and_then(|w| RuleAccess::parse(&w)) {
        r.access = v;
    }
    if !same(parms, "VIEWTYPE") {
        let vals: Vec<String> = items(parms, "VIEWTYPE")
            .into_iter()
            .map(|v| text_of(Some(v)))
            .collect();
        let refs: Vec<&str> = vals.iter().map(String::as_str).collect();
        r.views =
            Views::parse(&refs).ok_or_else(|| Refusal::parm("VIEWTYPE", check::reason::TWICE))?;
    }
    if !same(parms, "OBJID") {
        r.objects = if single(parms, "OBJID").as_deref() == Some("*ALL") {
            Vec::new()
        } else {
            items(parms, "OBJID")
                .into_iter()
                .map(|v| Object::parse(&text_of(Some(v))))
                .collect::<Result<_, _>>()?
        };
    }
    if !same(parms, "USRNAME") {
        r.users = if single(parms, "USRNAME").as_deref() == Some("*ALL") {
            Vec::new()
        } else {
            items(parms, "USRNAME")
                .into_iter()
                .map(|v| text_of(Some(v)))
                .collect()
        };
    }
    r.validate()
}

// ---- the prompt overrides

/// `cmd`'s current values in keyword form for the key parameters `key`
/// (`QSPMTOVR`); empty when there is nothing to show.
pub fn override_values(system: &mut System, cmd: &str, key: &str) -> String {
    let Ok(cfg) = store::load(system) else {
        return String::new();
    };
    let k = wm::cmd::Params::parse(&format!("x {key}"));
    match cmd {
        "CHGSNMPA" => cfg.attrs.keyword_form(),
        "CHGCOMSNMP" => {
            let name = k.text("COM");
            let ascii = k.upper("ASCIICOM").as_deref() != Some("*NO");
            cfg.community(&name, ascii)
                .map(Community::keyword_form)
                .unwrap_or_default()
        }
        "CHGUSRSNMP" => cfg
            .user(&k.text("USRNAME"))
            .map(User::keyword_form)
            .unwrap_or_default(),
        "CHGVACSNMP" => cfg
            .rule(&k.text("RULNAME"))
            .map(Rule::keyword_form)
            .unwrap_or_default(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_are_laid_out_as_their_messages() {
        let m = refusal(&Refusal::parm("SNMPENGID", 1));
        assert_eq!(m.id, "TCP402D");
        assert_eq!(m.data.len(), 14);
        let m = refusal(&Refusal::new("TCP4019", &["9", "5"]));
        assert_eq!(m.data, vec![0, 9, 0, 5]);
        let m = msg("TCP4024", &["mon"]);
        assert_eq!(m.data.len(), 34);
    }

    #[test]
    fn none_text() {
        assert!(is_none_text("''"));
        assert!(is_none_text("*none"));
        assert!(!is_none_text("Rack 4"));
    }
}
