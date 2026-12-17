// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The processing programs of the system commands that run in the
//! storage service. A command's parameter block arrives decoded as
//! [`Parms`]; the processor either has a direct implementation here
//! (`direct`) or, through the bridge, hands the keyword form to the
//! library function of Phases 2 to 6 behind the console word the
//! inventory names. Output text goes back to the job; a first line that
//! starts with a message identifier is the escape that ended the
//! command, and a command that succeeded sends the completion message
//! the inventory gives it.

pub(crate) mod aspcmd;
pub(crate) mod certcmd;
pub(crate) mod clpgm;
pub(crate) mod cmncmd;
mod cmntrc;
pub(crate) mod compdiags;
pub(crate) mod cstcmd;
mod dbcmd;
mod dbmoncmd;
mod dircmd;
mod direct;
pub(crate) mod dspout;
pub(crate) mod fcncmd;
mod hwcmd;
mod ifscmd;
mod ifsgrow;
pub(crate) mod iplcmd;
mod itgcmd;
pub(crate) mod jrncmd;
pub(crate) mod longcmd;
pub(crate) mod lpapi;
pub(crate) mod lpcmd;
pub(crate) mod medcmd;
pub(crate) mod meddsp;
mod medout;
mod msgfcmd;
pub(crate) mod msgout;
mod nfscmd;
mod objcmd;
pub(crate) mod opacmd;
pub(crate) mod pfrcmd;
mod prbcmd;
pub(crate) mod ptfcmd;
pub(crate) mod ptflic;
mod ptfsvc;
mod rpg;
mod savcmd;
pub(crate) mod savout;
pub(crate) mod savsys;
pub(crate) mod snmpcmd;
mod splcpp;
mod sqlinfcmd;
pub(crate) mod stmf;
mod stmfcmd;
pub(crate) mod svccmd;
mod sysinfo;
pub(crate) mod tapcpy;
pub(crate) mod tcpcmd;
mod trccmd;
mod trgcmd;
pub(crate) mod tzcmd;
mod uicmd;
pub(crate) mod updcmd;

use cmd::block::Parms;
use stg::proto::{CmdMsg, CmdReply};
use sys_cpps::{Entry, Site};

use crate::ipl::system::System;

pub(crate) use opacmd::run_cl;
pub use prbcmd::{detail_data as problem_detail, rows as problem_rows};
pub use savcmd::savf_listing;
pub(crate) use savcmd::trusted_keys;

/// Run command `name` with `parms`; the text, messages and escape.
/// `typed` is the keyword form as the caller typed it, for the bridge;
/// empty when the block is all there is.
pub fn run(system: &mut System, name: &str, parms: &Parms, typed: &str) -> CmdReply {
    system.compiled.clear();
    let mut r = run_cpp(system, name, parms, typed);
    r.diagnostics.extend(compdiags::take(system));
    // A restore or a reclaim can bring or drop time zone descriptions.
    if crate::stgsvc::timzon::touches(name) {
        crate::stgsvc::timzon::reload(system);
    }
    r
}

fn run_cpp(system: &mut System, name: &str, parms: &Parms, typed: &str) -> CmdReply {
    let Some(e) = sys_cpps::entry(name) else {
        return escape(
            "CPF0006",
            name,
            &format!("{name} has no processing program here"),
        );
    };
    match e.site {
        Site::Stub => {
            let id = e.stub.clone().unwrap_or_else(|| "CPF3700".into());
            escape(&id, name, "")
        }
        Site::Job if !sys_cpps::inventory::in_service_too(name) => escape(
            "CPF0006",
            name,
            &format!("{name} runs in the job, not the service"),
        ),
        Site::Job | Site::Service => tcpcmd::run(system, name, parms)
            .or_else(|| aspcmd::run(system, name, parms))
            .or_else(|| direct::run(system, name, parms))
            .or_else(|| savcmd::run(system, name, parms))
            .or_else(|| splcpp::run(system, name, parms))
            .or_else(|| medcmd::run(system, name, parms))
            .or_else(|| tapcpy::run(system, name, parms))
            .or_else(|| savsys::run(system, name, parms))
            .or_else(|| ptfcmd::run(system, name, parms))
            .or_else(|| updcmd::run(system, name, parms))
            .or_else(|| ifsgrow::run(system, name, parms))
            .or_else(|| ptfsvc::run(system, name, parms))
            .or_else(|| iplcmd::run(system, name, parms))
            .or_else(|| itgcmd::run(system, name, parms))
            .or_else(|| opacmd::run(system, name, parms))
            .or_else(|| pfrcmd::run(system, name, parms))
            .or_else(|| prbcmd::run(system, name, parms))
            .or_else(|| svccmd::run(system, name, parms))
            .or_else(|| lpcmd::run(system, name, parms))
            .or_else(|| ifscmd::run(system, name, parms))
            .or_else(|| nfscmd::run(system, name, parms))
            .or_else(|| dircmd::run(system, name, parms))
            .or_else(|| snmpcmd::run(system, name, parms))
            .or_else(|| stmfcmd::run(system, name, parms))
            .or_else(|| msgfcmd::run(system, name, parms))
            .or_else(|| cstcmd::run(system, name, parms))
            .or_else(|| trgcmd::run(system, name, parms))
            .or_else(|| fcncmd::run(system, name, parms))
            .or_else(|| jrncmd::run(system, name, parms))
            .or_else(|| tzcmd::run(system, name, parms))
            .or_else(|| dbcmd::run(system, name, parms))
            .or_else(|| dbmoncmd::run(system, name, parms))
            .or_else(|| sqlinfcmd::run(system, name, parms))
            .or_else(|| objcmd::run(system, name, parms))
            .or_else(|| cmncmd::run(system, name, parms))
            .or_else(|| cmntrc::run(system, name, parms))
            .or_else(|| trccmd::run(system, name, parms))
            .or_else(|| certcmd::run(system, name, parms))
            .or_else(|| sysinfo::run(system, name, parms))
            .or_else(|| hwcmd::run(system, name, parms))
            .or_else(|| crate::stgsvc::regfac::command(system, name, parms))
            .unwrap_or_else(|| bridge(system, e, parms, typed)),
    }
}

/// The bridge: the keyword form into the console table, as typed when
/// the caller typed it.
fn bridge(system: &mut System, e: &Entry, parms: &Parms, typed: &str) -> CmdReply {
    let line = if typed.is_empty() {
        sys_cpps::bridge::specified_line(&e.word, parms)
    } else {
        typed.to_string()
    };
    // A word only the console process answers is no processing program.
    let word = line.split_whitespace().next().unwrap_or("");
    if crate::procs::svcjob::LOCAL.contains(&word) {
        return check(
            &e.name,
            &format!("{word} is a console word, not the storage service's"),
        );
    }
    let (text, failed) = crate::stgsvc::exec::run_checked(system, &line);
    bridged(text, failed, e, parms)
}

/// A console word's output into a reply. `failed` when the word ended in
/// error: without an escape's identifier leading its text, that is the
/// function check, the text kept.
pub(crate) fn bridged(text: String, failed: bool, e: &Entry, parms: &Parms) -> CmdReply {
    if text.trim_start().starts_with("CPF9899") {
        return check(&e.name, &text);
    }
    if failed {
        return failure(text, &e.name);
    }
    classify(text, e, parms)
}

/// A console word's failure into a reply, its text kept: the escape
/// whose identifier leads the text, else the function check of `name`.
pub(crate) fn failure(text: String, name: &str) -> CmdReply {
    let first = text.lines().next().unwrap_or("").trim();
    match leading_msgid(first) {
        Some(id) if !id.starts_with("CPC") && !id.starts_with("CPI") => CmdReply {
            escape: Some(CmdMsg {
                msgid: id.to_string(),
                kind: 7,
                data: Vec::new(),
            }),
            text,
            ..CmdReply::default()
        },
        _ => {
            let detail = text.trim().to_string();
            CmdReply {
                text,
                ..check(name, &detail)
            }
        }
    }
}

/// The function check of command `name` (`sys_cpps::check`): `CPF9898`
/// as the escape, the detail in a `CPD9898` for the job log only.
pub fn check(name: &str, detail: &str) -> CmdReply {
    CmdReply {
        messages: vec![CmdMsg {
            msgid: sys_cpps::check::DIAG.into(),
            kind: 5,
            data: sys_cpps::check::diag_data(name, detail),
        }],
        escape: Some(CmdMsg {
            msgid: sys_cpps::check::ESCAPE.into(),
            kind: 7,
            data: sys_cpps::check::escape_data(name),
        }),
        ..CmdReply::default()
    }
}

/// Output into a reply: a leading message identifier is the escape;
/// otherwise the inventory's completion message is sent.
pub fn classify(text: String, e: &Entry, parms: &Parms) -> CmdReply {
    let first = text.lines().next().unwrap_or("").trim();
    if let Some(id) = leading_msgid(first) {
        if id.starts_with("CPC") || id.starts_with("CPI") {
            return CmdReply {
                text,
                ..CmdReply::default()
            };
        }
        return CmdReply {
            escape: Some(CmdMsg {
                msgid: id.to_string(),
                kind: 7,
                data: Vec::new(),
            }),
            text,
            ..CmdReply::default()
        };
    }
    let mut reply = CmdReply {
        text,
        ..CmdReply::default()
    };
    if let Some((id, kwds)) = &e.comp {
        let fields: Vec<(String, usize)> = kwds.iter().map(|k| (parms.text(k), 10)).collect();
        let refs: Vec<(&str, usize)> = fields.iter().map(|(t, n)| (t.as_str(), *n)).collect();
        reply.messages.push(CmdMsg {
            msgid: id.clone(),
            kind: 4,
            data: cmd::error::data(&refs),
        });
    }
    reply
}

/// A reply that is one escape.
pub fn escape(msgid: &str, name: &str, detail: &str) -> CmdReply {
    CmdReply {
        text: if detail.is_empty() {
            String::new()
        } else {
            format!("{msgid} {detail}\n")
        },
        escape: Some(CmdMsg {
            msgid: msgid.into(),
            kind: 7,
            data: cmd::error::data(&[(name, 10)]),
        }),
        ..CmdReply::default()
    }
}

/// A reply that is text and a completion message.
pub fn done(text: String, msgid: &str, fields: &[(&str, usize)]) -> CmdReply {
    CmdReply {
        text,
        messages: vec![CmdMsg {
            msgid: msgid.into(),
            kind: 4,
            data: cmd::error::data(fields),
        }],
        ..CmdReply::default()
    }
}

/// `AAAnnnn` at the start of a line, followed by a blank, a colon or
/// the end.
#[must_use]
pub fn leading_msgid(line: &str) -> Option<&str> {
    let b = line.as_bytes();
    if b.len() < 7 {
        return None;
    }
    let ok = b[..3].iter().all(u8::is_ascii_uppercase)
        && b[3..7].iter().all(u8::is_ascii_hexdigit)
        && b.get(7).is_none_or(|c| *c == b' ' || *c == b':');
    ok.then(|| &line[..7])
}

#[cfg(test)]
mod tests {
    use crate::ipl::system::System;

    fn system() -> System {
        System::new(
            crate::platform::console::Outputs::open(),
            crate::ipl::cmdline::Boot::parse(""),
        )
    }

    /// A bridged command that fails in plain text ends in an escape, its
    /// text kept: `QCMDEXC` took it for success.
    #[test]
    fn a_bridged_failure_in_plain_text_is_an_escape() {
        let mut s = system();
        let r = super::opacmd::run_cl(&mut s, "CPYF FROMFILE(NOSUCH/X) TOFILE(QTEMP/Y)");
        let e = r.escape.expect("an escape");
        assert_eq!(e.msgid, sys_cpps::check::ESCAPE);
        assert!(r.text.contains("object store not open"), "{}", r.text);
        assert!(r.messages.iter().all(|m| m.kind != 4), "no completion");
    }

    /// The block of `CPYF` as typed.
    fn cpyf_parms() -> cmd::block::Parms {
        use cmd::analyze::{Env, MemSource, analyze};
        let obj = sys_cpps::install::object("CPYF", 0).expect("CPYF");
        let mut src = MemSource::default();
        src.put(obj.def);
        let mut env = Env::new(&mut src);
        let r = analyze(&mut env, "CPYF FROMFILE(A/B) TOFILE(C/D)").expect("bound");
        cmd::block::Parms::from_bound(&r.def, r.parms.clone())
    }

    /// A long command's failure the same; success and a leading escape
    /// identifier stay as they were.
    #[test]
    fn a_long_commands_failure_is_an_escape() {
        let e = sys_cpps::entry("CPYF").expect("CPYF");
        let p = cpyf_parms();
        let r = super::bridged("no such file\n".into(), true, e, &p);
        assert_eq!(
            r.escape.map(|e| e.msgid).as_deref(),
            Some(sys_cpps::check::ESCAPE)
        );
        let r = super::bridged("CPF2817 held\n".into(), true, e, &p);
        assert_eq!(r.escape.map(|e| e.msgid).as_deref(), Some("CPF2817"));
        let r = super::bridged("copied\n".into(), false, e, &p);
        assert!(r.escape.is_none());
    }
}
