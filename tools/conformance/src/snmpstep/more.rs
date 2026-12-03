// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Steps 214, 215, 217 and 218: message traps and the trap manager, the
//! guest's own manager tools, the ports and `QSSECCHK`, the bench.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use super::tool::{self, Listener};
use super::{CMD, HOST, SLOW, clean, job_gone, job_line, qsh, want};
use crate::qemu::session::Session;
use crate::steps::Suite;

/// The trap OID the host sends the guest's trap manager.
const HOST_TRAP: &str = "1.3.6.1.4.1.32473.400.99.214";
/// The trap OID the guest's `snmptrap` sends the host.
const GUEST_TRAP: &str = "1.3.6.1.4.1.32473.400.99.215";
/// `msgtrap.conf`.
const MSGTRAP: &str = "/QIBM/UserData/OS400/SNMP/msgtrap.conf";
/// The outfile `DSPJRN` writes.
const OUTFILE: &str = "QGPL/SNMPLOG";
/// How long a notification may take to reach the host.
const TRAP_WAIT: Duration = Duration::from_secs(40);

/// The CL program that sends `CPF9898` to `QSYSOPR`.
const MSG_SRC: &str = "             PGM
             SNDPGMMSG  MSGID(CPF9898) MSGF(QCPFMSG) MSGDTA('SNMP step 214') +
                          TOMSGQ(QSYSOPR)
             ENDPGM";

/// The rows of an SQL answer on the console that hold `needle`.
fn rows_with<'a>(out: &'a str, needle: &str) -> Vec<&'a str> {
    out.lines().filter(|l| l.contains(needle)).collect()
}

#[allow(clippy::unused_self, clippy::too_many_lines)] // the steps share one signature
impl Suite {
    /// The trap manager's host port (the guest's 162), made once.
    fn snmp_trap_port(&self) -> Result<u16, String> {
        if let Some(p) = self.snmp.borrow().trap_port {
            return Ok(p);
        }
        let p = crate::smallsvr::forward_udp(self, 162)?;
        self.snmp.borrow_mut().trap_port = Some(p);
        Ok(p)
    }

    /// Step 214: a message to `QSYSOPR` that `msgtrap.conf` names, as a
    /// trap on the host; the trap manager takes the host's trap and
    /// inform, journals them; `DSPJRN` to a `QATOSLOG` outfile.
    pub(crate) fn snmp_traps(&self, s: &mut Session) -> Result<String, String> {
        let r = self.snmp_traps_body(s);
        self.snmp_checked(s, "214", r)
    }

    fn snmp_traps_body(&self, s: &mut Session) -> Result<String, String> {
        self.snmp_ensure(s)?;
        // Message traps: the service reads the file at most every 10 s.
        let _ = s.command("MKDIR DIR('/QIBM/UserData/OS400/SNMP')", CMD);
        let put = s.command(&format!("svc.ifs put {MSGTRAP} CPF9898"), CMD)?;
        if !put.to_ascii_lowercase().contains("byte") && !crate::nfsstep::errors(&put).is_empty() {
            return Err(format!("{MSGTRAP}: {put}"));
        }
        std::thread::sleep(Duration::from_secs(11));
        let mark = self
            .snmp
            .borrow()
            .listener
            .as_ref()
            .map_or(0, Listener::mark);
        // SNDPGMMSG runs in a program only: a CL program sends it.
        let _ = s.command("CRTSRCPF FILE(QGPL/QCLSRC)", CMD);
        crate::qir::qemu::push(s, "SNMPMSGSRC", MSG_SRC)?;
        want(
            s,
            "svc.srcput QGPL/QCLSRC SNMPMSG SRCTYPE(CLLE) FROMSTMF(SNMPMSGSRC)",
            &["written"],
            CMD,
        )?;
        let _ = s.command("DLTPGM PGM(QGPL/SNMPMSG)", CMD);
        want(
            s,
            "CRTCLPGM PGM(QGPL/SNMPMSG) SRCFILE(QGPL/QCLSRC) SRCMBR(SNMPMSG)",
            &["SNMPMSG"],
            CMD,
        )?;
        clean(s, "CALL PGM(QGPL/SNMPMSG)", CMD)?;
        let msg = {
            let st = self.snmp.borrow();
            let l = st.listener.as_ref().ok_or("no listener")?;
            l.wait_block(mark, &["CPF9898"], TRAP_WAIT)?
        };
        // The trap manager.
        let out = s.command("STRTRPMGR FWDTRP(*NO)", SLOW)?;
        if !out.contains("TCP1A07") && !out.contains("TCP1A08") {
            return Err(format!("STRTRPMGR:\n{out}"));
        }
        let trp = job_line(s, "QTMSNMPTRP")?;
        if !trp.contains("QTCP") {
            return Err(format!("QTMSNMPTRP not QTCP's: {trp}"));
        }
        let port = self.snmp_trap_port()?;
        let target = format!("127.0.0.1:{port}");
        // Trying while the job binds its port.
        let end = Instant::now() + Duration::from_secs(30);
        let inform = loop {
            let r = tool::run(
                &[
                    "inform",
                    "--target",
                    &target,
                    "-v",
                    "2c",
                    "-c",
                    "public",
                    "--trap-oid",
                    HOST_TRAP,
                    "1.3.6.1.2.1.1.5.0",
                    "s",
                    "from-the-host",
                ]
                .map(String::from),
                Duration::from_secs(30),
            )?;
            if r.code == Some(0) || Instant::now() > end {
                break r;
            }
            std::thread::sleep(Duration::from_secs(1));
        };
        if inform.code != Some(0) || !inform.out.contains("acknowledged") {
            return Err(format!(
                "a v2c inform to the trap manager:\n{}",
                inform.text()
            ));
        }
        let v1 = tool::run(
            &[
                "trap",
                "--target",
                &target,
                "-v",
                "1",
                "-c",
                "public",
                "--trap-oid",
                "1.3.6.1.6.3.1.1.5.4",
            ]
            .map(String::from),
            Duration::from_secs(30),
        )?;
        if v1.code != Some(0) {
            return Err(format!("a v1 trap to the trap manager:\n{}", v1.text()));
        }
        std::thread::sleep(Duration::from_secs(2));
        want(s, "ENDTRPMGR", &["TCP1A0A", "TCP1A09"], SLOW)?;
        job_gone(s, "QTMSNMPTRP")?;
        // The journal to an outfile in QATOSLOG's format.
        let _ = s.command(&format!("DLTF FILE({OUTFILE})"), CMD);
        clean(
            s,
            &format!(
                "DSPJRN JRN(QUSRSYS/QSNMP) OUTPUT(*OUTFILE) OUTFILFMT(*TYPE1) OUTFILE({OUTFILE})"
            ),
            SLOW,
        )?;
        let rows = s.command(
            &format!("svc.sql SELECT SNTYPE, SNFMTA, SNOBDE FROM {OUTFILE};"),
            SLOW,
        )?;
        let received = rows_with(&rows, HOST_TRAP);
        let sets = rows
            .lines()
            .filter(|l| l.split_whitespace().next() == Some("S"))
            .count();
        let sent = rows
            .lines()
            .filter(|l| l.split_whitespace().next() == Some("T"))
            .count();
        if received.is_empty() || sent == 0 {
            return Err(format!(
                "{OUTFILE}: want R rows for {HOST_TRAP} and T rows:\n{rows}"
            ));
        }
        Ok(format!(
            "message trap on the host: {}; STRTRPMGR: QTMSNMPTRP as QTCP took a v2c inform (acknowledged) and a v1 trap; DSPJRN *TYPE1: {} R rows for the host's trap, {sent} T, {sets} S; ENDTRPMGR",
            msg.lines().next().unwrap_or(""),
            received.len()
        ))
    }

    /// Step 215: in the guest, an ILE program over `QTOMEAPI` and the
    /// QSH tools against the guest's own agent.
    pub(crate) fn snmp_guest_tools(&self, s: &mut Session) -> Result<String, String> {
        let r = self.snmp_guest_tools_body(s);
        self.snmp_checked(s, "215", r)
    }

    #[allow(clippy::many_single_char_names)] // one output a tool
    fn snmp_guest_tools_body(&self, s: &mut Session) -> Result<String, String> {
        self.snmp_ensure(s)?;
        // The user the program and the tools ask as (step 212 makes it).
        let _ = s.command(
            "ADDUSRSNMP USRNAME(STSHA) AUTPCL(*HMACSHA) AUTPWD('auth-stsha') PVYPCL(*NONE)",
            CMD,
        );
        let _ = s.command(
            "ADDVACSNMP RULNAME(STWRITE) ACCTYPE(*INCLUDE) VIEWTYPE(*WRITE) OBJID(*SYSTEM) USRNAME(STSHA)",
            CMD,
        );
        std::thread::sleep(Duration::from_secs(2));
        let name = "SNMPC";
        let _ = s.command(&format!("DLTPGM PGM(QGPL/{name})"), CMD);
        let _ = s.command(&format!("DLTMOD MODULE(QGPL/{name})"), CMD);
        let text = super::prog::client(name, "127.0.0.1", "public", "STSHA");
        crate::phase5::build(s, name, &text)?;
        let called = s.command(&format!("CALL PGM(QGPL/{name})"), Duration::from_secs(90))?;
        let said = |t: &str| super::prog::said(&called, t);
        let got = (
            said("SNMPC-GET"),
            said("SNMPC-DISC"),
            said("SNMPC-GET3"),
            said("SNMPC-LEN"),
            said("SNMPC-FREE"),
        );
        // sysDescr.0, "QS/400 V...": the v3 value's length.
        let len_ok = got.3.is_some_and(|n| n >= 8);
        if got.0 != Some(0) || got.1 != Some(0) || got.2 != Some(0) || !len_ok || got.4 != Some(0) {
            return Err(format!("QTOMEAPI from {name}: {got:?}\n{called}"));
        }
        // The QSH tools.
        let ok = |s: &mut Session, what: &str, script: &str| -> Result<String, String> {
            let (fine, out) = qsh(s, script, Duration::from_secs(120))?;
            if fine {
                Ok(out)
            } else {
                Err(format!("{what}: {script}\n{out}"))
            }
        };
        let g = ok(
            s,
            "snmpget",
            "snmpget -v 2c -c public 127.0.0.1 1.3.6.1.2.1.1.5.0",
        )?;
        if !g.contains(".1.3.6.1.2.1.1.5.0") {
            return Err(format!("snmpget:\n{g}"));
        }
        let w = ok(
            s,
            "snmpwalk",
            "snmpwalk -v 1 -c public 127.0.0.1 1.3.6.1.2.1.1",
        )?;
        let walked = w.lines().filter(|l| l.contains(".1.3.6.1.2.1.1.")).count();
        let b = ok(
            s,
            "snmpbulkwalk",
            "snmpbulkwalk -v 3 -u STSHA -l authNoPriv -a SHA -A auth-stsha -Cr20 127.0.0.1 1.3.6.1.2.1.2.2.1.2",
        )?;
        if !b.contains(".1.3.6.1.2.1.2.2.1.2.1") {
            return Err(format!("snmpbulkwalk of ifDescr:\n{b}"));
        }
        ok(
            s,
            "snmpset",
            "snmpset -v 3 -u STSHA -l authNoPriv -a SHA -A auth-stsha 127.0.0.1 1.3.6.1.2.1.1.6.0 s Rack-215",
        )?;
        let loc = ok(
            s,
            "snmpget",
            "snmpget -v 2c -c public -Oqv 127.0.0.1 1.3.6.1.2.1.1.6.0",
        )?;
        if !loc.contains("Rack-215") {
            return Err(format!("sysLocation after snmpset:\n{loc}"));
        }
        let mark = self
            .snmp
            .borrow()
            .listener
            .as_ref()
            .map_or(0, Listener::mark);
        ok(
            s,
            "snmptrap",
            &format!(
                "snmptrap -v 2c -c public {HOST} \"\" {GUEST_TRAP} 1.3.6.1.2.1.1.5.0 s from-the-guest"
            ),
        )?;
        let trap = {
            let st = self.snmp.borrow();
            let l = st.listener.as_ref().ok_or("no listener")?;
            l.wait(mark, &[GUEST_TRAP], TRAP_WAIT)?
        };
        let _ = s.command("CHGSNMPA SYSLOC('QEMU')", CMD);
        Ok(format!(
            "QTOMEAPI: snmpGet 0, snmpDiscover_v3 0, snmpGet_v3 0 ({} bytes), snmpFreeAuthCB_v3 0; QSH: snmpget, snmpwalk ({walked} objects), snmpbulkwalk as STSHA, snmpset sysLocation, snmptrap to the host: {}",
            got.3.unwrap_or(-1),
            trap.lines().next().unwrap_or("")
        ))
    }

    /// Step 217: `NETSTAT`'s view of 161 and 162, `QSSECCHK`'s `SNMP`
    /// area, `ENDTCPSVR *SNMP`.
    pub(crate) fn snmp_end(&self, s: &mut Session) -> Result<String, String> {
        let r = self.snmp_end_body(s);
        self.snmp_checked(s, "217", r)
    }

    fn snmp_end_body(&self, s: &mut Session) -> Result<String, String> {
        self.snmp_ensure(s)?;
        let out = s.command("STRTRPMGR", SLOW)?;
        if !out.contains("TCP1A07") && !out.contains("TCP1A08") {
            return Err(format!("STRTRPMGR:\n{out}"));
        }
        job_line(s, "QTMSNMPTRP")?;
        std::thread::sleep(Duration::from_secs(2));
        let ns = s.command(
            "svc.sql SELECT LOCAL_PORT, PROTOCOL, BIND_USER, LOCAL_PORT_NAME FROM QSYS2/NETSTAT_INFO WHERE LOCAL_PORT IN (161, 162);",
            SLOW,
        )?;
        for (port, name) in [("161", "snmp"), ("162", "snmp-trap")] {
            if !ns.lines().any(|l| {
                l.contains(port) && l.contains("UDP") && l.contains("QTCP") && l.contains(name)
            }) {
                return Err(format!(
                    "NETSTAT_INFO has no UDP {port} ({name}) of QTCP:\n{ns}"
                ));
            }
        }
        want(s, "ENDTRPMGR", &["TCP1A0A"], SLOW)?;
        job_gone(s, "QTMSNMPTRP")?;
        // QSSECCHK: the write community is the host's only, so no
        // failure; public and users without privacy warn.
        let sec = s.command("QSSECCHK OUTPUT(*)", Duration::from_secs(60))?;
        let area = |status: &str| -> Vec<String> {
            crate::secacg::status_lines(&sec, status)
                .into_iter()
                .filter(|l| l.trim_start().starts_with("SNMP"))
                .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
                .collect()
        };
        let (warns, fails) = (area("WARN"), area("FAIL"));
        if !fails.is_empty() || warns.is_empty() {
            return Err(format!(
                "QSSECCHK's SNMP area: want warnings and no failure:\n{sec}"
            ));
        }
        // A write community from anywhere fails.
        let _ = s.command("RMVCOMSNMP COM('qs400any')", CMD);
        want(
            s,
            "ADDCOMSNMP COM('qs400any') OBJACC(*WRITE)",
            &["TCP4051"],
            CMD,
        )?;
        let sec2 = s.command("QSSECCHK OUTPUT(*)", Duration::from_secs(60))?;
        let failed = crate::secacg::status_lines(&sec2, "FAIL")
            .into_iter()
            .any(|l| l.trim_start().starts_with("SNMP"));
        clean(s, "RMVCOMSNMP COM('qs400any')", CMD)?;
        if !failed {
            return Err(format!(
                "QSSECCHK: a *WRITE community from *ANY does not fail:\n{sec2}"
            ));
        }
        want(s, "ENDTCPSVR SERVER(*SNMP)", &["TCP1A0A"], SLOW)?;
        job_gone(s, "QTMSNMP")?;
        job_gone(s, "QSNMPSA")?;
        let again = s.command("ENDTCPSVR SERVER(*SNMP)", SLOW)?;
        if !again.contains("TCP400C") {
            return Err(format!("ENDTCPSVR with nothing running:\n{again}"));
        }
        let ns = s.command(
            "svc.sql SELECT LOCAL_PORT FROM QSYS2/NETSTAT_INFO WHERE LOCAL_PORT IN (161, 162);",
            SLOW,
        )?;
        let mut detail = String::new();
        let _ = write!(
            detail,
            "NETSTAT_INFO: UDP 161 snmp and 162 snmp-trap bound by QTCP; QSSECCHK SNMP: {} warnings ({}), a *WRITE community from *ANY fails; ENDTCPSVR ended both jobs, again TCP400C",
            warns.len(),
            warns.join(" | ")
        );
        if ns.lines().any(|l| l.trim() == "161" || l.trim() == "162") {
            return Err(format!("ports still bound after ENDTCPSVR:\n{ns}"));
        }
        Ok(detail)
    }

    /// Step 218: `snmptest bench` and a `GetBulk` walk of the whole tree.
    pub(crate) fn snmp_bench(&self, s: &mut Session) -> Result<String, String> {
        let r = self.snmp_bench_body(s);
        self.snmp_checked(s, "218", r)
    }

    fn snmp_bench_body(&self, s: &mut Session) -> Result<String, String> {
        let port = self.snmp_ensure(s)?;
        let target = format!("127.0.0.1:{port}");
        let bench = tool::run(
            &[
                "bench",
                "--target",
                &target,
                "--requests",
                "2000",
                "--timeout",
                "5",
            ]
            .map(String::from),
            Duration::from_mins(15),
        )?;
        if bench.code != Some(0) {
            return Err(format!("snmptest bench:\n{}", bench.text()));
        }
        let started = Instant::now();
        let walk = tool::run(
            &[
                "bulkwalk",
                "--target",
                &target,
                "--max-reps",
                "50",
                "--timeout",
                "10",
                "1.3.6.1",
            ]
            .map(String::from),
            Duration::from_mins(15),
        )?;
        let took = started.elapsed();
        if walk.code != Some(0) {
            return Err(format!("snmptest bulkwalk:\n{}", walk.text()));
        }
        let objects = walk
            .out
            .lines()
            .filter(|l| l.starts_with('.') || l.starts_with('1'))
            .count();
        let _ = std::fs::write(self.out_dir.join("snmp-218-walk.txt"), &walk.out);
        Ok(format!(
            "{}; a GetBulk walk of 1.3.6.1 (50 repetitions): {objects} objects in {:.1}s",
            bench.out.lines().collect::<Vec<_>>().join("; "),
            took.as_secs_f64()
        ))
    }
}
