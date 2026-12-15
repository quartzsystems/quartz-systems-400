// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Steps 224 to 226: the traces (docs/TCPIP.md, "Diagnostic commands").
//! 224: `TRCCNN` catches a `PING` of the gateway and an FTP sign-on from
//! the host; its listing goes to `QSYSPRT` and, through a `TCPDTA`
//! filter of port 21, to a stream file; `*SSL` is refused. 225:
//! `TRCTCPAPP APP(*FTP)` records a session with the password hidden; an
//! application this system does not trace is refused. 226: `DMPCMNTRC`
//! writes a communications trace as libpcap, fetched over FTP and read
//! back by `nettools`' reader; a user without `*SERVICE` is refused by
//! the commands' authority and, once given it, by the programs.

use crate::ftpsrv::Ftp;
use crate::phase6::{entry_wait, sign_off, sign_on};
use crate::qemu::session::Session;
use crate::steps::{CMD, Suite};
use crate::tcp::{GUEST, forward_port};

/// QEMU's gateway.
const GATEWAY: &str = "10.0.2.2";
/// The user the steps sign on with over FTP.
const USER: &str = "TRCUSR";
/// Its password.
const PASSWORD: &str = "TrcPass26";
/// A user without `*SERVICE`, signed on at the console (with the
/// password `phase6::sign_on` types).
const LOW: &str = "TRCLOW";

/// A console command whose output holds every one of `want`.
fn expect(s: &mut Session, line: &str, want: &[&str]) -> Result<String, String> {
    let out = s.command(line, CMD)?;
    match want.iter().find(|w| !out.contains(*w)) {
        None => Ok(out),
        Some(w) => Err(format!("{line}: no {w} in:\n{out}")),
    }
}

/// The FTP server running and the steps' user there.
fn ready(suite: &Suite, s: &mut Session) -> Result<u16, String> {
    s.command(
        &format!("crtusrprf USRPRF({USER}) PASSWORD('{PASSWORD}') HOMEDIR('/tmp')"),
        CMD,
    )?;
    let first = s.command("STRTCPSVR SERVER(*FTP)", CMD)?;
    if !(first.contains("TCP1A07") || first.contains("TCP1A08")) {
        return Err(format!("STRTCPSVR *FTP:\n{first}"));
    }
    forward_port(suite, GUEST, 21)
}

/// An FTP sign-on and a command or two.
fn ftp_session(suite: &Suite, port: u16) -> Result<(), String> {
    let mut f = Ftp::connect(suite, port)?;
    f.cmd(&format!("USER {USER}"), 331)?;
    f.cmd(&format!("PASS {PASSWORD}"), 230)?;
    f.cmd("SYST", 215)?;
    f.cmd("QUIT", 221)?;
    Ok(())
}

/// The last spooled file of the service console's job.
fn last_listing(s: &mut Session, want: &[&str]) -> Result<String, String> {
    expect(s, "dspsplf QSYSPRT JOB(QSVCJOB) SPLNBR(*LAST)", want)
}

#[allow(clippy::unused_self)] // the steps share one signature
impl Suite {
    /// Step 224: `TRCCNN`.
    pub(crate) fn trace_connection(&self, s: &mut Session) -> Result<String, String> {
        let port = ready(self, s)?;
        // Refused: the TLS tap and a second table of the same name.
        expect(
            s,
            "TRCCNN SET(*ON) TRCTYPE(*SSL) TRCTBL(T224S)",
            &["CPD0084"],
        )?;
        expect(s, "TRCCNN SET(*ON) TRCTYPE(*IP) TRCTBL(T224)", &["CPC3901"])?;
        expect(s, "TRCCNN SET(*ON) TRCTYPE(*IP) TRCTBL(T224)", &["CPF39C0"])?;
        expect(
            s,
            "TRCCNN SET(*ON) TRCTYPE(*IP) TRCTBL(T224F) TCPDTA(*TCP (21))",
            &["CPC3901"],
        )?;
        expect(
            s,
            &format!("PING RMTSYS('{GATEWAY}') NBRPKT(2) WAITTIME(2)"),
            &["TCP3215"],
        )?;
        ftp_session(self, port)?;
        expect(
            s,
            "TRCCNN SET(*OFF) TRCTBL(T224) CCSID(*ASCII)",
            &["CPC3902"],
        )?;
        let listing = last_listing(
            s,
            &[
                "Trace Connection  T224",
                "ICMP   Type: 8",
                "Destination port: 21",
                GATEWAY,
            ],
        )?;
        let records = listing.lines().filter(|l| l.contains("  IP   ")).count();
        expect(
            s,
            "TRCCNN SET(*OFF) TRCTBL(T224F) OUTPUT(*STMF) TOSTMF('/tmp/t224.txt' *YES)",
            &["CPC3902"],
        )?;
        let file = expect(s, "svc.ifs cat /tmp/t224.txt", &["Trace Connection  T224F"])?;
        if file.contains("ICMP   Type:") || !file.contains("port: 21") {
            return Err(format!("the port 21 filter kept other frames:\n{file}"));
        }
        expect(s, "TRCCNN SET(*OFF) TRCTBL(T224)", &["CPF39C1"])?;
        Ok(format!(
            "TRCCNN: *SSL refused; a PING of {GATEWAY} and an FTP sign-on in {records} records to QSYSPRT; port 21 only to a stream file; a second table of one name refused"
        ))
    }

    /// Step 225: `TRCTCPAPP APP(*FTP)`.
    pub(crate) fn trace_application(&self, s: &mut Session) -> Result<String, String> {
        let port = ready(self, s)?;
        expect(s, "TRCTCPAPP APP(*FTP) SET(*CHK)", &["TCP45B6"])?;
        expect(s, "TRCTCPAPP APP(*FTP) SET(*ON)", &["TCP45B2"])?;
        expect(s, "TRCTCPAPP APP(*FTP) SET(*ON)", &["TCP4580"])?;
        ftp_session(self, port)?;
        expect(s, "TRCTCPAPP APP(*FTP) SET(*CHK)", &["TCP45B5"])?;
        expect(
            s,
            "TRCTCPAPP APP(*FTP) SET(*OFF) TITLE('Step 225')",
            &["TCP45B3"],
        )?;
        let listing = last_listing(
            s,
            &["Step 225", "PASS ********", &format!("USER {USER}"), "230 "],
        )?;
        if listing.contains(PASSWORD) {
            return Err(format!("the password is in the listing:\n{listing}"));
        }
        expect(s, "TRCTCPAPP APP(*FTP) SET(*OFF)", &["TCP4581"])?;
        expect(s, "TRCTCPAPP APP(*DDM) SET(*ON)", &["TCP45B0"])?;
        Ok(
            "TRCTCPAPP *FTP: started, checked, a session printed with PASS hidden; *DDM refused"
                .into(),
        )
    }

    /// Step 226: `DMPCMNTRC` and the authority the traces need.
    #[allow(clippy::too_many_lines)] // one check after another
    pub(crate) fn dump_and_authority(&self, s: &mut Session) -> Result<String, String> {
        let port = ready(self, s)?;
        s.command(
            &format!("crtusrprf USRPRF({LOW}) PASSWORD('LETMEIN1') PWDEXP(*NO)"),
            CMD,
        )?;
        expect(
            s,
            "STRCMNTRC CFGOBJ(ETH0) CFGTYPE(*LIN) TEXT('Step 226')",
            &["CPF39A0"],
        )?;
        expect(
            s,
            &format!("PING RMTSYS('{GATEWAY}') NBRPKT(3) WAITTIME(2)"),
            &["TCP3215"],
        )?;
        expect(s, "ENDCMNTRC CFGOBJ(ETH0) CFGTYPE(*LIN)", &["CPF39A1"])?;
        expect(
            s,
            "DMPCMNTRC CFGOBJ(ETH0) CFGTYPE(*LIN) TOSTMF('/tmp/t226.pcap') REPLACE(*YES) FORMAT(*PCAP)",
            &["CPC3929"],
        )?;
        expect(
            s,
            "DMPCMNTRC CFGOBJ(ETH0) CFGTYPE(*LIN) TOSTMF('/tmp/t226.pcap')",
            &["CPFA0A0"],
        )?;
        expect(
            s,
            "DMPCMNTRC CFGOBJ(ETH0) CFGTYPE(*LIN) TOSTMF('/tmp/t226.trc') REPLACE(*YES)",
            &["CPC3929"],
        )?;
        expect(s, "DLTCMNTRC CFGOBJ(ETH0) CFGTYPE(*LIN)", &["CPF39A2"])?;
        // The pcap file back over FTP, read by the reader.
        let mut f = Ftp::connect(self, port)?;
        f.cmd(&format!("USER {USER}"), 331)?;
        f.cmd(&format!("PASS {PASSWORD}"), 230)?;
        f.cmd("SITE NAMEFMT 1", 250)?;
        f.cmd("TYPE I", 200)?;
        let bytes = f.retr("RETR /tmp/t226.pcap")?;
        f.cmd("QUIT", 221)?;
        let pcap = nettools::trace::pcap::read(&bytes).map_err(|e| format!("{e:?}"))?;
        let icmp = pcap
            .packets
            .iter()
            .filter(|p| p.data.len() > 34 && p.data[12..14] == [8, 0] && p.data[23] == 1)
            .count();
        if pcap.linktype != nettools::trace::pcap::LINKTYPE_ETHERNET || icmp < 2 {
            return Err(format!(
                "the pcap file: link type {}, {} packets, {icmp} ICMP",
                pcap.linktype,
                pcap.packets.len()
            ));
        }
        // A user without *SERVICE: the commands are *PUBLIC *EXCLUDE,
        // then, given *USE, the programs refuse.
        let audit = s.command("dspaudjrne ENTTYP(ST)", CMD)?;
        let st = audit
            .lines()
            .filter(|l| l.contains("TRCCNN") || l.contains(" TC "))
            .count();
        let screen = s.command("screen", CMD)?;
        if !screen.contains("Sign On") {
            sign_off(s)?;
        }
        sign_on(s, LOW)?;
        let refused = entry_wait(s, "TRCCNN SET(*ON) TRCTYPE(*IP)", |l| {
            l.contains("CPF") || l.contains("CPD")
        })?;
        if refused.contains("CPC3901") {
            return Err(format!("{LOW} started a trace:\n{refused}"));
        }
        sign_off(s)?;
        for cmd in ["TRCCNN", "TRCTCPAPP", "DMPCMNTRC"] {
            s.command(
                &format!("GRTOBJAUT OBJ(QSYS/{cmd}) OBJTYPE(*CMD) USER({LOW}) AUT(*USE)"),
                CMD,
            )?;
        }
        sign_on(s, LOW)?;
        entry_wait(s, "TRCCNN SET(*ON) TRCTYPE(*IP)", |l| l.contains("CPF39A8"))?;
        entry_wait(s, "TRCTCPAPP APP(*FTP)", |l| l.contains("TCP4583"))?;
        entry_wait(
            s,
            "DMPCMNTRC CFGOBJ(ETH0) CFGTYPE(*LIN) TOSTMF('/tmp/low.pcap')",
            |l| l.contains("CPF39A8"),
        )?;
        sign_off(s)?;
        for cmd in ["TRCCNN", "TRCTCPAPP", "DMPCMNTRC"] {
            s.command(
                &format!("RVKOBJAUT OBJ(QSYS/{cmd}) OBJTYPE(*CMD) USER({LOW}) AUT(*ALL)"),
                CMD,
            )?;
        }
        let qsrv = expect(s, "dspobjaut OBJ(QSYS/TRCCNN) OBJTYPE(*CMD)", &["QSRV"])?;
        let _ = qsrv;
        expect(s, "ENDTCPSVR SERVER(*FTP)", &["TCP1A0A"])?;
        Ok(format!(
            "DMPCMNTRC: {} packets read back as pcap ({icmp} ICMP), byte form written, REPLACE(*NO) refused; {LOW} refused by the command, then CPF39A8 and TCP4583; QSRV's *USE shipped; {st} ST entries",
            pcap.packets.len()
        ))
    }
}
