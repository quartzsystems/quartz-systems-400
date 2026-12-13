// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Step 10's sign-on tokens: after an upgrade to V1R3M0 or later, the
//! older release's profile signs on by password substitute at `QPWDLVL`
//! 0, 2, 3 and 4 (TN5250E and the host sign-on server), its tokens
//! converted once at the first IPL (docs/SECURITY.md §12.1), and the
//! host server's change password works from the converted tokens.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use hostsvr::common::rc;
use hostsvr::crypt::{Level, Seeds, change_password, substitute};
use hostsvr::frame::{Frame, Param};
use hostsvr::signon::Attributes;
use tn5250_driver::Encoding;

use crate::install::{NEW_PW, OLD_PW, OLD_USER};
use crate::qemu::session::Session;
use crate::steps::{CMD, SRC_IPL_COMPLETE, Suite};

/// slic's line when the first IPL sealed an older release's tokens.
const SEALED: &str = "qsstg: password tokens sealed for ";

/// The sign-on server.
const SIGNON: u16 = 0xE009;

fn user_param(u: &str) -> Param {
    let mut b = ccsid::to_ebcdic(u).unwrap_or_default();
    b.resize(10, 0x40);
    Param::new(0x1104, b)
}

/// One connection to the forwarded sign-on server.
struct HostSignon {
    s: TcpStream,
    seeds: Seeds,
    level: u8,
}

impl HostSignon {
    /// Connects (retrying while the server starts) and exchanges seeds.
    fn connect(port: u16) -> Result<Self, String> {
        let end = Instant::now() + Duration::from_secs(90);
        loop {
            match Self::try_connect(port) {
                Ok(c) => return Ok(c),
                Err(e) if Instant::now() >= end => return Err(e),
                Err(_) => std::thread::sleep(Duration::from_secs(2)),
            }
        }
    }

    fn try_connect(port: u16) -> Result<Self, String> {
        let s = TcpStream::connect(("127.0.0.1", port))
            .map_err(|e| format!("sign-on server {port}: {e}"))?;
        s.set_read_timeout(Some(Duration::from_secs(30)))
            .map_err(|e| e.to_string())?;
        let mut c = Self {
            s,
            seeds: Seeds {
                client: [2, 3, 5, 7, 11, 13, 17, 19],
                server: [0; 8],
            },
            level: 0,
        };
        let f = c.ask(
            0x7003,
            Vec::new(),
            vec![
                Param::u32(0x1101, 1),
                Param::u16(0x1102, 10),
                Param::new(0x1103, c.seeds.client),
            ],
        )?;
        let a = Attributes::from_params(&f.params).map_err(|e| format!("attributes: {e}"))?;
        c.seeds.server = a.seed.ok_or("no server seed")?;
        c.level = a.password_level.ok_or("no password level")?;
        Ok(c)
    }

    fn ask(&mut self, id: u16, template: Vec<u8>, params: Vec<Param>) -> Result<Frame, String> {
        let req = Frame::new(SIGNON, id, template, params).encode();
        self.s.write_all(&req).map_err(|e| e.to_string())?;
        let mut len = [0u8; 4];
        self.s
            .read_exact(&mut len)
            .map_err(|e| format!("no reply to {id:#06x}: {e}"))?;
        let mut b = len.to_vec();
        b.resize(u32::from_be_bytes(len) as usize, 0);
        self.s
            .read_exact(&mut b[4..])
            .map_err(|e| format!("short reply to {id:#06x}: {e}"))?;
        Frame::decode(&b).map_err(|e| format!("reply to {id:#06x}: {e}"))
    }

    fn rc(f: &Frame) -> u32 {
        f.template
            .get(..4)
            .map_or(u32::MAX, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Sign-on information with a substitute: the return code.
    fn sign_on(&mut self, user: &str, password: &str) -> Result<u32, String> {
        let lv = Level::from_qpwdlvl(self.level);
        let sub = substitute(lv, user, password, &self.seeds).map_err(|e| e.to_string())?;
        let f = self.ask(
            0x7004,
            vec![lv.auth_scheme()],
            vec![
                Param::u32(0x1113, 13488),
                Param::new(0x1105, sub),
                user_param(user),
            ],
        )?;
        Ok(Self::rc(&f))
    }

    /// Change password: the return code.
    fn change(&mut self, user: &str, old: &str, new: &str) -> Result<u32, String> {
        let lv = Level::from_qpwdlvl(self.level);
        let c = change_password(lv, user, old, new, &self.seeds).map_err(|e| e.to_string())?;
        let mut params = vec![
            user_param(user),
            Param::new(0x1105, c.substitute),
            Param::new(0x110C, c.old_protected),
            Param::new(0x110D, c.new_protected),
        ];
        if lv != Level::Des {
            params.extend([
                Param::u32(0x111C, c.old_len),
                Param::u32(0x111D, c.new_len),
                Param::u32(0x111E, 13488),
            ]);
        }
        let f = self.ask(0x7005, vec![lv.auth_scheme()], params)?;
        Ok(Self::rc(&f))
    }
}

/// The servers the checks use, started and waited for.
fn servers_up(s: &mut Session) -> Result<(), String> {
    crate::tcp::guest_address(s)?;
    let _ = s.command("STRTCPSVR SERVER(*TELNET)", CMD);
    let _ = s.command("STRHOSTSVR SERVER(*SIGNON)", CMD);
    let end = Instant::now() + Duration::from_secs(120);
    loop {
        let jobs = s.command("WRKACTJOB", CMD)?;
        if jobs.contains("QZSOSGND") && jobs.contains("QTVTELNET") {
            return Ok(());
        }
        if Instant::now() >= end {
            return Err(format!(
                "the sign-on server or telnet is not active:\n{jobs}"
            ));
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

impl Suite {
    /// `pwrdwn restart` to the prompt. The upgrade's media stays first:
    /// its IPL menu, option 1, the IPL options as they are.
    fn slip_restart(&self, s: &mut Session) -> Result<(), String> {
        s.send("pwrdwn restart")?;
        s.expect("SRC D1001090", Duration::from_secs(90))?;
        s.expect("IPL or Install the System", self.boot_timeout * 2)?;
        s.send("1")?;
        crate::dst::answer_ipl_options(s, self.boot_timeout * 2)?;
        s.expect(SRC_IPL_COMPLETE, self.boot_timeout * 3)?;
        s.expect(crate::PROMPT, CMD)?;
        Ok(())
    }

    /// The older release's profile by substitute at `level`, which is
    /// set (with an IPL) when it is not the system's.
    fn tokens_at(&self, s: &mut Session, level: u8) -> Result<String, String> {
        let host = crate::tcp::forward_port(self, crate::tcp::GUEST, 8476)?;
        servers_up(s)?;
        let mut c = HostSignon::connect(host)?;
        if c.level != level {
            let out = s.command(&format!("CHGSYSVAL SYSVAL(QPWDLVL) VALUE({level})"), CMD)?;
            if out.contains("CPF") {
                return Err(format!("QPWDLVL {level}:\n{out}"));
            }
            drop(c);
            self.slip_restart(s)?;
            servers_up(s)?;
            c = HostSignon::connect(host)?;
            if c.level != level {
                return Err(format!("the sign-on server says QPWDLVL {}", c.level));
            }
        }
        let r = c.sign_on(OLD_USER, OLD_PW)?;
        if r != rc::OK {
            let log = s.command("dsplog", CMD).unwrap_or_default();
            return Err(format!(
                "QPWDLVL {level}: the host substitute for {OLD_USER} returned {r:#010x}\n{log}"
            ));
        }
        let mut done = format!("QPWDLVL {level}: host server");
        // The driver has DES and SHA-1 substitutes, not SHA-512.
        let enc = match level {
            0 | 1 => Some(Encoding::Des),
            2 | 3 => Some(Encoding::Sha),
            _ => None,
        };
        if let Some(enc) = enc {
            let port = self.telnet_port().ok_or("the launch has no telnet port")?;
            let want = ["Main Menu", "Sign-on Information", "Sign On"];
            let (i, screen) = crate::netauto::telnet_as(port, OLD_USER, OLD_PW, true, enc, &want)?;
            if i > 1 {
                return Err(format!(
                    "QPWDLVL {level}: the TN5250E substitute did not sign {OLD_USER} on:\n{screen}"
                ));
            }
            done.push_str(" and TN5250E");
        }
        Ok(done)
    }

    /// After an upgrade to V1R3M0 or later, before any sign-on with the
    /// clear password (which would heal a missing token).
    pub(crate) fn tokens_after_upgrade(
        &self,
        s: &mut Session,
        old: &str,
    ) -> Result<String, String> {
        // The first IPL sealed the older release's tokens, once.
        let sealed = s
            .log
            .lines()
            .find_map(|l| l.split(SEALED).nth(1))
            .and_then(|l| l.split_whitespace().next())
            .and_then(|n| n.parse::<u32>().ok())
            .ok_or_else(|| format!("the first IPL sealed no tokens from {old}"))?;
        if sealed == 0 {
            return Err("no profile converted".into());
        }
        let log = s.command("dsplog", CMD)?;
        if !log.contains("CPI22B0") && !log.contains("sealed sign-on tokens") {
            return Err(format!("QHST has no CPI22B0:\n{log}"));
        }
        let mut done = Vec::new();
        for level in [3, 0, 2, 4] {
            done.push(self.tokens_at(s, level)?);
        }
        // Change password through the host server, from the tokens alone.
        let host = crate::tcp::forward_port(self, crate::tcp::GUEST, 8476)?;
        let mut c = HostSignon::connect(host)?;
        let r = c.change(OLD_USER, "WRONG26X", NEW_PW)?;
        if r != rc::PASSWORD_INCORRECT {
            return Err(format!("a wrong old password returned {r:#010x}"));
        }
        let r = c.change(OLD_USER, OLD_PW, NEW_PW)?;
        if r != rc::OK {
            let log = s.command("dsplog", CMD).unwrap_or_default();
            return Err(format!(
                "the host change password returned {r:#010x}\n{log}"
            ));
        }
        let r = HostSignon::connect(host)?.sign_on(OLD_USER, NEW_PW)?;
        if r != rc::OK {
            return Err(format!("the changed password returned {r:#010x}"));
        }
        // The IPLs filled the older release's 64 KB audit receiver
        // (`MNGRCV(*USER)`: nothing more written): a new one for the rest.
        let out = s.command("CHGJRN JRN(QSYS/QAUDJRN) JRNRCV(*GEN)", CMD)?;
        if out.contains("CPF") {
            return Err(format!("CHGJRN QAUDJRN:\n{out}"));
        }
        // Back to the older password and the shipped QPWDLVL for the rest.
        let out = s.command(
            &format!("CHGUSRPRF USRPRF({OLD_USER}) PASSWORD({OLD_PW})"),
            CMD,
        )?;
        if out.contains("CPF") {
            return Err(format!("CHGUSRPRF:\n{out}"));
        }
        let cp = s.command("dspaudjrne ENTTYP(CP)", CMD)?;
        if !cp.contains("CHGUSRPRF") {
            return Err(format!(
                "no CP entry for CHGUSRPRF in the new receiver:\n{cp}"
            ));
        }
        let out = s.command("CHGSYSVAL SYSVAL(QPWDLVL) VALUE(3)", CMD)?;
        if out.contains("CPF") {
            return Err(format!("QPWDLVL 3:\n{out}"));
        }
        self.slip_restart(s)?;
        // Converted once: the later IPLs found nothing to seal.
        let times = s.log.matches(SEALED).count();
        if times != 1 {
            return Err(format!("tokens sealed at {times} IPLs, not 1"));
        }
        Ok(format!(
            "{sealed} profile(s) from {old} sealed at the first IPL (CPI22B0), none after; \
             {OLD_USER} by substitute: {}; host change password (a wrong old one refused)",
            done.join(", ")
        ))
    }
}
