// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The serial service console: a line prompt on the serial port, enabled
//! by `qs400.svc=1`. No shell, no filesystem.

mod authority;
pub(crate) mod db;
mod fill;
pub(crate) mod ifs;
pub(crate) mod ile;
mod jobq;
mod msgq;
pub mod neta;
pub(crate) mod objects;
mod procstat;
pub(crate) mod replace;
mod sbs;
pub(crate) mod security;
mod spool;
pub(crate) mod storage;
#[cfg(test)]
mod tests;
pub mod ui;
pub(crate) mod work;

use std::fmt::Write as _;

use licpart::IplMode;

use crate::ipl::lic;
use crate::ipl::power;
use crate::ipl::system::System;
use crate::src;

/// The prompt.
pub const PROMPT: &str = wm::ctl::PROMPT;

/// A console word's output: `Err` when it ended in error. The text is
/// printed the same either way.
pub(crate) type Out = Result<String, String>;

/// An error as the console prints it: its text and a new line.
pub(crate) fn err_line(e: impl std::fmt::Display) -> String {
    format!("{e}\n")
}

const HELP: &str = "\
help                 this list
srcs [table]         SRC log of this IPL, or the whole SRC table
procstat [fds|maps PID]  processes: memory, descriptors, job; one process closer
hist                 IPL history from the LIC partition
hw                   hardware resource table
qshwqual [usb]       hardware qualification report (QSHWQUAL), and to a FAT USB stick
lic                  LIC record header
sysval NAME [VALUE]  show or set a system value
mode manual|normal   keylock for the next IPL
screen               dump the console screen as text
key NAME             press a key on the console: enter f1..f24 tab backtab fieldexit home end left right up down backspace delete insert reset attn
type TEXT            type text into the current console field
pwrdwn [restart]     power down (or restart)
release              version, release, modification and build
asp                  ASP units, free space, WAL, checkpoint generation
unit add DEV | rmv N          add a block device as an unprotected unit, or remove the last unit
mirror start N DEV | stop N | suspend N | resume N | replace N DEV | status
lib ls               every library, EBCDIC order
obj ls LIB [TYPE]    objects of a library
obj crt TYPE LIB/NAME [TEXT]   create (defaults for *DTAARA, *DTAQ, *USRSPC, *USRIDX)
obj dlt TYPE LIB/NAME          delete
obj rnm TYPE LIB/NAME NEWNAME  rename
obj mov TYPE LIB/NAME TOLIB    move
obj dsp LIB/NAME     object description, every type of that name
obj bench N          create and delete N data areas over ten libraries
obj fill LIB N KIB   N user spaces of KIB KiB with a pattern, kept
obj verify LIB N KIB check what obj fill made
dtaara get|set LIB/NAME [VALUE]
dtaq snd|rcv LIB/NAME [DATA]
usrspc rd LIB/NAME OFFSET [LEN] | wr LIB/NAME OFFSET TEXT
rclstg [*CHECK]      reclaim storage (*ALL default), or verify only
chkstg               checksum sweep of every allocated page
txn stats            transaction, WAL and cache counters
ifs                  the IFS mount, its capacity and free space
sysdump [take|list|show N|delete N|copy N TO]  system dumps (the main storage dump manager)
liclog [MAJOR]       the storage service's LIC log, one major code or all
";

/// Help for the database commands, after the general list.
const HELP_DB: &str = db::HELP;

/// Announce the console after IPL complete.
pub fn banner(system: &mut System) {
    system.out.serial("Service console ready. Type help.\n");
    system.out.serial(PROMPT);
}

/// Execute one command line and reprint the prompt.
pub fn handle(system: &mut System, line: &str) {
    if let Some(reply) = db::intercept(system, line) {
        system.out.serial(&reply);
        system.out.serial(db::prompt(system));
        return;
    }
    let reply = reply(system, line);
    system.out.serial(&reply);
    system.out.serial(db::prompt(system));
}

/// `vrtout DEV PATH`: copy the volume mounted on a virtual device onto
/// a disk (dev builds), so a recovery can boot with it attached.
fn vrtout(dev: &str, path: &str) -> Out {
    crate::cpp::savsys::export(dev, path)
        .map(|m| format!("{m}\n"))
        .map_err(err_line)
}

/// `dbgkill JOB(name|number)`: the debug hook that kills a job's
/// process as a crash would (`SIGKILL`), for the harness to see the
/// storage service clean up after it. `JOB(*STG)` kills the storage
/// service itself: the terminal code `B1001060` and a halt. `JOB(*QSID)`
/// kills the partition service channel's daemon (started again),
/// `JOB(*QSIDHLD)` kills it until the next IPL.
fn dbgkill(system: &mut System, line: &str) -> String {
    let p = wm::cmd::Params::parse(line);
    let Ok(want) = p.pos_or(0, "JOB") else {
        return "dbgkill JOB(name|number|*STG|*QSID|*QSIDHLD)\n".into();
    };
    let want = want.to_ascii_uppercase();
    if want == "*QSID" || want == "*QSIDHLD" {
        return crate::procs::qsid::kill(system, want == "*QSIDHLD");
    }
    let Some(stg) = system.procs.stg.as_mut() else {
        return "the storage service is not running\n".into();
    };
    if want == "*STG" {
        let pid = stg.pid;
        return match rustix::process::Pid::from_raw(i32::try_from(pid).unwrap_or(0))
            .map(|p| rustix::process::kill_process(p, rustix::process::Signal::KILL))
        {
            Some(Ok(())) => format!("The storage service ({pid}) killed.\n"),
            Some(Err(e)) => format!("dbgkill: {e}\n"),
            None => "dbgkill: no process\n".into(),
        };
    }
    let jobs = stg::Client::active_jobs(stg).unwrap_or_default();
    let Some(j) = jobs
        .iter()
        .find(|j| j.name == want || format!("{:06}", j.number) == want)
    else {
        return format!("no active job {want}\n");
    };
    let r = rustix::process::Pid::from_raw(i32::try_from(j.pid).unwrap_or(0))
        .ok_or_else(|| "no process".to_string())
        .and_then(|pid| {
            rustix::process::kill_process(pid, rustix::process::Signal::KILL)
                .map_err(|e| e.to_string())
        });
    match r {
        Ok(()) => format!("Job {:06}/{}/{} killed.\n", j.number, j.user, j.name),
        Err(e) => format!("dbgkill: {e}\n"),
    }
}

/// Execute one command line; its reply. A failure sets the job's
/// `failed` flag for the bridge (`stgsvc::exec::run_checked`).
pub fn reply(system: &mut System, line: &str) -> String {
    answer(system, line).unwrap_or_else(|e| {
        system.svc.failed = true;
        e
    })
}

/// Execute one command line; its output, `Err` when it failed.
fn answer(system: &mut System, line: &str) -> Out {
    let mut words = line.split_whitespace();
    let cmd = words.next().unwrap_or("");
    let args: Vec<&str> = words.collect();
    // The console's own words (`procs::svcjob::LOCAL`) never reach the
    // bridge: their failures stay plain text.
    Ok(match (cmd, args.as_slice()) {
        ("", _) => String::new(),
        ("help", _) => format!(
            "{HELP}{}{HELP_DB}{}{}{}{}{}{}{}{}{}",
            ifs::HELP,
            ile::HELP,
            work::HELP,
            msgq::HELP,
            msgq::HELP_RPYL,
            sbs::HELP,
            jobq::HELP,
            spool::HELP,
            security::HELP_AUDIT,
            authority::HELP
        ),
        ("release", _) => format!("{}\n", release::full()),
        ("srcs", []) => system.log.dump(),
        ("srcs", ["table"]) => src_table(),
        ("procstat", rest) => procstat::command(system, rest),
        ("hist", _) => hist(system),
        ("hw", _) => {
            let hw = system.hw_refreshed(true);
            format!(
                "{}\n{}\nDisplay: {}\n",
                hw.dump(),
                crate::net::dump(&system.links),
                crate::ipl::display::describe(system)
            )
        }
        ("lic", _) => lic_dump(system),
        ("qshwqual", rest) => crate::ipl::hwqual::command(system, rest),
        ("sysval", rest) => sysval(system, rest)?,
        ("mode", [m]) => mode(system, m),
        ("screen", _) => crate::ipl::display::dump(system),
        ("tn5250", rest) => crate::ipl::link::command(system, rest),
        ("key", [name]) => key(system, name),
        ("type", _) => type_text(system, line),
        ("dbgkill", _) => dbgkill(system, line),
        ("vrtout", [dev, path]) => vrtout(dev, path)?,
        ("pwrdwn", []) => power::down(system, false),
        ("pwrdwn", ["restart"]) => power::down(system, true),
        ("asp", ["threshold", p]) => storage::asp_threshold(system, p)?,
        ("asp", _) => storage::asp(system),
        ("unit", rest) => storage::unit(system, rest)?,
        ("mirror", rest) => storage::mirror(system, rest)?,
        ("lib", ["ls"]) => objects::lib_ls(system)?,
        ("obj", rest) => objects::obj(system, rest)?,
        ("dtaara", rest) => objects::dtaara_cmd(system, rest)?,
        ("dtaq", rest) => objects::dtaq_cmd(system, rest)?,
        ("usrspc", rest) => objects::usrspc_cmd(system, rest)?,
        ("rclstg", rest) => storage::rclstg(system, rest)?,
        ("chkstg", _) => storage::chkstg(system)?,
        ("txn", ["stats"]) => storage::txn_stats(system)?,
        ("sysdump", rest) => sysdump(system, rest)?,
        ("liclog", rest) => liclog(rest),
        ("ifs", rest) => ifs::command(system, rest, line)?,
        _ => {
            // The database's words set the flag themselves.
            if let Some(reply) = db::command(system, cmd, &args, line) {
                return Ok(reply);
            }
            ile::command(system, cmd, &args, line)
                .or_else(|| work::command(system, cmd, line))
                .or_else(|| work::libl_command(system, cmd, line))
                .or_else(|| msgq::command(system, cmd, line))
                .or_else(|| msgq::rpyl_command(system, cmd, line))
                .or_else(|| sbs::command(system, cmd, line))
                .or_else(|| jobq::command(system, cmd, line))
                .or_else(|| spool::command(system, cmd, line))
                .or_else(|| security::audit_command(system, cmd, line))
                .or_else(|| authority::command(system, cmd, line))
                .unwrap_or_else(|| Err(format!("Unknown command '{cmd}'. Type help.\n")))?
        }
    })
}

/// Commands that work while a menu or DST owns the serial line; any
/// other line is typed into the current field. Returns whether the
/// line was a command.
pub fn during_menu(system: &mut System, line: &str) -> bool {
    let word = line.split_whitespace().next().unwrap_or("");
    let is_command = matches!(
        word,
        "screen"
            | "key"
            | "type"
            | "srcs"
            | "hw"
            | "lic"
            | "hist"
            | "help"
            | "release"
            | "asp"
            | "unit"
            | "mirror"
    );
    if is_command && system.boot.svc {
        handle(system, line);
    }
    is_command && system.boot.svc
}

/// `key NAME`: a 5250 key on the console.
fn key(system: &mut System, name: &str) -> String {
    use console::Key;
    let lower = name.to_ascii_lowercase();
    let key = match lower.as_str() {
        "enter" => Key::Enter,
        "tab" => Key::FieldAdvance,
        "backtab" => Key::FieldBackspace,
        "fieldexit" => Key::FieldExit,
        "home" => Key::Home,
        "left" => Key::Left,
        "right" => Key::Right,
        "up" => Key::Up,
        "down" => Key::Down,
        "pageup" | "rolldown" => Key::PageUp,
        "pagedown" | "rollup" => Key::PageDown,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "insert" => Key::Insert,
        "reset" => Key::Reset,
        "attn" => Key::Attention,
        "sysreq" => Key::SysReq,
        f if f.starts_with('f') => match f[1..].parse::<u8>() {
            Ok(n) if (1..=24).contains(&n) => Key::Function(n),
            _ => return format!("Unknown key '{name}'\n"),
        },
        _ => return format!("Unknown key '{name}'\n"),
    };
    system.show(console::Command::Virtual(key));
    String::new()
}

/// `type TEXT`: the rest of the line into the current field.
fn type_text(system: &mut System, line: &str) -> String {
    let text = line
        .trim_start()
        .strip_prefix("type")
        .unwrap_or("")
        .trim_start();
    for c in text.trim_end().chars() {
        system.show(console::Command::Virtual(console::Key::Char(c)));
    }
    String::new()
}

fn hist(system: &mut System) -> String {
    let Some((_, record)) = system.lic.as_ref() else {
        return "LIC partition not attached\n".to_string();
    };
    if record.history.is_empty() {
        return "No IPL history\n".to_string();
    }
    let mut s =
        String::from("  #  start       end         type mode    slot final     outcome   text\n");
    for (i, h) in record.history.iter().enumerate() {
        let text = src::lookup(h.final_src_str()).map_or("", |s| s.text);
        let _ = writeln!(
            s,
            "{:3}  {:<11} {:<11} {:<4} {:<7} {:<4} {:<9} {:<10} {text}",
            i + 1,
            h.start_time,
            h.end_time,
            format!("{:?}", h.ipl_type),
            format!("{:?}", h.mode),
            format!("{:?}", h.slot),
            h.final_src_str(),
            format!("{:?}", h.outcome),
        );
    }
    s
}

fn src_table() -> String {
    let mut s = String::new();
    for e in src::TABLE {
        let _ = writeln!(s, "{}  {:<10} {}", e.code, format!("{:?}", e.phase), e.text);
    }
    s
}

fn lic_dump(system: &mut System) -> String {
    let Some((_, record)) = system.lic.as_ref() else {
        return "LIC partition not attached\n".to_string();
    };
    let h = &record.header;
    let mut out = format!(
        "sequence        {}\n\
         ipl_in_progress {}\n\
         last_ipl_type   {:?}\n\
         last_ipl_mode   {:?}\n\
         last_slot       {:?}\n\
         last_good_slot  {:?}\n\
         next_mode       {:?}\n\
         ipl_count       {}\n\
         abnormal_count  {}\n\
         install_time    {}\n\
         history         {} record(s)\n\
         tlvs            {} entr(ies)\n",
        record.sequence,
        h.ipl_in_progress,
        h.last_ipl_type,
        h.last_ipl_mode,
        h.last_slot,
        h.last_good_slot,
        h.next_mode,
        h.ipl_count,
        h.abnormal_count,
        h.install_time,
        record.history.len(),
        record.tlvs.len()
    );
    for t in &record.tlvs {
        let _ = writeln!(out, "  tlv {:#06x} ({} bytes)", t.tag, t.data.len());
    }
    out
}

fn sysval(system: &mut System, args: &[&str]) -> Out {
    let Some(vals) = system.sysvals.as_mut() else {
        return Err("System values not loaded\n".to_string());
    };
    match args {
        [] => Err("Usage: sysval NAME [VALUE]\n".to_string()),
        [name] => {
            let name = name.to_ascii_uppercase();
            match vals.get(&name) {
                Ok(v) => {
                    let text = vals.catalog().get(&name).map_or("", |e| e.text.as_str());
                    Ok(format!("{name}: {v}\n  {text}\n"))
                }
                Err(e) => Err(err_line(e)),
            }
        }
        [name, rest @ ..] => sysval_set(system, name, &rest.join(" ")),
    }
}

/// Change system value `name` to `value` (a blank one too): checked,
/// audited and saved. The line the console shows, `Err` when refused.
pub(crate) fn sysval_set(system: &mut System, name: &str, value: &str) -> Out {
    let Some(vals) = system.sysvals.as_mut() else {
        return Err("System values not loaded\n".to_string());
    };
    let name = name.to_ascii_uppercase();
    let security = vals
        .catalog()
        .get(&name)
        .is_some_and(|e| e.group == sysval::Group::Sec);
    let actor = crate::stgsvc::security::actor();
    let dst =
        crate::stgsvc::security::dst_allows_sysval_changes(system.lic.as_ref().map(|(_, r)| r));
    sec::sysval::require_change(actor.as_ref(), &name, security, dst).map_err(err_line)?;
    let journal = crate::stgsvc::security::audit_journal_exists(system);
    sec::sysval::validate(&name, value, journal).map_err(err_line)?;
    // Remote power-on needs a line or modem the system can be woken
    // through; QS/400 has none, so only 0 is taken.
    if name == "QRMTIPL" && value.trim() != "0" {
        return Err(format!(
            "CPF1076 {name} cannot be 1: this system has no remote power-on line\n"
        ));
    }
    let Some(vals) = system.sysvals.as_mut() else {
        return Err("System values not loaded\n".to_string());
    };
    let before = vals.get(&name).map(|v| v.text()).unwrap_or_default();
    match vals.set_text(&name, value) {
        Ok(effect) => {
            let now = vals.get(&name).map(|v| v.text()).unwrap_or_default();
            sec::audit::record(
                sec::audit::Event::new(sec::audit::Kind::Sv)
                    .set("ETYP", "A")
                    .set("SYSV", name.as_str())
                    .set("NVAL", now.as_str())
                    .set("OVAL", before.as_str()),
            );
            let saved = crate::ipl::sysvals::save(system);
            if saved.is_ok() && system.role == crate::ipl::system::Role::Storage {
                let data = wm::joblog::data(&[(&name, 10), (&before, 80), (&now, 80)]);
                let who = crate::stgsvc::msgs::sender(system, system.current_job);
                crate::stgsvc::hist::system_message(system, "CPF1806", &data, "04", who);
            }
            let when = match effect {
                sysval::Effect::Immediate => "",
                sysval::Effect::NextIpl => " (takes effect at the next IPL)",
            };
            // Set though not saved: it holds until the next IPL.
            Ok(match saved {
                Ok(()) => format!("{name} set to {now}{when}\n"),
                Err(e) => format!("{name} set to {now}{when}, but not saved: {e}\n"),
            })
        }
        // IBM's escape for a value the system value does not take.
        Err(e) => Err(format!("CPF1076 {e}\n")),
    }
}

fn mode(system: &mut System, m: &str) -> String {
    let mode = match m {
        "manual" => IplMode::Manual,
        "normal" => IplMode::Normal,
        _ => return "Usage: mode manual|normal\n".to_string(),
    };
    match lic::set_next_mode(system, mode) {
        Ok(()) => format!("Next IPL will be {mode:?}\n"),
        Err(e) => format!("Cannot set mode: {e}\n"),
    }
}

/// `sysdump`: the main storage dump manager's functions.
fn sysdump(system: &mut System, rest: &[&str]) -> Out {
    let lines = |r: Result<Vec<String>, String>| {
        r.map(|v| {
            v.iter().fold(String::new(), |mut acc, l| {
                acc.push_str(l);
                acc.push('\n');
                acc
            })
        })
        .map_err(err_line)
    };
    match rest {
        [] | ["take"] => crate::stgsvc::dumps::take(system, "Taken from the service console")
            .map(|n| format!("System dump {n} taken.\n"))
            .map_err(err_line),
        ["list"] => lines(crate::stgsvc::dumps::list(system).map(|v| {
            v.into_iter()
                .map(|d| format!("{}  {:>8} bytes  {}", d.name, d.size, d.text))
                .collect()
        })),
        ["show", n] => lines(crate::stgsvc::dumps::show(system, n)),
        ["delete", n] => crate::stgsvc::dumps::delete(system, n)
            .map(|()| format!("System dump {n} deleted.\n"))
            .map_err(err_line),
        ["copy", n, to] => crate::stgsvc::dumps::copy(system, n, to)
            .map(|m| format!("{m}\n"))
            .map_err(err_line),
        _ => {
            Err("Usage: sysdump [take|list|show NAME|delete NAME|copy NAME DEV|LIB/SAVF]\n".into())
        }
    }
}

/// `liclog [MAJOR]`.
fn liclog(rest: &[&str]) -> String {
    let major = rest
        .first()
        .and_then(|m| u16::from_str_radix(m, 16).ok())
        .unwrap_or(0);
    crate::stgsvc::liclog::entries(major)
        .iter()
        .map(|e| crate::stgsvc::liclog::line(e) + "\n")
        .collect()
}
