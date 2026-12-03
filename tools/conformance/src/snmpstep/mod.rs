// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The SNMP steps of the disk suite (`docs/SNMP.md` §12, wave 3), on the
//! main guest:
//!
//! | Step | What |
//! |---|---|
//! | 211 | `CHGSNMPA`, a write community, the inform user, `STRTCPSVR *SNMP`: `QTMSNMP` and `QSNMPSA` as `QTCP`; the agent answers over a UDP forward; `coldStart` on the host's 162, as a v1 trap and an acknowledged v3 inform |
//! | 212 | `snmptest` from the host: the users `ADDUSRSNMP` takes, VACM rules (a write rule, an exclusion seen), the read, errors, v3 and set suites; `authenticationFailure` on the host |
//! | 213 | a `SET` of `sysContact` kept: read back, in `CHGSNMPA`'s prompt, `TCP4015` to `QSYSOPR`, after an `ENDTCPSVR`/`STRTCPSVR` (`warmStart`); `linkUp` after the link is cut and restored |
//! | 214 | message traps from `msgtrap.conf`; the trap manager (`STRTRPMGR`, a trap from the host to the guest's 162, `LOGTRP`), `DSPJRN` of `QUSRSYS/QSNMP` to a `QATOSLOG` outfile, `ENDTRPMGR` |
//! | 215 | in the guest: an ILE program over `QTOMEAPI`, the QSH `snmp*` tools against the guest's own agent |
//! | 216 | Navigator's SNMP pages and QAP version 14's `Snmp` over the network |
//! | 217 | `NETSTAT`'s 161 and 162 (`QSYS2.NETSTAT_INFO`), `QSSECCHK`'s `SNMP` area, `ENDTCPSVR *SNMP` |
//! | 218 | `snmptest bench` and a bulk walk of the whole tree from the host |
//!
//! The host's trap port is 162: the steps run in a user and network
//! namespace of their own where the harness may bind it
//! (`unshare -rn`), since `TRPMGR` sends to 162 only. Without it the
//! steps that need traps on the host say so.

mod admin;
mod more;
mod prog;
mod steps;
pub(crate) mod tool;

use std::time::{Duration, Instant};

use snmp::client::{Client, Options, Security};
use snmp::msg::Version;
use snmp::oid::Oid;
use snmp::value::Value;

use crate::qemu::session::Session;

/// The command time-out of the console.
pub(crate) const CMD: Duration = crate::steps::CMD;
/// A command that starts or ends jobs.
pub(crate) const SLOW: Duration = Duration::from_secs(120);
/// The guest's view of the host (QEMU's user network).
pub(crate) const HOST: &str = "10.0.2.2";
/// The community the steps write with, admitted from the host only.
pub(crate) const WRITE_COM: &str = "qs400rw";
/// The contact `CHGSNMPA` sets.
pub(crate) const CONTACT: &str = "QS400 operations, step 211";
/// The user the agent informs the host as.
pub(crate) const INFORM_USER: &str = "STINFORM";
/// Its `snmptest` description.
pub(crate) const INFORM_SPEC: &str = "STINFORM:sha:auth-stinform:aes:priv-stinform";
/// `sysDescr.0`, `sysContact.0`.
pub(crate) const SYS_DESCR: &str = "1.3.6.1.2.1.1.1.0";
pub(crate) const SYS_CONTACT: &str = "1.3.6.1.2.1.1.4.0";

/// What the steps set up, for the next ones.
#[derive(Default)]
pub(crate) struct State {
    /// The attributes, the write community and the inform user made.
    pub configured: bool,
    /// The host port forwarded to the guest's 161.
    pub agent_port: Option<u16>,
    /// The host port forwarded to the guest's 162.
    pub trap_port: Option<u16>,
    /// The listener on the host's 162.
    pub listener: Option<tool::Listener>,
    /// The v3 users `ADDUSRSNMP` made, as `snmptest` takes them.
    pub users: Vec<String>,
}

/// Escape (`CPF`) or diagnostic (`CPD`) messages in a command's output.
pub(crate) fn errors(out: &str) -> Vec<&str> {
    crate::nfsstep::errors(out)
}

/// A command that must end without an escape or diagnostic message.
pub(crate) fn clean(s: &mut Session, line: &str, limit: Duration) -> Result<String, String> {
    let out = s.command(line, limit)?;
    let bad = errors(&out);
    if bad.is_empty() {
        Ok(out)
    } else {
        Err(format!("{line}: {}\n{out}", bad.join("; ")))
    }
}

/// A command that must send one of `ids`.
pub(crate) fn want(
    s: &mut Session,
    line: &str,
    ids: &[&str],
    limit: Duration,
) -> Result<String, String> {
    crate::nfsstep::want(s, line, ids, limit)
}

/// `QSH CMD(script)`: its output and whether it ended with status 0.
pub(crate) fn qsh(
    s: &mut Session,
    script: &str,
    limit: Duration,
) -> Result<(bool, String), String> {
    debug_assert!(!script.contains('\''));
    let out = s.command(&format!("QSH CMD('{script}')"), limit)?;
    Ok((out.contains("exit status 0."), out))
}

/// A v1 or v2c client to the host port `port`.
pub(crate) fn community(port: u16, version: Version, com: &str) -> Result<Client, String> {
    Client::new(
        ([127, 0, 0, 1], port).into(),
        Security::Community {
            version,
            community: com.as_bytes().to_vec(),
        },
        Options {
            timeout: Duration::from_secs(2),
            retries: 2,
            ..Options::default()
        },
    )
    .map_err(|e| e.to_string())
}

/// The value of `oid` by Get.
pub(crate) fn get(c: &mut Client, oid: &str) -> Result<Value, String> {
    let o: Oid = oid.parse().map_err(|e| format!("{oid}: {e:?}"))?;
    let p = c.get(&[o]).map_err(|e| format!("get {oid}: {e}"))?;
    if p.error_status != 0 {
        return Err(format!(
            "get {oid}: error status {} at {}",
            p.error_status, p.error_index
        ));
    }
    p.varbinds
        .into_iter()
        .next()
        .map(|v| v.value)
        .ok_or_else(|| format!("get {oid}: no binding"))
}

/// A value as text.
pub(crate) fn text(v: &Value) -> String {
    match v {
        Value::OctetString(b) => String::from_utf8_lossy(b).into_owned(),
        other => format!("{other:?}"),
    }
}

/// Waits until the agent on host port `port` answers `public`; its
/// `sysDescr`.
pub(crate) fn wait_agent(port: u16, limit: Duration) -> Result<String, String> {
    let end = Instant::now() + limit;
    loop {
        let r = community(port, Version::V2c, "public").and_then(|mut c| get(&mut c, SYS_DESCR));
        match r {
            Ok(v) => return Ok(text(&v)),
            Err(e) if Instant::now() > end => return Err(format!("the agent: {e}")),
            Err(_) => std::thread::sleep(Duration::from_millis(500)),
        }
    }
}

/// The `WRKACTJOB` line of `name`, waiting for it.
pub(crate) fn job_line(s: &mut Session, name: &str) -> Result<String, String> {
    crate::netsvrstep::job_line(s, name)
}

/// Waits for `name` to leave `WRKACTJOB`.
pub(crate) fn job_gone(s: &mut Session, name: &str) -> Result<(), String> {
    crate::netsvrstep::job_gone(s, name)
}

/// What the guest shows when a step fails: the SNMP jobs' logs,
/// `QSYSOPR`, the jobs, the ports and the serial log's end, in
/// `snmp-<step>.txt`; its path.
pub(crate) fn dump(dir: &std::path::Path, step: &str, s: &mut Session, extra: &str) -> String {
    use std::fmt::Write as _;
    let mut text = String::new();
    if !extra.is_empty() {
        let _ = write!(text, "=== the host\n{extra}\n");
    }
    for c in [
        "svc.dspjoblog JOB(QTMSNMP)",
        "svc.dspjoblog JOB(QSNMPSA)",
        "svc.dspjoblog JOB(QTMSNMPTRP)",
        "DSPMSG MSGQ(QSYSOPR)",
        "wrkactjob",
        "svc.sql SELECT * FROM QSYS2/NETSTAT_INFO WHERE LOCAL_PORT IN (161, 162);",
        "svc.ifs ls /QIBM/UserData/OS400/SNMP",
    ] {
        let _ = writeln!(text, "=== {c}");
        match s.command(c, Duration::from_secs(30)) {
            Ok(out) => {
                let _ = writeln!(text, "{out}");
            }
            Err(e) => {
                let _ = writeln!(text, "(no answer: {e})");
                break;
            }
        }
    }
    let _ = std::fs::write(dir.join(format!("snmp-{step}.serial.txt")), &s.log);
    let path = dir.join(format!("snmp-{step}.txt"));
    match std::fs::write(&path, text) {
        Ok(()) => path.display().to_string(),
        Err(e) => format!("{} not written: {e}", path.display()),
    }
}
