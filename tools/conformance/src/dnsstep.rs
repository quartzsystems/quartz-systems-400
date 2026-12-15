// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The DNS steps of the disk suite (docs/TCPIP.md, "DNS tools"), on
//! the main guest, against the DNS fixture (`nettools::dns::fixture`)
//! the harness serves on the host's loopback (the guest's `10.0.2.2`):
//!
//! | Step | What |
//! |---|---|
//! | 221 | `CHGTCPDMN` to the fixture; `NSLOOKUP`, `DIG` and `HOST`: forward, reverse, MX, TXT, `NXDOMAIN` (`DNS0024`) |
//! | 222 | a server that never answers (time-out), a truncated answer asked again over TCP, `TOSTMF` (`DNS0042`), a refused value (`DNS0001`), `QSYS2.DNS_LOOKUP` and `DNS_LOOKUP_IP` |
//! | 223 | `NSUPDATE` from a batch file signed with a TSIG key: the record added and read back with `DIG`; a wrong key refused |

use std::net::{SocketAddr, UdpSocket};
use std::sync::Mutex;
use std::time::Duration;

use nettools::dns::fixture::{Server, sample};
use nettools::dns::tsig::Key;

use crate::qemu::session::Session;
use crate::steps::{CMD, Suite};

/// The guest's view of the host (QEMU's user network).
const HOST: &str = "10.0.2.2";
/// The update key the fixture takes, `nsupdate -y`'s form.
const KEY: &str = "hmac-sha256:upd.example.test:c2VjcmV0LWtleS1mb3ItcXM0MDAtZG5zLXRlc3RzISE=";
/// A key of the same name with another secret.
const WRONG_KEY: &str = "hmac-sha256:upd.example.test:d3Jvbmctc2VjcmV0LXdyb25nLXNlY3JldCEhISE=";

/// The fixture and a socket that never answers, kept across the steps.
struct Fixture {
    server: Server,
    silent: UdpSocket,
}

static FIXTURE: Mutex<Option<Fixture>> = Mutex::new(None);

/// The fixture's port, started on first use.
pub(crate) fn fixture() -> Result<(u16, u16), String> {
    let mut f = FIXTURE.lock().map_err(|e| e.to_string())?;
    if f.is_none() {
        let mut data = sample();
        data.update_key = Some(Key::from_spec(KEY).map_err(|e| e.to_string())?);
        let lo: SocketAddr = "127.0.0.1:0".parse().map_err(|e| format!("{e}"))?;
        let server = Server::start(lo, data).map_err(|e| format!("the DNS fixture: {e}"))?;
        let silent = UdpSocket::bind(lo).map_err(|e| e.to_string())?;
        *f = Some(Fixture { server, silent });
    }
    let x = f.as_ref().ok_or("no fixture")?;
    let silent = x.silent.local_addr().map_err(|e| e.to_string())?.port();
    Ok((x.server.addr.port(), silent))
}

/// What a step found wrong; the step goes on and reports them all.
static WRONG: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A console command whose output should hold every one of `want`.
fn expect(s: &mut Session, line: &str, want: &[&str]) -> Result<String, String> {
    let out = s.command(line, Duration::from_secs(60))?;
    if let Some(w) = want.iter().find(|w| !out.contains(*w))
        && let Ok(mut v) = WRONG.lock()
    {
        v.push(format!("{line}: no {w:?} in:\n{out}"));
    }
    Ok(out)
}

/// The step's result: `ok`, or everything found wrong.
fn done(ok: String) -> Result<String, String> {
    let wrong: Vec<String> = WRONG
        .lock()
        .map(|mut v| v.drain(..).collect())
        .unwrap_or_default();
    if wrong.is_empty() {
        Ok(ok)
    } else {
        Err(wrong.join("\n\n"))
    }
}

#[allow(clippy::unused_self)] // the steps share one signature
impl Suite {
    /// Step 221: the name servers set to the fixture; the three query
    /// commands, by both names.
    pub(crate) fn dns_queries(&self, s: &mut Session) -> Result<String, String> {
        let (port, _) = fixture()?;
        s.command(
            &format!(
                "CHGTCPDMN DMNNAME('example.test') DMNSCHLIST('example.test') INTNETADR('{HOST}') PORT({port}) PROTOCOL(*UDP)"
            ),
            CMD,
        )?;
        expect(
            s,
            "NSLOOKUP HOSTNAME('www.example.test')",
            &[
                "Server:",
                HOST,
                "Name:\twww.example.test",
                "Address: 192.0.2.10",
            ],
        )?;
        expect(
            s,
            "STRDNSQRY HOSTNAME('www')",
            // The search list's case is CHGTCPDMN's to keep.
            &["Name:\twww.", "192.0.2.10", "2001:db8::10"],
        )?;
        let dig = expect(
            s,
            "DIG HOSTNAME('www.example.test')",
            &[
                "; <<>> dig (QS/400",
                "status: NOERROR",
                "flags: qr aa rd",
                ";; ANSWER SECTION:",
                "192.0.2.10",
                &format!(";; SERVER: {HOST}#{port}"),
            ],
        )?;
        expect(
            s,
            "STRDIGQRY HOSTNAME('192.0.2.10') REVERSE(*YES) SHORT(*YES)",
            &["www.example.test."],
        )?;
        expect(
            s,
            "DIG HOSTNAME('example.test') TYPE(*MX) SHORT(*YES)",
            &["10 mail.example.test."],
        )?;
        expect(
            s,
            "HOST HOSTNAME('example.test') TYPE(*TXT)",
            &["example.test descriptive text \"v=spf1 -all\""],
        )?;
        expect(
            s,
            "STRHOSTQRY HOSTNAME('mail.example.test')",
            &["mail.example.test has address 192.0.2.25"],
        )?;
        expect(
            s,
            "HOST HOSTNAME('192.0.2.25')",
            &["25.2.0.192.in-addr.arpa domain name pointer mail.example.test."],
        )?;
        expect(
            s,
            "HOST HOSTNAME('nowhere.example.test')",
            &[
                "Host nowhere.example.test not found: 3(NXDOMAIN)",
                "DNS0024",
            ],
        )?;
        expect(
            s,
            "DIG HOSTNAME('nowhere.example.test')",
            &[
                "status: NXDOMAIN",
                ";; AUTHORITY SECTION:",
                "hostmaster.example.test.",
            ],
        )?;
        done(format!(
            "fixture on host port {port}; {} lines of dig",
            dig.lines().count()
        ))
    }

    /// Step 222: time-out, TCP fallback, an output file, a refusal and
    /// the SQL services.
    pub(crate) fn dns_edges(&self, s: &mut Session) -> Result<String, String> {
        let (_, silent) = fixture()?;
        expect(
            s,
            &format!(
                "DIG HOSTNAME('www.example.test') DMNNAMSVR('{HOST}') PORT({silent}) TIMEOUT(1) UDPTRIES(1)"
            ),
            &[
                ";; connection timed out; no servers could be reached",
                "DNS0024",
            ],
        )?;
        expect(
            s,
            "DIG HOSTNAME('big.example.test') TYPE(*TXT) NOEDNS(*YES)",
            &[
                ";; Truncated, retrying in TCP mode.",
                "15xxxx",
                "status: NOERROR",
            ],
        )?;
        expect(
            s,
            "DIG HOSTNAME('big.example.test') TYPE(*TXT) PROTOCOL(*TCP) STATS(*YES)",
            &["15xxxx", "status: NOERROR"],
        )?;
        let _ = s.command("svc.ifs rm /tmp/dnsstep.txt", CMD);
        expect(
            s,
            "DIG HOSTNAME('www.example.test') SHORT(*YES) TOSTMF('/tmp/dnsstep.txt')",
            &["DNS0042", "/tmp/dnsstep.txt"],
        )?;
        expect(s, "svc.ifs cat /tmp/dnsstep.txt", &["192.0.2.10"])?;
        expect(
            s,
            "DIG HOSTNAME('www.example.test') SIGCHASE(*YES)",
            &["DNS0001", "SIGCHASE"],
        )?;
        expect(s, "NSLOOKUP", &["CPF9B71"])?;
        let sql = expect(
            s,
            "svc.sql SELECT ADDRESS_SPACE_TYPE, IP_ADDRESS, AUTHORITATIVE FROM TABLE(QSYS2.DNS_LOOKUP('www')) X;",
            &["IPV4", "192.0.2.10", "IPV6", "2001:db8::10", "YES"],
        )?;
        expect(
            s,
            &format!(
                "svc.sql SELECT IP_ADDRESS FROM TABLE(QSYS2.DNS_LOOKUP(SEARCH_NAME => 'mail.example.test', DOMAIN_SERVER => '{HOST}')) X;"
            ),
            &["192.0.2.25"],
        )?;
        expect(
            s,
            "svc.sql VALUES QSYS2.DNS_LOOKUP_IP('192.0.2.25');",
            &["mail.example.test"],
        )?;
        done(format!("DNS_LOOKUP: {} lines", sql.lines().count()))
    }

    /// Step 223: a signed update from a batch file, read back; a wrong
    /// key refused.
    pub(crate) fn dns_update(&self, s: &mut Session) -> Result<String, String> {
        let (port, _) = fixture()?;
        let script = format!(
            "server {HOST} {port}\\nzone example.test\\nupdate add new.example.test 300 A 192.0.2.77\\nsend\\n"
        );
        s.command(
            &format!("QSH CMD('printf \"{script}\" > /tmp/dnsupd.txt')"),
            CMD,
        )?;
        let out = expect(
            s,
            &format!("NSUPDATE BCHFILE('/tmp/dnsupd.txt') KEYNAME('{KEY}')"),
            &[],
        )?;
        if out.contains("DNS0024")
            && let Ok(mut v) = WRONG.lock()
        {
            v.push(format!("the update failed:\n{out}"));
        }
        expect(
            s,
            "DIG HOSTNAME('new.example.test') SHORT(*YES)",
            &["192.0.2.77"],
        )?;
        let script = format!(
            "server {HOST} {port}\\nzone example.test\\nupdate delete new.example.test A\\nsend\\n"
        );
        s.command(
            &format!("QSH CMD('printf \"{script}\" > /tmp/dnsupd2.txt')"),
            CMD,
        )?;
        expect(
            s,
            &format!("RUNDNSUPD BCHFILE('/tmp/dnsupd2.txt') KEYNAME('{WRONG_KEY}')"),
            &["DNS0024"],
        )?;
        expect(
            s,
            "DIG HOSTNAME('new.example.test') SHORT(*YES)",
            &["192.0.2.77"],
        )?;
        expect(s, "NSUPDATE LOCALHOST(*YES)", &["DNS0001", "LOCALHOST"])?;
        // The name servers back as the suite found them.
        s.command(
            "CHGTCPDMN DMNNAME(*NONE) DMNSCHLIST(*DFT) INTNETADR(*NONE *NONE *NONE) PORT(53)",
            CMD,
        )?;
        done("new.example.test added with TSIG; a wrong key refused".into())
    }
}
