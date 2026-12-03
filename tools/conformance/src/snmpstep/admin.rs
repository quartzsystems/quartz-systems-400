// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Step 216: Navigator's SNMP pages against the running agent
//! (`NAVIGATOR` started, `QSECOFR` signed on over 2002): the status with
//! the jobs and the engine, the attributes, communities, users, VACM
//! rules, trap managers and the local trap manager; a community added
//! through the form and answering from the host. Then QAP's `Snmp`
//! (`qap/snmp.rs`).

use std::time::{Duration, Instant};

use snmp::msg::Version;

use super::{CMD, CONTACT, INFORM_USER, SYS_DESCR, WRITE_COM, community, get};
use crate::httpadm::{enc, secofr_password, session_cookie, want};
use crate::navstep::{csrf_in, nav};
use crate::phase5::SECOFR_PASSWORD;
use crate::qemu::session::Session;
use crate::steps::Suite;
use crate::tcp::{GUEST, forward_port};

/// The community the step adds through Navigator.
const NAV_COM: &str = "navstep216";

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

/// A page, 200 with `needles`.
fn page(port: u16, sid: &str, path: &str, needles: &[&str]) -> Result<String, String> {
    let r = nav(port, "GET", path, Some(sid), None)?;
    want(&r, 200, needles, path)?;
    Ok(r.body)
}

impl Suite {
    /// Step 216: Navigator's and QAP's SNMP pages.
    pub(crate) fn snmp_admin_pages(&self, s: &mut Session) -> Result<String, String> {
        let r = self.snmp_admin_body(s);
        self.snmp_checked(s, "216", r)
    }

    fn snmp_admin_body(&self, s: &mut Session) -> Result<String, String> {
        let agent = self.snmp_ensure(s)?;
        secofr_password(s)?;
        start_navigator(s)?;
        let port = forward_port(self, GUEST, 2002)?;
        let form = format!("user=QSECOFR&password={}", enc(SECOFR_PASSWORD));
        let ok = nav(port, "POST", "/signon", None, Some(&form))?;
        let sid = session_cookie(&ok).ok_or_else(|| format!("signing on:\n{}", ok.brief()))?;
        let pages: [(&str, Vec<&str>); 7] = [
            ("/snmp", vec!["QTMSNMP", "QSNMPSA", "Engine ID"]),
            ("/snmp/attrs", vec!["SNMP attributes", CONTACT]),
            ("/snmp/com", vec!["SNMP communities", WRITE_COM, "public"]),
            ("/snmp/usr", vec!["SNMPv3 users", INFORM_USER]),
            ("/snmp/vacm", vec!["SNMP VACM rules"]),
            ("/snmp/trap", vec!["SNMP trap managers", "10.0.2.2"]),
            ("/snmp/trap/local", vec!["Local trap manager"]),
        ];
        for (path, needles) in &pages {
            page(port, &sid, path, needles)?;
        }
        // A community added through the form answers from the host.
        let _ = s.command(&format!("RMVCOMSNMP COM('{NAV_COM}')"), CMD);
        let add = "/snmp/com/add";
        let r = nav(port, "GET", add, Some(&sid), None)?;
        let token =
            csrf_in(&r.body).ok_or_else(|| format!("no form field on {add}:\n{}", r.brief()))?;
        let body = format!(
            "csrf={}&name={NAV_COM}&ascii=*YES&objacc=*READ&logset=*SNMPATR&logget=*SNMPATR&ok=OK",
            enc(&token)
        );
        let r = nav(port, "POST", add, Some(&sid), Some(&body))?;
        want(&r, 303, &[], &format!("POST {add}"))?;
        page(port, &sid, "/snmp/com", &[NAV_COM])?;
        std::thread::sleep(Duration::from_secs(2));
        let mut c = community(agent, Version::V2c, NAV_COM)?;
        let d = get(&mut c, SYS_DESCR).map_err(|e| format!("as {NAV_COM}: {e}"))?;
        let _ = s.command(&format!("RMVCOMSNMP COM('{NAV_COM}')"), CMD);
        let _ = nav(port, "GET", "/signoff", Some(&sid), None);
        let ended = s.command("ENDTCPSVR SERVER(*HTTP) HTTPSVR(NAVIGATOR)", CMD)?;
        if !ended.contains("TCP1A0A") {
            return Err(format!("ENDTCPSVR NAVIGATOR:\n{ended}"));
        }
        let qap = self.qap_snmp(s)?;
        Ok(format!(
            "Navigator: {} SNMP pages, community {NAV_COM} added through the form and answering ({}); {qap}",
            pages.len(),
            super::text(&d)
                .split_whitespace()
                .take(2)
                .collect::<Vec<_>>()
                .join(" ")
        ))
    }
}
