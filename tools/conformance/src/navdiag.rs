// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Steps 229 and 230: Navigator's Network > Diagnostics page against the
//! live system (`NAVIGATOR` started, over 2002).
//!
//! - 229: as `QSECOFR`, each form: a ping of QEMU's gateway, a trace
//!   route to it, DNS lookups through the DNS fixture of steps 221-223
//!   (a name, an address's name), a connection test to the page's own
//!   port and with TLS to 2005; a value out of range refused with the
//!   form kept; a ping that would run long cancelled; the connections
//!   filtered to port 2002 with the `NAVIGATOR` job; the neighbour
//!   table with the gateway.
//! - 230: the communications trace as `QSECOFR` (start, the status,
//!   the download, end, delete); then a profile without `*SERVICE`: the
//!   section's note in place of the form, a start and a download
//!   refused with the Not authorized page, its own ping run as itself;
//!   then QAP's `NetDiag` (`qap/netdiag.rs`).

use std::time::{Duration, Instant};

use crate::httpadm::{Reply, enc, secofr_password, session_cookie, want};
use crate::navstep::{csrf_in, nav};
use crate::phase5::SECOFR_PASSWORD;
use crate::qemu::session::Session;
use crate::steps::{CMD, Suite};
use crate::tcp::{GUEST, forward_port};

/// QEMU's gateway.
const GATEWAY: &str = "10.0.2.2";
/// An address on QEMU's network nothing answers.
const SILENT: &str = "10.0.2.99";
/// The page.
const HOME: &str = "/tcp/diag";
/// The profile without `*SERVICE`.
const USER: &str = "NDNAVTEST";
/// Its password.
const PASSWORD: &str = "Diag4Step";

/// `STRTCPSVR` of Navigator, waiting out an earlier end.
fn start_navigator(s: &mut Session) -> Result<(), String> {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let out = s.command("STRTCPSVR SERVER(*HTTP) HTTPSVR(NAVIGATOR)", CMD)?;
        if out.contains("TCP1A07") || (out.contains("TCP1A08") && Instant::now() > end) {
            return Ok(());
        }
        if !out.contains("TCP1A08") {
            return Err(format!("STRTCPSVR NAVIGATOR:\n{out}"));
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// `ENDTCPSVR` of Navigator.
fn end_navigator(s: &mut Session) -> Result<(), String> {
    let ended = s.command("ENDTCPSVR SERVER(*HTTP) HTTPSVR(NAVIGATOR)", CMD)?;
    if ended.contains("TCP1A0A") {
        Ok(())
    } else {
        Err(format!("ENDTCPSVR NAVIGATOR:\n{ended}"))
    }
}

/// Sign `user` on: the session.
fn sign_on(port: u16, user: &str, password: &str) -> Result<String, String> {
    let form = format!("user={user}&password={}", enc(password));
    let ok = nav(port, "POST", "/signon", None, Some(&form))?;
    session_cookie(&ok).ok_or_else(|| format!("signing on as {user}:\n{}", ok.brief()))
}

/// The page, 200 with `needles`.
fn page(port: u16, sid: &str, path: &str, needles: &[&str]) -> Result<Reply, String> {
    let r = nav(port, "GET", path, Some(sid), None)?;
    want(&r, 200, needles, path)?;
    Ok(r)
}

/// POST `fields` to `path` with the page's form field.
fn post(port: u16, sid: &str, path: &str, fields: &str) -> Result<Reply, String> {
    let home = page(port, sid, HOME, &[])?;
    let token =
        csrf_in(&home.body).ok_or_else(|| format!("no form field on {HOME}:\n{}", home.brief()))?;
    nav(
        port,
        "POST",
        path,
        Some(sid),
        Some(&format!("csrf={}&{fields}", enc(&token))),
    )
}

/// Start a `kind` run: its number, from the redirect to its page.
fn start(port: u16, sid: &str, kind: &str, fields: &str) -> Result<u32, String> {
    let r = post(port, sid, &format!("{HOME}/run/{kind}"), fields)?;
    let at = r
        .header("Location")
        .filter(|_| r.status == 303)
        .and_then(|l| l.rsplit_once("/run/"))
        .and_then(|(_, n)| n.parse().ok());
    at.ok_or_else(|| format!("starting {kind} ({fields}):\n{}", r.brief()))
}

/// Run `id`'s page once it has ended (it stops reloading), within `wait`.
fn ended(port: u16, sid: &str, id: u32, wait: Duration) -> Result<String, String> {
    let end = Instant::now() + wait;
    loop {
        let r = page(port, sid, &format!("{HOME}/run/{id}"), &[])?;
        if !r.body.contains("reloads every") {
            return Ok(r.body);
        }
        if Instant::now() > end {
            return Err(format!(
                "run {id} still running after {wait:?}:\n{}",
                r.brief()
            ));
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// A run to its end, which holds every one of `needles`.
fn run(port: u16, sid: &str, kind: &str, fields: &str, needles: &[&str]) -> Result<String, String> {
    let id = start(port, sid, kind, fields)?;
    let body = ended(port, sid, id, Duration::from_secs(90))?;
    match needles.iter().find(|n| !body.contains(*n)) {
        None => Ok(body),
        Some(n) => Err(format!("{kind} run {id} ({fields}): no {n} in:\n{body}")),
    }
}

/// The first line the trace form offers (the neighbour filter's comes
/// before it, with `*ALL`).
fn first_line(body: &str) -> Option<String> {
    let trace = body.find("<h2>Communications trace</h2>")?;
    let at = body[trace..].find("<select name=\"line\"")? + trace;
    let rest = &body[at..];
    let end = rest.find("</select>")?;
    let opt = rest[..end].find("<option")?;
    let open = rest[opt..end].find('>')? + opt + 1;
    let close = rest[open..end].find('<')? + open;
    let line = rest[open..close].trim();
    (!line.is_empty()).then(|| line.to_string())
}

/// A ping that would run long, cancelled; the listener on 2002 with the
/// page's own job, the gateway among the neighbours.
fn cancel_and_lists(port: u16, sid: &str) -> Result<(), String> {
    // Cancel: twenty requests nothing answers, ten seconds each.
    let id = start(
        port,
        sid,
        "ping",
        &format!("host={SILENT}&family=*IP4&packets=20&length=64&wait=10&run=Run"),
    )?;
    let going = page(
        port,
        sid,
        &format!("{HOME}/run/{id}"),
        &["Running", "Cancel"],
    )?;
    if going.header("Refresh").is_none() && !going.body.contains("http-equiv=\"refresh\"") {
        return Err(format!(
            "the running page does not reload:\n{}",
            going.brief()
        ));
    }
    let c = post(
        port,
        sid,
        &format!("{HOME}/run/{id}/cancel"),
        "cancel=Cancel",
    )?;
    want(&c, 303, &[], "Cancel")?;
    let cancelled = ended(port, sid, id, Duration::from_secs(30))?;
    if !cancelled.contains("Cancelled") {
        return Err(format!("run {id} after Cancel:\n{cancelled}"));
    }
    // The lists: the page's own listener and job, the gateway.
    page(
        port,
        sid,
        &format!("{HOME}?port=2002&state=Listening"),
        &["2002", "/QTMHHTTP/NAVIGATOR"],
    )?;
    let nbr = page(
        port,
        sid,
        &format!("{HOME}?line=*ALL"),
        &["Neighbour table"],
    )?;
    let after = nbr.body.find("Neighbour table").unwrap_or(0);
    if !nbr.body[after..].contains(GATEWAY) {
        return Err(format!(
            "no {GATEWAY} in the neighbour table:\n{}",
            nbr.brief()
        ));
    }
    Ok(())
}

impl Suite {
    /// Step 229: each diagnostic from its form, cancel, the lists.
    pub(crate) fn nav_diagnostics(&self, s: &mut Session) -> Result<String, String> {
        secofr_password(s)?;
        start_navigator(s)?;
        let r = self.nav_diagnostics_body(s);
        end_navigator(s)?;
        r
    }

    fn nav_diagnostics_body(&self, s: &mut Session) -> Result<String, String> {
        let port = forward_port(self, GUEST, 2002)?;
        let sid = sign_on(port, "QSECOFR", SECOFR_PASSWORD)?;
        page(
            port,
            &sid,
            HOME,
            &[
                "<h1>Diagnostics</h1>",
                "Trace route",
                "DNS lookup",
                "Connection test",
                "Connections and listeners",
                "Neighbour table",
                "Communications trace",
            ],
        )?;
        run(
            port,
            &sid,
            "ping",
            &format!("host={GATEWAY}&family=*CALC&packets=2&length=256&wait=2&local=&run=Run"),
            &["Completed", GATEWAY, "TCP3210"],
        )?;
        run(
            port,
            &sid,
            "route",
            &format!(
                "host={GATEWAY}&family=*CALC&probe=*ICMP&hops=2&probes=1&wait=2&lookup=*NO&run=Run"
            ),
            &["Completed", GATEWAY],
        )?;
        // The lookup: CHGTCPDMN to the DNS fixture (steps 221-223's), a
        // name and an address's name.
        let (dns, _) = crate::dnsstep::fixture()?;
        s.command(
            &format!(
                "CHGTCPDMN DMNNAME('example.test') DMNSCHLIST('example.test') INTNETADR('{GATEWAY}') PORT({dns}) PROTOCOL(*UDP)"
            ),
            CMD,
        )?;
        run(
            port,
            &sid,
            "lookup",
            "name=www.example.test&type=A&server=&run=Run",
            &["Completed", "ANSWER SECTION", "192.0.2.10"],
        )?;
        run(
            port,
            &sid,
            "lookup",
            "name=192.0.2.10&type=PTR&server=&run=Run",
            &["Completed", "www.example.test."],
        )?;
        run(
            port,
            &sid,
            "connect",
            "host=127.0.0.1&port=2002&timeout=5&run=Run",
            &["Completed", "Connected in"],
        )?;
        run(
            port,
            &sid,
            "connect",
            "host=127.0.0.1&port=2005&timeout=10&tls=on&run=Run",
            &["Completed", "TLS protocol", "Certificate subject"],
        )?;
        // A value out of range: the form again with the message.
        let bad = post(
            port,
            &sid,
            &format!("{HOME}/run/ping"),
            &format!("host={GATEWAY}&family=*CALC&packets=99&length=256&wait=1&run=Run"),
        )?;
        want(
            &bad,
            200,
            &["CPD00", "value=\"99\""],
            "a ping of 99 packets",
        )?;
        cancel_and_lists(port, &sid)?;
        let _ = nav(port, "GET", "/signoff", Some(&sid), None);
        Ok(format!(
            "ping and trace route of {GATEWAY}, lookups of a name and an address through the DNS fixture, connection tests to 2002 and over TLS to 2005, 99 packets refused, a ping of {SILENT} cancelled, the 2002 listener with NAVIGATOR, {GATEWAY} among the neighbours"
        ))
    }

    /// Step 230: the communications trace, the authority refusal, QAP.
    pub(crate) fn nav_diag_trace(&self, s: &mut Session) -> Result<String, String> {
        secofr_password(s)?;
        let made = s.command(
            &format!(
                "CRTUSRPRF USRPRF({USER}) PASSWORD('{PASSWORD}') PWDEXP(*NO) TEXT('Step 230')"
            ),
            CMD,
        )?;
        if !made.contains("created") && !made.contains("CPF2214") {
            return Err(format!("CRTUSRPRF {USER}:\n{made}"));
        }
        start_navigator(s)?;
        let r = self.nav_diag_trace_body(s);
        end_navigator(s)?;
        let nav = r?;
        let qap = self.qap_netdiag(s)?;
        Ok(format!("{nav}; {qap}"))
    }

    fn nav_diag_trace_body(&self, s: &mut Session) -> Result<String, String> {
        let port = forward_port(self, GUEST, 2002)?;
        let sid = sign_on(port, "QSECOFR", SECOFR_PASSWORD)?;
        let home = page(port, &sid, HOME, &["value=\"Start\""])?;
        let line = first_line(&home.body)
            .ok_or_else(|| format!("no line on the trace form:\n{}", home.brief()))?;
        let _ = s.command(&format!("ENDCMNTRC CFGOBJ({line}) CFGTYPE(*LIN)"), CMD);
        let _ = s.command(&format!("DLTCMNTRC CFGOBJ({line}) CFGTYPE(*LIN)"), CMD);
        let r = post(
            port,
            &sid,
            &format!("{HOME}/trace"),
            &format!("line={line}&size=1M&full=*WRAP&start=Start"),
        )?;
        want(&r, 303, &[], "Start trace")?;
        let traced = page(port, &sid, HOME, &[])?;
        let at = traced.body.find("Communications trace").unwrap_or(0);
        if !traced.body[at..].contains(&line) {
            return Err(format!("no trace of {line} listed:\n{}", traced.brief()));
        }
        let chk = s.command(&format!("CHKCMNTRC CFGOBJ({line}) CFGTYPE(*LIN)"), CMD)?;
        if !chk.contains(&line) {
            return Err(format!("CHKCMNTRC after Start:\n{chk}"));
        }
        // Some traffic, then the download.
        let _ = s.command(&format!("PING RMTSYS('{GATEWAY}') NBRPKT(2)"), CMD);
        let end = post(
            port,
            &sid,
            &format!("{HOME}/trace"),
            &format!("line={line}&end=End"),
        )?;
        want(&end, 303, &[], "End trace")?;
        let d = nav(
            port,
            "GET",
            &format!("{HOME}/trace/{line}/dump"),
            Some(&sid),
            None,
        )?;
        if d.status != 200
            || !d
                .header("Content-Disposition")
                .is_some_and(|h| h.contains(".pcap"))
            || d.body.len() <= 24
        {
            return Err(format!("the download:\n{}", d.brief()));
        }
        let dump = format!("{} bytes of pcap", d.body.len());
        let del = post(
            port,
            &sid,
            &format!("{HOME}/trace"),
            &format!("line={line}&delete=Delete"),
        )?;
        want(&del, 303, &[], "Delete trace")?;
        let _ = nav(port, "GET", "/signoff", Some(&sid), None);
        // Without *SERVICE.
        let sid = sign_on(port, USER, PASSWORD)?;
        let home = page(port, &sid, HOME, &["needs *SERVICE"])?;
        if home.body.contains("value=\"Start\"") {
            return Err(format!("{USER} gets the trace form:\n{}", home.brief()));
        }
        let no = post(
            port,
            &sid,
            &format!("{HOME}/trace"),
            &format!("line={line}&size=1M&full=*WRAP&start=Start"),
        )?;
        want(&no, 403, &["*SERVICE"], "Start trace without *SERVICE")?;
        let no = nav(
            port,
            "GET",
            &format!("{HOME}/trace/{line}/dump"),
            Some(&sid),
            None,
        )?;
        want(&no, 403, &["*SERVICE"], "the download without *SERVICE")?;
        run(
            port,
            &sid,
            "ping",
            "host=127.0.0.1&family=*CALC&packets=1&length=64&wait=2&run=Run",
            &["Completed", &format!("run as {USER}")],
        )?;
        let _ = nav(port, "GET", "/signoff", Some(&sid), None);
        Ok(format!(
            "the trace of {line} started, listed, ended ({dump}) and deleted; {USER} without *SERVICE refused Start and the download, its ping run as itself"
        ))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_first_line_offered() {
        let b = "<select name=\"line\"><option>*ALL</option></select><h2>Communications trace</h2><select name=\"line\"><option>ETHLIN01</option></select>";
        assert_eq!(super::first_line(b).as_deref(), Some("ETHLIN01"));
        assert_eq!(
            super::first_line("<h2>Communications trace</h2><select name=\"line\"></select>"),
            None
        );
    }
}
