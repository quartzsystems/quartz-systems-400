// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! QEMU step 220: the shipped `QSECOFR`/`QSECOFR` pair (expired, as a
//! fresh install leaves it with `qsecofr-password` at `*EXPIRED`) is
//! refused, or forces a password change before anything else, on every
//! network path: TN5250 (typed and RFC 4777 automatic sign-on), FTP,
//! the host servers (sign-on, central, database, data queue, file,
//! print, remote command), DDM/DRDA, HTTP Administration, Navigator,
//! Access for Web, `NetServer`, an LDAP bind as the projected profile
//! and QAP. `*SSHD` cannot be started in this release, `*QSI` takes no
//! profile password (pairing and pinned certificates), and there is no
//! REXEC or POP3 server. A step that ran before and changed the
//! password puts the shipped one back first and its own after.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use hostsvr::common::{attributes, id as common_id, rc};
use hostsvr::cp::signon as scp;
use hostsvr::crypt::{self, Level, Seeds};
use hostsvr::frame::{Frame, Param};
use hostsvr::server::{self, ServerId};
use ldap::control::{ControlValue, PasswordPolicyRequest, PasswordPolicyResponse, PolicyError};
use ldap::msg::{BindAuth, ProtocolOp};

use crate::httpadm::{enc, http_at};
use crate::phase5::SECOFR_PASSWORD;
use crate::qemu::session::Session;
use crate::steps::{CMD, Suite};
use crate::tcp::{GUEST, forward_port};

/// The shipped pair.
const USER: &str = "QSECOFR";
const SHIPPED: &str = "QSECOFR";
/// Commands that start or end jobs.
const SLOW: Duration = Duration::from_secs(120);

/// A console command whose output holds one of `want`.
fn expect(s: &mut Session, line: &str, want: &[&str]) -> Result<String, String> {
    let out = s.command(line, SLOW)?;
    if want.iter().any(|w| out.contains(w)) {
        Ok(out)
    } else {
        Err(format!("{line}: none of {want:?} in:\n{out}"))
    }
}

/// Whether `QSSECCHK` sees the shipped password, expired.
fn shipped_expired(s: &mut Session) -> Result<bool, String> {
    let out = s.command("QSSECCHK OUTPUT(*)", SLOW)?;
    Ok(out
        .lines()
        .any(|l| l.contains("PROFILE") && l.contains("QSECOFR") && l.contains("expired")))
}

/// The guest port `guest` forwarded at launch.
fn launch_port(suite: &Suite, guest: u16) -> Result<u16, String> {
    suite
        .launch
        .host_ports
        .iter()
        .find(|(_, g)| *g == guest)
        .map(|(h, _)| *h)
        .ok_or_else(|| format!("guest port {guest} is not forwarded"))
}

/// Wait until `WRKACTJOB` lists every one of `jobs`.
fn jobs_up(s: &mut Session, jobs: &[&str]) -> Result<(), String> {
    let until = Instant::now() + Duration::from_secs(90);
    loop {
        let out = s.command("WRKACTJOB", CMD)?;
        if jobs.iter().all(|j| out.contains(j)) {
            return Ok(());
        }
        if Instant::now() >= until {
            let missing: Vec<&str> = jobs.iter().copied().filter(|j| !out.contains(j)).collect();
            return Err(format!("jobs missing {missing:?}:\n{out}"));
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

// ---- TN5250 ----

/// A display signed on as the shipped pair: Change Password, which F3
/// leaves for Sign On again.
fn telnet(port: u16, auto: bool) -> Result<String, String> {
    use tn5250_driver::script::Context;
    use tn5250_driver::session::Session as Display;
    use tn5250_driver::{Connect, ScriptOptions};
    let mut c = Connect::qs400(port, USER, SHIPPED);
    c.auto_signon = auto;
    let until = Instant::now() + Duration::from_secs(90);
    let mut d = loop {
        match Display::connect(&c) {
            Ok(d) => break d,
            Err(e) if Instant::now() > until => return Err(format!("telnet {port}: {e:#}")),
            Err(_) => std::thread::sleep(Duration::from_millis(500)),
        }
    };
    let options = ScriptOptions::default();
    let mut ctx = Context::new(&c, &options);
    let script = if auto {
        "settle 3000\n"
    } else {
        "wait \"Sign On\"\nsignon QSECOFR QSECOFR\nsettle 2000\n"
    };
    crate::phase8::run(&mut d, &mut ctx, script)?;
    let screen = d.term.text();
    if !d.term.contains("Change Password") {
        return Err(format!("not Change Password:\n{screen}"));
    }
    crate::phase8::run(&mut d, &mut ctx, "key f3\nwait \"Sign On\"\n")?;
    d.disconnect();
    Ok(if auto {
        "automatic sign-on: Change Password, F3 back to Sign On".into()
    } else {
        "Change Password, F3 back to Sign On".into()
    })
}

// ---- FTP ----

/// One FTP reply: its code and text (continuation lines included).
fn ftp_reply(r: &mut BufReader<TcpStream>) -> Result<(u16, String), String> {
    let mut all = String::new();
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            return Err(format!("FTP closed after {all:?}"));
        }
        all.push_str(&line);
        let b = line.as_bytes();
        if b.len() >= 4 && b[..3].iter().all(u8::is_ascii_digit) && b[3] == b' ' {
            let code = line[..3].parse().map_err(|_| line.clone())?;
            return Ok((code, all.trim_end().to_string()));
        }
    }
}

fn ftp(port: u16) -> Result<String, String> {
    let c = TcpStream::connect(("127.0.0.1", port)).map_err(|e| format!("FTP {port}: {e}"))?;
    c.set_read_timeout(Some(Duration::from_secs(60)))
        .map_err(|e| e.to_string())?;
    let mut w = c.try_clone().map_err(|e| e.to_string())?;
    let mut r = BufReader::new(c);
    let (hello, _) = ftp_reply(&mut r)?;
    if hello != 220 {
        return Err(format!("FTP greeting {hello}"));
    }
    w.write_all(format!("USER {USER}\r\n").as_bytes())
        .map_err(|e| e.to_string())?;
    ftp_reply(&mut r)?;
    w.write_all(format!("PASS {SHIPPED}\r\n").as_bytes())
        .map_err(|e| e.to_string())?;
    let (code, text) = ftp_reply(&mut r)?;
    let _ = w.write_all(b"QUIT\r\n");
    if code == 530 {
        Ok(format!("530 ({})", text.lines().last().unwrap_or("")))
    } else {
        Err(format!("FTP PASS answered {text}"))
    }
}

// ---- Host servers ----

fn hs_read(s: &mut TcpStream) -> Result<Frame, String> {
    let mut len = [0u8; 4];
    s.read_exact(&mut len)
        .map_err(|e| format!("no reply: {e}"))?;
    let n = u32::from_be_bytes(len) as usize;
    if !(20..=1 << 20).contains(&n) {
        return Err(format!("frame length {n}"));
    }
    let mut b = len.to_vec();
    b.resize(n, 0);
    s.read_exact(&mut b[4..]).map_err(|e| e.to_string())?;
    Frame::decode(&b).map_err(|e| e.to_string())
}

fn hs_exchange(s: &mut TcpStream, mut f: Frame) -> Result<Frame, String> {
    f.fix_lengths();
    s.write_all(&f.encode()).map_err(|e| e.to_string())?;
    hs_read(s)
}

fn hs_connect(port: u16) -> Result<TcpStream, String> {
    let s = TcpStream::connect(("127.0.0.1", port)).map_err(|e| format!("connect {port}: {e}"))?;
    s.set_read_timeout(Some(Duration::from_secs(60)))
        .map_err(|e| e.to_string())?;
    Ok(s)
}

fn rc_of(f: &Frame) -> u32 {
    f.template
        .get(..4)
        .and_then(|b| b.try_into().ok())
        .map_or(u32::MAX, u32::from_be_bytes)
}

fn ebcdic_user() -> Vec<u8> {
    ccsid::to_ebcdic(&format!("{USER:<10}")).unwrap_or_default()
}

/// The sign-on server: exchange attributes, then sign-on information.
/// The password level it reports and the return code.
fn hs_signon(port: u16) -> Result<(Level, u32), String> {
    let id = ServerId::Signon.id();
    let mut s = hs_connect(port)?;
    let client = [7, 1, 2, 2, 0, 2, 6, 5];
    let a = hs_exchange(
        &mut s,
        Frame::new(
            id,
            hostsvr::signon::id::EXCHANGE_ATTRIBUTES,
            Vec::new(),
            vec![
                Param::u32(scp::VERSION, 1),
                Param::u16(scp::LEVEL, 10),
                Param::new(scp::SEED, client.to_vec()),
            ],
        ),
    )?;
    let attrs = hostsvr::signon::Attributes::from_params(&a.params).map_err(|e| e.to_string())?;
    let server = attrs.seed.ok_or("no server seed")?;
    let level = Level::from_qpwdlvl(attrs.password_level.unwrap_or(0));
    let sub = crypt::substitute(level, USER, SHIPPED, &Seeds { client, server })
        .map_err(|e| e.to_string())?;
    let r = hs_exchange(
        &mut s,
        Frame::new(
            id,
            hostsvr::signon::id::SIGNON_INFO,
            vec![level.auth_scheme()],
            vec![
                Param::new(scp::USER_ID, ebcdic_user()),
                Param::new(scp::PASSWORD, sub),
                Param::byte(scp::RETURN_MESSAGES, 1),
            ],
        ),
    )?;
    Ok((level, rc_of(&r)))
}

/// A server's seed exchange and start server: the return code.
fn hs_start(port: u16, server: ServerId, level: Level) -> Result<u32, String> {
    let mut s = hs_connect(port)?;
    let client = [5, 2, 2, 0, 7, 1, 2, 6];
    let mut f = Frame::new(
        server.id(),
        common_id::SEED_EXCHANGE,
        client.to_vec(),
        vec![],
    );
    f.header.header_id = u16::from(attributes::SEED_EXCHANGE) << 8;
    let r = hs_exchange(&mut s, f)?;
    let server_seed: [u8; 8] = r
        .template
        .get(4..12)
        .and_then(|b| b.try_into().ok())
        .ok_or("no server seed")?;
    let sub = crypt::substitute(
        level,
        USER,
        SHIPPED,
        &Seeds {
            client,
            server: server_seed,
        },
    )
    .map_err(|e| e.to_string())?;
    let mut f = Frame::new(
        server.id(),
        common_id::START_SERVER,
        vec![level.auth_scheme(), 1],
        vec![
            Param::new(scp::PASSWORD, sub),
            Param::new(scp::USER_ID, ebcdic_user()),
        ],
    );
    f.header.header_id = u16::from(attributes::START_SERVER) << 8;
    Ok(rc_of(&hs_exchange(&mut s, f)?))
}

// ---- LDAP ----

/// A simple bind as the projected `QSECOFR` with the policy request
/// control: the result code and the policy error.
fn ldap_bind(port: u16, dn: &str) -> Result<(u32, Option<PolicyError>), String> {
    let mut c = crate::dirsrvstep::connect(port)?;
    let op = ProtocolOp::BindRequest {
        version: 3,
        name: dn.to_string(),
        auth: BindAuth::Simple(SHIPPED.as_bytes().to_vec()),
    };
    let r = c
        .request(&op, &[PasswordPolicyRequest.to_control(false)])
        .map_err(|e| format!("bind {dn}: {e}"))?;
    let _ = c.unbind();
    let policy = PasswordPolicyResponse::find(&r.controls)
        .ok()
        .flatten()
        .and_then(|p| p.error);
    Ok((r.result.code.number(), policy))
}

// ---- Web ----

/// A sign-on POST to the product under `prefix`: status, `Location` and
/// body.
fn web_sign_on(port: u16, prefix: &str) -> Result<crate::httpadm::Reply, String> {
    let form = format!("user={USER}&password={}", enc(SHIPPED));
    http_at(prefix, port, "POST", "/signon", None, Some(&form))
}

/// Start an HTTP server instance, waiting while an earlier one ends.
fn start_http(s: &mut Session, instance: &str) -> Result<(), String> {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let out = s.command(&format!("STRTCPSVR SERVER(*HTTP) HTTPSVR({instance})"), CMD)?;
        if out.contains("TCP1A07") || (out.contains("TCP1A08") && Instant::now() > end) {
            return Ok(());
        }
        if !out.contains("TCP1A08") {
            return Err(format!("STRTCPSVR {instance}:\n{out}"));
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

impl Suite {
    /// Step 220.
    #[allow(clippy::too_many_lines)] // one path after another
    pub(crate) fn shipped_password(&self, s: &mut Session) -> Result<String, String> {
        let mut report = Vec::new();
        let fresh = shipped_expired(s)?;
        if !fresh {
            let out = s.command(
                &format!("CHGUSRPRF USRPRF({USER}) PASSWORD({SHIPPED}) PWDEXP(*YES)"),
                CMD,
            )?;
            if !shipped_expired(s)? {
                return Err(format!(
                    "the shipped password could not be put back:\n{out}"
                ));
            }
            report.push("shipped password put back".to_string());
        }
        let r = self.shipped_paths(s, &mut report);
        if !fresh {
            let _ = s.command(
                &format!("CHGUSRPRF USRPRF({USER}) PASSWORD('{SECOFR_PASSWORD}') PWDEXP(*NO)"),
                CMD,
            );
        }
        r.map(|()| report.join("; "))
            .map_err(|e| format!("{e}\n(so far: {})", report.join("; ")))
    }

    #[allow(clippy::too_many_lines)] // one path after another
    fn shipped_paths(&self, s: &mut Session, report: &mut Vec<String>) -> Result<(), String> {
        // TN5250: typed and automatic.
        let port = self.telnet_port().ok_or("the launch has no telnet port")?;
        report.push(format!("TN5250 {}", telnet(port, false)?));
        report.push(format!("TN5250 {}", telnet(port, true)?));

        // FTP (shipped AUTOSTART(*NO)).
        expect(s, "STRTCPSVR SERVER(*FTP)", &["TCP1A07", "TCP1A08"])?;
        jobs_up(s, &["QTFTP00001"])?;
        let port = forward_port(self, GUEST, 21)?;
        report.push(format!("FTP {}", ftp(port)?));

        // The host servers.
        s.command("STRHOSTSVR SERVER(*ALL)", CMD)?;
        jobs_up(s, crate::hostsvr::JOBS)?;
        let (level, signon) = hs_signon(launch_port(self, ServerId::Signon.port())?)?;
        if signon != rc::PASSWORD_EXPIRED {
            return Err(format!("sign-on server: rc {signon:08X}"));
        }
        let mut hs = vec![format!("signon {signon:08X}")];
        for sv in server::ALL {
            if sv == ServerId::Signon {
                continue;
            }
            let port = launch_port(self, sv.port())?;
            let code = hs_start(port, sv, level).map_err(|e| format!("{}: {e}", sv.name()))?;
            if code != rc::PASSWORD_EXPIRED {
                return Err(format!("{} start server: rc {code:08X}", sv.name()));
            }
            hs.push(format!("{} {code:08X}", sv.name()));
        }
        report.push(format!("host servers ({level:?}): {}", hs.join(" ")));

        // DDM/DRDA.
        let _ = s.command("STRSBS SBSD(QUSRWRK)", CMD);
        expect(s, "STRTCPSVR SERVER(*DDM)", &["TCP1A07", "TCP1A08"])?;
        jobs_up(s, &["QRWTLSTN", "QRWTSRVR"])?;
        let rdb = {
            let out = s.command("WRKRDBDIRE", CMD)?;
            out.lines()
                .find(|l| l.contains("*LOCAL"))
                .and_then(|l| l.split_whitespace().next())
                .map(str::to_string)
                .ok_or_else(|| format!("no *LOCAL entry:\n{out}"))?
        };
        let stream = TcpStream::connect(("127.0.0.1", launch_port(self, 446)?))
            .map_err(|e| format!("connect 446: {e}"))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(60)))
            .map_err(|e| e.to_string())?;
        let mut opts = ddm::client::ConnectOpts::new(&rdb, USER, SHIPPED);
        opts.mechanisms = vec![ddm::sec::Mechanism::EUsrIdPwd];
        match ddm::client::Connection::connect(stream, &opts) {
            Ok(_) => return Err("DRDA connected".into()),
            Err(e) => {
                let e = e.to_string();
                if !e.contains("SECCHKCD 0x0e") {
                    return Err(format!("DRDA: {e}"));
                }
                report.push(format!("DRDA {e}"));
            }
        }
        let _ = s.command("ENDTCPSVR SERVER(*DDM)", SLOW);

        // HTTP Administration, Navigator: refused with CPF22E4.
        for (instance, guest, prefix) in [
            ("*ADMIN", 2001, "/qs400/httpadmin"),
            ("NAVIGATOR", 2002, "/qs400/navigator"),
        ] {
            start_http(s, instance)?;
            let port = forward_port(self, GUEST, guest)?;
            let r = web_sign_on(port, prefix)?;
            if r.status != 200 || !r.body.contains("CPF22E4") {
                return Err(format!("{instance} sign-on:\n{}", r.brief()));
            }
            report.push(format!("{instance} CPF22E4"));
        }
        // Access for Web: the session opens only Change Password.
        start_http(s, "ACCESSWEB")?;
        let port = forward_port(self, GUEST, 2003)?;
        let prefix = "/qs400/accessweb";
        let r = web_sign_on(port, prefix)?;
        if r.status != 303
            || !r
                .header("Location")
                .is_some_and(|l| l.ends_with("/password"))
        {
            return Err(format!("Access for Web sign-on:\n{}", r.brief()));
        }
        let sid = crate::httpadm::session_cookie(&r)
            .ok_or_else(|| format!("no session cookie:\n{}", r.brief()))?;
        let home = http_at(prefix, port, "GET", "/home", Some(&sid), None)?;
        if home.status != 303
            || !home
                .header("Location")
                .is_some_and(|l| l.ends_with("/password"))
        {
            return Err(format!(
                "Access for Web /home when expired:\n{}",
                home.brief()
            ));
        }
        report.push("ACCESSWEB only /password".into());
        for i in ["ACCESSWEB", "NAVIGATOR", "*ADMIN"] {
            let _ = s.command(&format!("ENDTCPSVR SERVER(*HTTP) HTTPSVR({i})"), SLOW);
        }

        // NetServer.
        expect(s, "STRTCPSVR SERVER(*NETSVR)", &["TCP1A07", "TCP1A08"])?;
        crate::netsvrstep::job_line(s, "QZLSFILE")?;
        let port = forward_port(self, GUEST, 445)?;
        match crate::netsvrstep::smbtest_as(
            port,
            USER,
            SHIPPED,
            &["--only", "signon-good", "--no-bad-signon"],
        ) {
            Ok(out) => return Err(format!("NetServer signed on:\n{out}")),
            Err(e) => {
                let line = e
                    .lines()
                    .find(|l| l.starts_with("fail signon-good"))
                    .ok_or_else(|| format!("NetServer: {e}"))?
                    .to_string();
                report.push(format!("NetServer {line}"));
            }
        }
        let _ = s.command("ENDTCPSVR SERVER(*NETSVR)", SLOW);

        // LDAP: the projected profile.
        crate::dirsrvstep::start(s)?;
        let port = forward_port(self, GUEST, 389)?;
        crate::dirsrvstep::wait_ldap(port, Duration::from_secs(60))?;
        let root = crate::dirsrvstep::root_dse(port, "ibm-osregistrycontext")?;
        let dn = format!("os400-profile={USER},cn=accounts,{root}");
        let (code, policy) = ldap_bind(port, &dn)?;
        if code != 49 || policy != Some(PolicyError::PasswordExpired) {
            return Err(format!("LDAP bind as {dn}: {code} {policy:?}"));
        }
        report.push(format!("LDAP {code} passwordExpired"));
        let _ = crate::dirsrvstep::end(s);

        // QAP.
        let e = crate::qap::sign_on_refused(self, s, USER, SHIPPED)?;
        if !e.contains("CPD9BAE") {
            return Err(format!("QAP: {e}"));
        }
        report.push("QAP CPD9BAE".into());

        // What is not there.
        let ssh = s.command("STRTCPSVR SERVER(*SSHD)", CMD)?;
        if !ssh.contains("cannot be started") {
            return Err(format!("STRTCPSVR *SSHD:\n{ssh}"));
        }
        report.push(
            "SSH not in this release, QSI takes no profile password, no REXEC or POP3 server"
                .into(),
        );
        Ok(())
    }
}
