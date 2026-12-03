// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Steps 211 to 218 on the main guest. Each sets up what it needs when an
//! earlier one did not (`--only` runs any of them alone): the
//! attributes, the agent and the forwards.

use std::time::{Duration, Instant};

use snmp::client::{Client, KeySource, Options, Security, UsmCredentials};
use snmp::msg::Version;
use snmp::oid::Oid;
use snmp::usm::{AuthProtocol, SecurityLevel};
use snmp::value::{Value, VarBind};

use super::tool::{self, Listener, Outcome};
use super::{
    CMD, CONTACT, HOST, INFORM_SPEC, INFORM_USER, SLOW, SYS_CONTACT, SYS_DESCR, WRITE_COM, clean,
    community, dump, get, job_gone, job_line, text, wait_agent, want,
};
use crate::qemu::session::Session;
use crate::steps::Suite;

/// How long a run of `snmptest` may take.
const RUN_LIMIT: Duration = Duration::from_mins(20);
/// How long a notification may take to reach the host.
const TRAP_WAIT: Duration = Duration::from_secs(30);
/// The user the set suite writes as, and the VACM rule that lets it.
const WRITER: &str = "STSHA";
/// The user a VACM rule keeps out of the running software.
const NARROWED: &str = "STMD5";
/// `hrSWRunName`'s column.
const HR_SWRUN_NAME: &str = "1.3.6.1.2.1.25.4.2.1.2";
/// Scenarios that fail against the agent on main, each a finding in
/// `docs/SNMP.md` §13: reported, not failing the step.
const KNOWN: &[&str] = &[];

/// `snmptest`'s protocol word for an `AUTPCL` or `PVYPCL` value.
fn proto_word(cl: &str) -> Option<&'static str> {
    Some(match cl {
        "*HMACMD5" => "md5",
        "*HMACSHA" => "sha",
        "*HMACSHA224" => "sha224",
        "*HMACSHA256" => "sha256",
        "*HMACSHA384" => "sha384",
        "*HMACSHA512" => "sha512",
        "*CBCDES" => "des",
        "*CFBAES" => "aes",
        "*CFBAES192" => "aes192",
        "*CFBAES256" => "aes256",
        _ => return None,
    })
}

/// A keyword's value in a command line: `KWD(value)`, quotes taken off.
fn kwd<'a>(line: &'a str, k: &str) -> Option<&'a str> {
    let at = line.find(&format!("{k}("))? + k.len() + 1;
    let rest = &line[at..];
    let end = rest.find(')')?;
    Some(rest[..end].trim_matches('\''))
}

/// The `snmptest` description of the user an `ADDUSRSNMP` line makes.
fn user_spec(line: &str) -> Option<String> {
    let name = kwd(line, "USRNAME")?;
    let auth = kwd(line, "AUTPCL")?;
    if auth == "*NONE" {
        return Some(name.to_string());
    }
    let mut s = format!("{name}:{}:{}", proto_word(auth)?, kwd(line, "AUTPWD")?);
    let pvy = kwd(line, "PVYPCL")?;
    if pvy != "*NONE" {
        s = format!("{s}:{}:{}", proto_word(pvy)?, kwd(line, "PVYPWD")?);
    }
    Some(s)
}

/// A v3 client as `name` with an authentication password.
fn usm(port: u16, name: &str, auth: AuthProtocol, pw: &str) -> Result<Client, String> {
    Client::new(
        ([127, 0, 0, 1], port).into(),
        Security::Usm {
            user: UsmCredentials {
                name: name.as_bytes().to_vec(),
                auth: Some((auth, KeySource::Password(pw.as_bytes().to_vec()))),
                privacy: None,
            },
            level: SecurityLevel::AuthNoPriv,
            context_name: Vec::new(),
            context_engine_id: None,
        },
        Options {
            timeout: Duration::from_secs(3),
            retries: 2,
            ..Options::default()
        },
    )
    .map_err(|e| e.to_string())
}

/// The first binding of a `GetNext` of `oid`.
fn next(c: &mut Client, oid: &str) -> Result<VarBind, String> {
    let o: Oid = oid.parse().map_err(|e| format!("{oid}: {e:?}"))?;
    let p = c
        .get_next(&[o])
        .map_err(|e| format!("getnext {oid}: {e}"))?;
    p.varbinds
        .into_iter()
        .next()
        .ok_or_else(|| format!("getnext {oid}: no binding"))
}

/// Sets `sysContact` to `value` with the write community; the status.
fn set_contact(port: u16, value: &str) -> Result<i32, String> {
    let mut c = community(port, Version::V2c, WRITE_COM)?;
    let p = c
        .set(vec![VarBind {
            oid: SYS_CONTACT.parse().map_err(|e| format!("{e:?}"))?,
            value: Value::OctetString(value.as_bytes().to_vec()),
        }])
        .map_err(|e| format!("set sysContact: {e}"))?;
    Ok(p.error_status)
}

#[allow(clippy::unused_self, clippy::too_many_lines)] // the steps share one signature
impl Suite {
    /// A step's result, with the guest's state written out when it failed.
    pub(super) fn snmp_checked(
        &self,
        s: &mut Session,
        step: &str,
        r: Result<String, String>,
    ) -> Result<String, String> {
        r.map_err(|e| {
            let host = self
                .snmp
                .borrow()
                .listener
                .as_ref()
                .map(Listener::text)
                .unwrap_or_default();
            let path = dump(&self.out_dir, step, s, &host);
            format!("{e}\n(guest state: {path})")
        })
    }

    /// The attributes, the write community and the inform user, unless
    /// an earlier step made them; the listener on the host's 162.
    pub(super) fn snmp_configure(&self, s: &mut Session) -> Result<(), String> {
        if self.snmp.borrow().listener.is_none() {
            let l = Listener::start(162, INFORM_SPEC).map_err(|e| {
                format!("{e} (the steps bind the host's 162: run them under `unshare -rn`, or after `sysctl net.ipv4.ip_unprivileged_port_start=0`)")
            })?;
            self.snmp.borrow_mut().listener = Some(l);
        }
        if self.snmp.borrow().configured {
            return Ok(());
        }
        crate::nfsstep::full_log(s)?;
        let _ = s.command(&format!("RMVUSRSNMP USRNAME({INFORM_USER})"), CMD);
        want(
            s,
            &format!(
                "ADDUSRSNMP USRNAME({INFORM_USER}) AUTPCL(*HMACSHA) AUTPWD('auth-stinform') PVYPCL(*CFBAES) PVYPWD('priv-stinform')"
            ),
            &["TCP4024"],
            CMD,
        )?;
        want(
            s,
            &format!(
                "CHGSNMPA SYSCONTACT('{CONTACT}') SYSLOC('QEMU') SNDAUTTRP(*YES) LOGSET(*YES) LOGTRP(*YES) ALWSNMPV3(*YES) TRPMGR(('{HOST}' '255.255.255.255' 'public' *YES *TRAPV1) ('{HOST}' '255.255.255.255' '{INFORM_USER}' *NO *INFORMV3))"
            ),
            &["TCP401F"],
            CMD,
        )?;
        let _ = s.command(&format!("RMVCOMSNMP COM('{WRITE_COM}')"), CMD);
        want(
            s,
            &format!(
                "ADDCOMSNMP COM('{WRITE_COM}') INTNETADR(('{HOST}' '255.255.255.255')) OBJACC(*WRITE)"
            ),
            &["TCP4051"],
            CMD,
        )?;
        self.snmp.borrow_mut().configured = true;
        Ok(())
    }

    /// The forward of 161, made once.
    pub(super) fn snmp_port(&self) -> Result<u16, String> {
        if let Some(p) = self.snmp.borrow().agent_port {
            return Ok(p);
        }
        let p = crate::smallsvr::forward_udp(self, 161)?;
        self.snmp.borrow_mut().agent_port = Some(p);
        Ok(p)
    }

    /// The agent running and answering; its host port.
    pub(super) fn snmp_ensure(&self, s: &mut Session) -> Result<u16, String> {
        self.snmp_configure(s)?;
        let out = s.command("STRTCPSVR SERVER(*SNMP)", SLOW)?;
        if !out.contains("TCP1A07") && !out.contains("TCP400B") {
            return Err(format!("STRTCPSVR SERVER(*SNMP):\n{out}"));
        }
        let port = self.snmp_port()?;
        wait_agent(port, Duration::from_secs(60))?;
        Ok(port)
    }

    /// Step 211: the agent started, its jobs, its first answer and its
    /// `coldStart`.
    pub(crate) fn snmp_start(&self, s: &mut Session) -> Result<String, String> {
        let r = self.snmp_start_body(s);
        self.snmp_checked(s, "211", r)
    }

    fn snmp_start_body(&self, s: &mut Session) -> Result<String, String> {
        self.snmp_configure(s)?;
        let mark = self
            .snmp
            .borrow()
            .listener
            .as_ref()
            .map_or(0, Listener::mark);
        let started = Instant::now();
        want(s, "STRTCPSVR SERVER(*SNMP)", &["TCP1A07"], SLOW)?;
        let agent = job_line(s, "QTMSNMP")?;
        let sub = job_line(s, "QSNMPSA")?;
        for l in [&agent, &sub] {
            if !l.contains("QTCP") {
                return Err(format!("not QTCP's: {l}"));
            }
        }
        let port = self.snmp_port()?;
        let descr = wait_agent(port, Duration::from_secs(60))?;
        let answered = started.elapsed();
        if !descr.starts_with("QS/400 V") {
            return Err(format!("sysDescr: {descr:?}"));
        }
        let mut c = community(port, Version::V2c, "public")?;
        let contact = text(&get(&mut c, SYS_CONTACT)?);
        if contact != CONTACT {
            return Err(format!("sysContact: {contact:?}, want {CONTACT:?}"));
        }
        // The subagent's tree: hrSystemUptime, once QSNMPSA has
        // registered (it tries every 2 s from its start).
        let until = Instant::now() + Duration::from_secs(30);
        let up = loop {
            let up = get(&mut c, "1.3.6.1.2.1.25.1.1.0")?;
            if matches!(up, Value::TimeTicks(_)) || Instant::now() > until {
                break up;
            }
            std::thread::sleep(Duration::from_secs(1));
        };
        if !matches!(up, Value::TimeTicks(_)) {
            return Err(format!("hrSystemUptime after 30 s: {up:?}"));
        }
        let st = self.snmp.borrow();
        let l = st.listener.as_ref().ok_or("no listener")?;
        let v1 = l.wait(mark, &["coldStart", "v1"], TRAP_WAIT)?;
        let inform = l.wait(mark, &["coldStart", "acknowledged"], TRAP_WAIT)?;
        Ok(format!(
            "QTMSNMP and QSNMPSA as QTCP, answering {:.1}s after STRTCPSVR: {descr}; coldStart on the host: {} | {}",
            answered.as_secs_f64(),
            v1.lines().next().unwrap_or(""),
            inform.lines().next().unwrap_or("")
        ))
    }

    /// Step 212: `snmptest` from the host with the users `ADDUSRSNMP`
    /// takes and two VACM rules.
    pub(crate) fn snmp_snmptest(&self, s: &mut Session) -> Result<String, String> {
        let r = self.snmp_snmptest_body(s);
        self.snmp_checked(s, "212", r)
    }

    fn snmp_snmptest_body(&self, s: &mut Session) -> Result<String, String> {
        let port = self.snmp_ensure(s)?;
        let users = tool::run(&["users".into()], CMD)?;
        let mut made = Vec::new();
        let mut refused = Vec::new();
        for line in users.out.lines().filter(|l| l.starts_with("ADDUSRSNMP")) {
            let name = kwd(line, "USRNAME").unwrap_or("?");
            let _ = s.command(&format!("RMVUSRSNMP USRNAME({name})"), CMD);
            let out = s.command(line, CMD)?;
            if out.contains("TCP4024")
                || (crate::nfsstep::errors(&out).is_empty() && !out.contains("TCP40"))
            {
                made.push(user_spec(line).ok_or_else(|| format!("no user in {line}"))?);
            } else {
                refused.push(name.to_string());
            }
        }
        // The protocols the commands take (7.5's): MD5, SHA, SHA-256 and
        // SHA-512 with DES or AES-128.
        let want_made = 13;
        if made.len() != want_made {
            return Err(format!(
                "ADDUSRSNMP made {} users, want {want_made}: {made:?}; refused {refused:?}",
                made.len()
            ));
        }
        for (rule, words) in [
            (
                "STWRITE",
                format!("ACCTYPE(*INCLUDE) VIEWTYPE(*WRITE) OBJID(*SYSTEM) USRNAME({WRITER})"),
            ),
            (
                "STEXCL",
                format!("ACCTYPE(*EXCLUDE) VIEWTYPE(*READ) OBJID(*HOSTSFW) USRNAME({NARROWED})"),
            ),
        ] {
            let _ = s.command(&format!("RMVVACSNMP RULNAME({rule})"), CMD);
            clean(s, &format!("ADDVACSNMP RULNAME({rule}) {words}"), CMD)?;
        }
        self.snmp.borrow_mut().users.clone_from(&made);
        // The configuration reaches the agent within a second.
        std::thread::sleep(Duration::from_secs(2));
        // The exclusion: hrSWRun is not in STMD5's view, the system is.
        let mut narrowed = usm(port, NARROWED, AuthProtocol::Md5, "auth-stmd5")?;
        let d = get(&mut narrowed, SYS_DESCR)?;
        let sw = next(&mut narrowed, HR_SWRUN_NAME)?;
        if sw.oid.to_string().starts_with(HR_SWRUN_NAME) {
            return Err(format!("{NARROWED} reads hrSWRun past its rule: {sw:?}"));
        }
        let mark = self
            .snmp
            .borrow()
            .listener
            .as_ref()
            .map_or(0, Listener::mark);
        let args: Vec<String> = [
            "run",
            "--target",
            &format!("127.0.0.1:{port}"),
            "--agent-port",
            "161",
            "--users",
            &made.join(","),
            "-u",
            WRITER,
            "--write-community",
            WRITE_COM,
            "--suite",
            "read,errors,v3,set",
            "--timeout",
            "5",
            "--retries",
            "2",
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        let started = Instant::now();
        let run = tool::run(&args, RUN_LIMIT)?;
        let took = started.elapsed();
        let o = Outcome::of(&run.out);
        let _ = std::fs::write(self.out_dir.join("snmp-212-snmptest.txt"), run.text());
        let new: Vec<&String> = o
            .failed
            .iter()
            .filter(|l| {
                !KNOWN
                    .iter()
                    .any(|k| l.split(':').next() == Some(&format!("fail {k}")))
            })
            .collect();
        if !new.is_empty() || o.ok.is_empty() {
            return Err(format!(
                "snmptest: {} failed:\n{}\n{}",
                new.len(),
                new.iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
                run.text()
            ));
        }
        let st = self.snmp.borrow();
        let l = st.listener.as_ref().ok_or("no listener")?;
        let auth = l.wait(mark, &["authenticationFailure"], TRAP_WAIT)?;
        Ok(format!(
            "{} users made ({} refused: {}), {} VACM rules; snmptest read, errors, v3, set: {} ok, {} known failures, {} skipped in {:.0}s ({NARROWED} sees {} but not hrSWRun); {}",
            made.len(),
            refused.len(),
            refused.join(" "),
            2,
            o.ok.len(),
            o.failed.len(),
            o.skipped.len(),
            took.as_secs_f64(),
            text(&d).split_whitespace().next().unwrap_or(""),
            auth.lines().next().unwrap_or("")
        ))
    }

    /// Step 213: a `SET` of `sysContact` kept: read back, in `CHGSNMPA`'s
    /// prompt and in `QSYSOPR`; kept across a restart of the agent, whose
    /// trap is `warmStart`; `linkUp` once the link comes back.
    pub(crate) fn snmp_set_kept(&self, s: &mut Session) -> Result<String, String> {
        let r = self.snmp_set_kept_body(s);
        self.snmp_checked(s, "213", r)
    }

    fn snmp_set_kept_body(&self, s: &mut Session) -> Result<String, String> {
        let port = self.snmp_ensure(s)?;
        let value = "Kept by an SNMP SET, step 213";
        let status = set_contact(port, value)?;
        if status != 0 {
            return Err(format!("set sysContact: error status {status}"));
        }
        let mut c = community(port, Version::V2c, "public")?;
        let back = text(&get(&mut c, SYS_CONTACT)?);
        if back != value {
            return Err(format!("sysContact read back {back:?}"));
        }
        let ops = s.command("DSPMSG MSGQ(QSYSOPR)", CMD)?;
        if !ops.contains("TCP4015") && !ops.contains(value) {
            return Err(format!("no TCP4015 in QSYSOPR:\n{ops}"));
        }
        // The prompt shows the value kept.
        crate::phase5::secofr_command_entry(s)?;
        crate::phase6::entry(s, "?CHGSNMPA")?;
        let prompt = crate::phase5::screen_wait(s, "Change SNMP Attributes (CHGSNMPA)")?;
        let shown = prompt.contains("Kept by an SNMP SET");
        s.command("key f12", CMD)?;
        crate::phase5::screen_wait(s, "Command Entry")?;
        crate::phase6::sign_off(s)?;
        if !shown {
            return Err(format!(
                "CHGSNMPA's prompt does not show the contact:\n{prompt}"
            ));
        }
        // Across a restart: warmStart, the value kept.
        let mark = self
            .snmp
            .borrow()
            .listener
            .as_ref()
            .map_or(0, Listener::mark);
        want(s, "ENDTCPSVR SERVER(*SNMP)", &["TCP1A0A"], SLOW)?;
        job_gone(s, "QTMSNMP")?;
        job_gone(s, "QSNMPSA")?;
        want(s, "STRTCPSVR SERVER(*SNMP)", &["TCP1A07"], SLOW)?;
        wait_agent(port, Duration::from_secs(60))?;
        let mut c = community(port, Version::V2c, "public")?;
        let again = text(&get(&mut c, SYS_CONTACT)?);
        if again != value {
            return Err(format!("sysContact after a restart: {again:?}"));
        }
        let warm = {
            let st = self.snmp.borrow();
            let l = st.listener.as_ref().ok_or("no listener")?;
            l.wait(mark, &["warmStart"], TRAP_WAIT)?
        };
        // The link cut and restored: linkDown cannot reach the host over
        // the link that is down; linkUp does.
        let mark = self
            .snmp
            .borrow()
            .listener
            .as_ref()
            .map_or(0, Listener::mark);
        let link = self.snmp_link_bounce();
        let up = match link {
            Ok(()) => {
                let st = self.snmp.borrow();
                let l = st.listener.as_ref().ok_or("no listener")?;
                l.wait(mark, &["linkUp"], TRAP_WAIT)?
                    .lines()
                    .next()
                    .unwrap_or("")
                    .to_string()
            }
            Err(e) => format!("link not cut ({e})"),
        };
        // The contact back as step 211 set it.
        want(
            s,
            &format!("CHGSNMPA SYSCONTACT('{CONTACT}')"),
            &["TCP401F"],
            CMD,
        )?;
        Ok(format!(
            "SET sysContact read back, in CHGSNMPA's prompt, TCP4015 to QSYSOPR, kept across ENDTCPSVR/STRTCPSVR; {} | {up}",
            warm.lines().next().unwrap_or("")
        ))
    }

    /// The guest's link down for 3 seconds and up again (QMP `set_link`).
    #[cfg(unix)]
    fn snmp_link_bounce(&self) -> Result<(), String> {
        let mut q = crate::qemu::qmp::Qmp::connect(&self.launch().qmp)?;
        q.hmp("set_link n0 off")?;
        std::thread::sleep(Duration::from_secs(3));
        q.hmp("set_link n0 on")?;
        Ok(())
    }

    #[cfg(not(unix))]
    fn snmp_link_bounce(&self) -> Result<(), String> {
        Err("QMP needs a Unix host".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_specs_from_commands() {
        assert_eq!(
            user_spec("ADDUSRSNMP USRNAME(STNOAUTH) AUTPCL(*NONE) PVYPCL(*NONE)").as_deref(),
            Some("STNOAUTH")
        );
        assert_eq!(
            user_spec(
                "ADDUSRSNMP USRNAME(STSHA256AES) AUTPCL(*HMACSHA256) AUTPWD('auth-stsha256aes') PVYPCL(*CFBAES) PVYPWD('priv-stsha256aes')"
            )
            .as_deref(),
            Some("STSHA256AES:sha256:auth-stsha256aes:aes:priv-stsha256aes")
        );
        assert_eq!(
            user_spec(
                "ADDUSRSNMP USRNAME(STMD5) AUTPCL(*HMACMD5) AUTPWD('auth-stmd5') PVYPCL(*NONE)"
            )
            .as_deref(),
            Some("STMD5:md5:auth-stmd5")
        );
    }
}
