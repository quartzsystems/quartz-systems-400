// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Steps 227 and 228: the network diagnostics of the netdiag round.
//!
//! - 227: `WRKTCPSTS` is `NETSTAT` under another name: over a TN5250
//!   session each option's screen (the menu, `*IFC`, `*RTE`, `*CNN`,
//!   `*IFC6`, `*RTE6`, `*CNN6`, `*STATUS`) is the same from both, with
//!   the connections' and the stack's counting digits masked; the
//!   menu's option 10 shows the stack status; at the console the text
//!   forms agree too.
//! - 228: `PING` and `TRACEROUTE`'s dependencies refuse with IBM's
//!   messages, `VFYTCPCNN` answers, `TRACEROUTE OUTPUT(*VERBOSE)` dumps
//!   the packets, `OUTPUT(*DTAQ)` sends its messages to a data queue and
//!   `FRAGMENT(*NO)` reaches the gateway; an IR program lists the ARP and
//!   neighbour tables (`QtocLstPhyIfcARPTbl`, `QtocLstNeighborTbl`) and
//!   finds the gateway; `SYSTOOLS.PING` answers from SQL.

use std::time::{Duration, Instant};

use tn5250_driver::script::Context;
use tn5250_driver::{Connect, ScriptOptions};

use crate::phase5::SECOFR_PASSWORD;
use crate::phase8::{connect, run, secofr};
use crate::qemu::session::Session;
use crate::steps::{CMD, Suite};
use crate::tcp::GUEST;

/// QEMU's gateway.
const GATEWAY: &str = "10.0.2.2";

/// A console command whose output holds every one of `want`.
fn expect(s: &mut Session, line: &str, want: &[&str]) -> Result<String, String> {
    let out = s.command(line, CMD)?;
    match want.iter().find(|w| !out.contains(*w)) {
        None => Ok(out),
        Some(w) => Err(format!("{line}: no {w} in:\n{out}")),
    }
}

/// The IR program that lists both tables into a user space and shows
/// each ARP entry's address and the neighbour count.
const ARPLST: &str = r#"module ARPLST
extern sysapi QUSCRTUS($n: char(20), $a: char(10), $s: i32, $i: char(1), $au: char(10), $t: char(50), $r: char(10), $err: char(16))
extern sysapi QUSRTVUS($n: char(20), $st: i32, $l: i32, $d: char(192), $err: char(16))
extern proc QtocLstPhyIfcARPTbl(byval $us: ptr, byval $f: ptr, byval $l: ptr, byval $e: ptr) -> i32
extern proc QtocLstNeighborTbl(byval $us: ptr, byval $f: ptr, byval $l: ptr, byval $e: ptr) -> i32
static $us: char(20) inz("ARPLST    QGPL")
static $attr: char(10) inz("LIST")
static $size: i32 inz(4096)
static $init: char(1) inz(x"00")
static $auth: char(10) inz("*ALL")
static $text: char(50)
static $yes: char(10) inz("*YES")
static $err: char(16) inz(x"00000010000000000000000000000000")
static $err2: char(16) inz(x"00000010000000000000000000000000")
static $afmt: char(8) inz("ARPT0100")
static $nfmt: char(8) inz("NNCT0100")
static $all: char(10) inz("*ALL")
static $buf: char(192)
static $one: i32 inz(1)
static $hlen: i32 inz(192)
static $at: i32
static $i: i32
static $n: i32
static $sz: i32
static $id: char(7)
static $ip: char(15)
proc ARPLST() entry {
L0:
  sysapi QUSCRTUS($us, $attr, $size, $init, $auth, $text, $yes, $err)
  %u = addr $us
  %f = addr $afmt
  %l = addr $all
  %e = addr $err2
  %r = callb QtocLstPhyIfcARPTbl(%u, %f, %l, %e)
  str.subst $id, $err2, 9, 7
  dsply "ARPLST-ERR"
  dsply $id
  sysapi QUSRTVUS($us, $one, $hlen, $buf, $err)
  %b = addr $buf
  %n = load [%b +132]:i32
  %o = load [%b +124]:i32
  %s = load [%b +136]:i32
  dsply "ARPLST-ARP"
  dsply %n
  %st = add %o, 1
  store $at, %st
  store $n, %n
  store $sz, %s
  %z = const.i32 0
  store $i, %z
  br TEST
TEST:
  %iv = load $i
  %nv = load $n
  %done = cmp.ge %iv, %nv
  brif %done, NBR, BODY
BODY:
  sysapi QUSRTVUS($us, $at, $hlen, $buf, $err)
  str.subst $ip, $buf, 1, 15
  dsply $ip
  %a = load $at
  %w = load $sz
  %a2 = add %a, %w
  store $at, %a2
  %i2 = add %iv, 1
  store $i, %i2
  br TEST
NBR:
  %f6 = addr $nfmt
  %r6 = callb QtocLstNeighborTbl(%u, %f6, %l, %e)
  str.subst $id, $err2, 9, 7
  dsply "ARPLST-ERR6"
  dsply $id
  sysapi QUSRTVUS($us, $one, $hlen, $buf, $err)
  %n6 = load [%b +132]:i32
  %s6 = load [%b +136]:i32
  dsply "ARPLST-NBR"
  dsply %n6
  dsply %s6
  ret
}
"#;

/// The screen's rows, digits masked when `mask`.
fn rows(d: &tn5250_driver::session::Session, mask: bool) -> Vec<String> {
    d.term
        .text_rows()
        .into_iter()
        .map(|r| {
            if mask {
                r.chars()
                    .map(|c| if c.is_ascii_digit() { '9' } else { c })
                    .collect()
            } else {
                r
            }
        })
        .collect()
}

impl Suite {
    /// Step 227: `WRKTCPSTS` shows what `NETSTAT` shows.
    pub(crate) fn wrktcpsts_screens(&self, s: &mut Session) -> Result<String, String> {
        // The text forms at the console first.
        for opt in ["*IFC", "*RTE", "*IFC6", "*RTE6"] {
            let a = s.command(&format!("NETSTAT OPTION({opt})"), CMD)?;
            let b = s.command(&format!("WRKTCPSTS OPTION({opt})"), CMD)?;
            if a.trim() != b.trim() || a.trim().is_empty() {
                return Err(format!("{opt} at the console:\n{a}\n---\n{b}"));
            }
        }
        let port = self.telnet_port().ok_or("the launch has no telnet port")?;
        let connect_to = Connect::qs400(port, "QSECOFR", SECOFR_PASSWORD);
        let options = ScriptOptions::default();
        let mut ctx = Context::new(&connect_to, &options);
        let mut d = connect(port, "QSECOFR", SECOFR_PASSWORD)?;
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until && !d.term.contains("Sign On") {
            d.pump().map_err(|e| format!("{e:#}"))?;
        }
        secofr(&mut d, &mut ctx)?;
        run(&mut d, &mut ctx, "wait \"Main Menu\"\n")?;
        let views: [(&str, &str, bool); 8] = [
            ("", "Work with TCP/IP Network Status", false),
            ("*IFC", "Work with TCP/IP Interface Status", false),
            ("*RTE", "Display TCP/IP Route Information", false),
            ("*CNN", "Work with IPv4 Connection Status", true),
            ("*IFC6", "Work with IPv6 Interface Status", false),
            ("*RTE6", "Display IPv6 Route Information", false),
            ("*CNN6", "Work with IPv6 Connection Status", true),
            ("*STATUS", "Display TCP/IP Stack Status", true),
        ];
        let mut shown = Vec::new();
        for (opt, title, mask) in views {
            let mut screens = Vec::new();
            for cmd in ["NETSTAT", "WRKTCPSTS"] {
                let line = if opt.is_empty() {
                    cmd.to_string()
                } else {
                    format!("{cmd} OPTION({opt})")
                };
                run(
                    &mut d,
                    &mut ctx,
                    &format!("type {line}\nkey enter\nwait \"{title}\"\nsettle 800\n"),
                )
                .map_err(|e| format!("{line}: {e}"))?;
                screens.push(rows(&d, mask));
                run(&mut d, &mut ctx, "key f3\nwait \"Main Menu\"\n")
                    .map_err(|e| format!("{line}, F3: {e}"))?;
            }
            if screens[0] != screens[1] {
                return Err(format!(
                    "{opt}: NETSTAT and WRKTCPSTS differ:\n{}\n---\n{}",
                    screens[0].join("\n"),
                    screens[1].join("\n")
                ));
            }
            shown.push(if opt.is_empty() { "the menu" } else { opt });
        }
        // The menu's option 10.
        run(
            &mut d,
            &mut ctx,
            "type WRKTCPSTS\nkey enter\nwait \"Work with TCP/IP Network Status\"\ntype 10\nkey enter\nwait \"Display TCP/IP Stack Status\"\nkey f3\nsettle 800\n",
        )?;
        if !d.term.contains("Main Menu") {
            run(&mut d, &mut ctx, "key f3\nwait \"Main Menu\"\n")?;
        }
        run(
            &mut d,
            &mut ctx,
            "type signoff\nkey enter\nwait \"Sign On\"\n",
        )?;
        d.disconnect();
        Ok(format!(
            "NETSTAT and WRKTCPSTS alike for {} and as text; option 10 from WRKTCPSTS's menu",
            shown.join(", ")
        ))
    }

    /// Step 228: `PING` and `TRACEROUTE`'s parameters, the neighbour
    /// APIs and `SYSTOOLS.PING`.
    #[allow(clippy::unused_self)] // the steps share one signature
    pub(crate) fn net_diagnostics(&self, s: &mut Session) -> Result<String, String> {
        // The dependencies, with IBM's messages.
        expect(s, "PING RMTSYS(*INTNETADR)", &["CPD0150"])?;
        expect(
            s,
            "PING RMTSYS(LOOPBACK) INTNETADR('127.0.0.1')",
            &["TCP9095"],
        )?;
        expect(
            s,
            &format!("TRACEROUTE RMTSYS('{GATEWAY}') OUTPUT(*DTAQ)"),
            &["TCP3250"],
        )?;
        expect(
            s,
            &format!("TRCTCPRTE RMTSYS('{GATEWAY}') DTAQ(QGPL/TRDQ)"),
            &["TCP3251"],
        )?;
        expect(
            s,
            &format!("VFYTCPCNN RMTSYS(*INTNETADR) INTNETADR('{GUEST}') NBRPKT(1)"),
            &["TCP3210", "1 of 1"],
        )?;
        // *VERBOSE: each packet and its bytes.
        expect(
            s,
            &format!(
                "TRACEROUTE RMTSYS('{GATEWAY}') RANGE(1 2) PROBES(1) WAITTIME(2) OUTPUT(*VERBOSE)"
            ),
            &["CPF9898", "CPF9897", GATEWAY],
        )?;
        expect(
            s,
            &format!(
                "TRACEROUTE RMTSYS('{GATEWAY}') RANGE(1 2) PROBES(1) WAITTIME(2) FRAGMENT(*NO)"
            ),
            &["TCP3260", GATEWAY],
        )?;
        // *DTAQ: the messages as entries.
        let _ = s.command("DLTDTAQ DTAQ(QGPL/TRDQ)", CMD)?;
        expect(
            s,
            "CRTDTAQ DTAQ(QGPL/TRDQ) MAXLEN(512)",
            &["TRDQ", "created"],
        )?;
        s.command(
            &format!("TRACEROUTE RMTSYS('{GATEWAY}') RANGE(1 2) PROBES(1) WAITTIME(2) OUTPUT(*DTAQ) DTAQ(QGPL/TRDQ)"),
            CMD,
        )?;
        let q = expect(
            s,
            "svc.sql SELECT MESSAGE_DATA FROM TABLE(QSYS2/DATA_QUEUE_ENTRIES('TRDQ', 'QGPL')) X;",
            &["TCP3260", GATEWAY],
        )?;
        let entries = q.matches("TCP32").count();
        // The neighbour tables, after a ping fills the gateway's entry.
        expect(
            s,
            &format!("PING RMTSYS('{GATEWAY}') NBRPKT(1)"),
            &["1 of 1"],
        )?;
        crate::phase5::build(s, "ARPLST", ARPLST)?;
        let arp = expect(
            s,
            "call QGPL/ARPLST",
            &["ARPLST-ARP", "ARPLST-NBR", GATEWAY],
        )?;
        if arp.contains("TCP2640") || arp.contains("CPF3C21") {
            return Err(format!("the neighbour lists failed:\n{arp}"));
        }
        // SYSTOOLS.PING.
        expect(
            s,
            "svc.sql SELECT RESULT, PACKETS_SENT, RESPONSES_RETURNED, REMOTE_IP_ADDRESS FROM TABLE(SYSTOOLS/PING(REMOTE_IP_ADDRESS => '127.0.0.1', NUMBER_PACKETS_TO_SEND => 2)) X;",
            &["SUCCESS", "127.0.0.1"],
        )?;
        expect(
            s,
            &format!(
                "svc.sql SELECT RESULT, PERCENT_SUCCESSFUL FROM TABLE(SYSTOOLS/PING(REMOTE_IP_ADDRESS => '{GATEWAY}', NUMBER_PACKETS_TO_SEND => 1)) X;"
            ),
            &["SUCCESS", "100"],
        )?;
        expect(
            s,
            "svc.sql SELECT RESULT FROM TABLE(SYSTOOLS/PING(REMOTE_IP_ADDRESS => '::1', NUMBER_PACKETS_TO_SEND => 1)) X;",
            &["SUCCESS"],
        )?;
        let _ = s.command("DLTDTAQ DTAQ(QGPL/TRDQ)", CMD)?;
        Ok(format!(
            "CPD0150, TCP9095, TCP3250 and TCP3251 refusals; VFYTCPCNN; TRACEROUTE *VERBOSE, FRAGMENT(*NO) and *DTAQ ({entries} entries); ARP and neighbour lists with {GATEWAY}; SYSTOOLS.PING to 127.0.0.1, {GATEWAY} and ::1"
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use mi::MemUserSpaces;
    use mi::exec::Program;
    use sysapi::MemProvider;
    use sysapi::netsts::Neighbor;

    /// The program runs over a neighbour cache in memory and shows the
    /// gateway.
    #[test]
    fn the_list_program_shows_the_gateway() {
        let mut p = Program::from_text(super::ARPLST).unwrap_or_else(|e| panic!("{e}"));
        p.job()
            .usrspcs
            .set_source(Box::new(MemUserSpaces::default()));
        let gw = Neighbor {
            addr: super::GATEWAY.parse().ok(),
            lladdr: vec![0x52, 0x55, 0x0a, 0, 2, 2],
            line: "ETHLINE".into(),
            nud: 0x02,
            ..Neighbor::default()
        };
        let mut mem = MemProvider::default();
        mem.neighbors = Some(vec![gw]);
        sysapi::install(p.job(), Rc::new(RefCell::new(mem)));
        p.call_entry().unwrap_or_else(|e| panic!("{e}"));
        let said = p.job().console.join("\n");
        assert!(said.contains("ARPLST-NBR"), "{said}");
        assert!(said.contains(super::GATEWAY), "{said}");
    }
}
