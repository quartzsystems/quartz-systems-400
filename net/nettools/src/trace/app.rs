// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The application trace (`TRCTCPAPP`): one trace per application,
//! fed by the servers themselves through one facility. A server asks
//! whether its application is traced ([`Registry::watch`]) when a
//! session starts, and while it is, sends each event: a command or
//! line received, a reply or line sent, or something that happened
//! (signed on, device assigned, session ended). The trace keeps the
//! records that pass its filters (`USER`, `RMTNETADR`, `LCLNETADR`) up
//! to `MAXSTG`, wrapping or stopping when full; `SET(*OFF)` ends it and
//! prints it with `TITLE`, `*END` discards it, `*CHK` reports it.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::net::{IpAddr, SocketAddr};

use super::msg;
use crate::cmntrc::report::civil;
use crate::msg::Msg;

/// `APP`, with the numbers the definition maps the values to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)] // one variant per special value, named as it
pub enum App {
    Ftp = 1,
    SmtpSvr = 2,
    SmtpClt = 3,
    Telnet = 4,
    Vtapi = 5,
    Central = 6,
    Dtaq = 7,
    RmtCmd = 8,
    Signon = 9,
    NetPrt = 10,
    SvrMap = 11,
    Ddm = 12,
    Vpn = 13,
    CertSrv = 14,
    L2tp = 15,
    Ppp = 16,
    Qos = 17,
    Ntp = 18,
    Http = 19,
    DirSrv = 20,
    Database = 21,
    PktRules = 22,
    Pop = 23,
    Msf = 24,
    SmtpApi = 25,
    Rexec = 26,
}

const NAMES: [(App, &str); 26] = [
    (App::Ftp, "*FTP"),
    (App::SmtpSvr, "*SMTPSVR"),
    (App::SmtpClt, "*SMTPCLT"),
    (App::Telnet, "*TELNET"),
    (App::Vtapi, "*VTAPI"),
    (App::Central, "*CENTRAL"),
    (App::Dtaq, "*DTAQ"),
    (App::RmtCmd, "*RMTCMD"),
    (App::Signon, "*SIGNON"),
    (App::NetPrt, "*NETPRT"),
    (App::SvrMap, "*SVRMAP"),
    (App::Ddm, "*DDM"),
    (App::Vpn, "*VPN"),
    (App::CertSrv, "*CERTSRV"),
    (App::L2tp, "*L2TP"),
    (App::Ppp, "*PPP"),
    (App::Qos, "*QOS"),
    (App::Ntp, "*NTP"),
    (App::Http, "*HTTP"),
    (App::DirSrv, "*DIRSRV"),
    (App::Database, "*DATABASE"),
    (App::PktRules, "*PKTRULES"),
    (App::Pop, "*POP"),
    (App::Msf, "*MSF"),
    (App::SmtpApi, "*SMTPAPI"),
    (App::Rexec, "*REXEC"),
];

/// The applications whose servers send their events through this
/// facility; the others are refused (`TCP45B0`).
pub const WIRED: &[App] = &[App::Ftp, App::Telnet, App::Ntp];

impl App {
    /// From the special value or its number.
    pub fn parse(s: &str) -> Option<Self> {
        let t = s.trim().to_ascii_uppercase();
        if let Ok(n) = t.parse::<u8>() {
            return Self::from_number(n);
        }
        NAMES.iter().find(|(_, n)| *n == t).map(|(a, _)| *a)
    }

    /// From its number.
    pub fn from_number(n: u8) -> Option<Self> {
        NAMES.iter().find(|(a, _)| *a as u8 == n).map(|(a, _)| *a)
    }

    /// The special value.
    pub fn name(self) -> &'static str {
        NAMES
            .iter()
            .find(|(a, _)| *a == self)
            .map_or("*N", |(_, n)| n)
    }

    /// The number the definition maps it to.
    pub fn number(self) -> u8 {
        self as u8
    }

    /// Whether this system traces it.
    pub fn wired(self) -> bool {
        WIRED.contains(&self)
    }

    /// The parameters that apply to it (the definition's `PMTCTL` by
    /// application), besides the ones every application has.
    pub fn takes(self, kwd: &str) -> bool {
        let n = self.number();
        match kwd {
            "USER" => matches!(n, 1 | 4),
            "MAILADR" => matches!(n, 2 | 3),
            "HOST" | "DNS" => n == 3,
            "RMTNETADR" => matches!(n, 1 | 2 | 4..=12 | 15 | 21),
            "LCLNETADR" | "TRCPNT" => matches!(n, 4..=12 | 21),
            "DEVD" | "DEVTYPE" => matches!(n, 4 | 5),
            "ARGLIST" => matches!(n, 13 | 16 | 17 | 20 | 22),
            "VPNSVR" => n == 13,
            "CERTTYPE" => n == 14,
            "PPPCNNPRF" | "TCPTRCDTA" => n == 16,
            "QOSTRCTYPE" => n == 17,
            "HTTPSVR" | "TRCLVL" => matches!(n, 19 | 25 | 26),
            "INSTANCE" => n == 20,
            "PKTTRCPNT" => n == 22,
            "JOB" => matches!(n, 4 | 25 | 26),
            "CFGOBJ" | "CFGTYPE" => n != 16,
            _ => true,
        }
    }

    /// `MAXSTG(*APP)`: the storage an application's trace takes when
    /// none is given, in megabytes.
    pub fn default_maxstg(self) -> u32 {
        match self {
            App::Telnet | App::Ntp => 1,
            _ => 4,
        }
    }
}

/// A network address filter: an address, a mask as a prefix length,
/// and a port (`None` is `*ANY`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetAdr {
    /// The address.
    pub addr: IpAddr,
    /// The prefix length (`*HOST` is the full length).
    pub prefix: u8,
    /// The port.
    pub port: Option<u16>,
}

impl NetAdr {
    /// From the element values: the address, the mask or prefix length
    /// (`*HOST` or blank: the address alone), the port (`*ANY`, `0` or
    /// blank: any).
    pub fn parse(addr: &str, mask: &str, port: &str) -> Result<Self, Msg> {
        let a = addr.trim().trim_matches('\'').trim();
        let addr: IpAddr = a.parse().map_err(|_| msg::app_bad_address(a))?;
        let full = if addr.is_ipv4() { 32 } else { 128 };
        let m = mask.trim().trim_matches('\'').trim();
        let prefix = if m.is_empty() || m.eq_ignore_ascii_case("*HOST") {
            full
        } else if let Ok(n) = m.parse::<u8>() {
            if n > full {
                return Err(msg::app_bad_address(m));
            }
            n
        } else {
            match m.parse::<IpAddr>() {
                Ok(IpAddr::V4(v)) if addr.is_ipv4() => {
                    let bits = u32::from(v);
                    let n = bits.leading_ones();
                    if bits.checked_shl(n).unwrap_or(0) != 0 {
                        return Err(msg::app_bad_address(m));
                    }
                    u8::try_from(n).unwrap_or(32)
                }
                _ => return Err(msg::app_bad_address(m)),
            }
        };
        let p = port.trim();
        let port = match p.to_ascii_uppercase().as_str() {
            "" | "*ANY" | "0" => None,
            t => Some(
                t.parse::<u16>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| msg::not_allowed("RMTNETADR", t))?,
            ),
        };
        Ok(Self { addr, prefix, port })
    }

    /// Whether `at` is within.
    pub fn holds(&self, at: SocketAddr) -> bool {
        if self.port.is_some_and(|p| p != at.port()) {
            return false;
        }
        let ip = match at.ip() {
            IpAddr::V6(v) => v.to_ipv4_mapped().map_or(IpAddr::V6(v), IpAddr::V4),
            v4 @ IpAddr::V4(_) => v4,
        };
        match (self.addr, ip) {
            (IpAddr::V4(a), IpAddr::V4(b)) => {
                let m = u32::MAX
                    .checked_shl(32 - u32::from(self.prefix))
                    .unwrap_or(0);
                u32::from(a) & m == u32::from(b) & m
            }
            (IpAddr::V6(a), IpAddr::V6(b)) => {
                let m = u128::MAX
                    .checked_shl(128 - u32::from(self.prefix))
                    .unwrap_or(0);
                u128::from(a) & m == u128::from(b) & m
            }
            _ => false,
        }
    }
}

/// What a trace keeps: the filters a server applies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Watch {
    /// `USER`: the sessions of this profile only.
    pub user: Option<String>,
    /// `RMTNETADR`.
    pub remote: Option<NetAdr>,
    /// `LCLNETADR`.
    pub local: Option<NetAdr>,
}

impl Watch {
    /// Whether a record of a session is kept: by its user (a blank
    /// user, before sign-on, is kept only without `USER`) and its
    /// addresses (unknown addresses fail an address filter).
    pub fn keeps(&self, user: &str, remote: Option<SocketAddr>, local: Option<SocketAddr>) -> bool {
        if let Some(u) = &self.user
            && !user.trim().eq_ignore_ascii_case(u)
        {
            return false;
        }
        if let Some(r) = &self.remote
            && !remote.is_some_and(|a| r.holds(a))
        {
            return false;
        }
        if let Some(l) = &self.local
            && !local.is_some_and(|a| l.holds(a))
        {
            return false;
        }
        true
    }
}

/// Which way a record goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// Received from the peer.
    In,
    /// Sent to the peer.
    Out,
    /// Something the server did.
    Event,
}

impl Dir {
    /// From its code (`I`, `O`, `E`).
    pub fn from_code(c: u8) -> Self {
        match c {
            b'I' => Dir::In,
            b'O' => Dir::Out,
            _ => Dir::Event,
        }
    }

    /// Its code.
    pub fn code(self) -> u8 {
        match self {
            Dir::In => b'I',
            Dir::Out => b'O',
            Dir::Event => b'E',
        }
    }

    fn mark(self) -> &'static str {
        match self {
            Dir::In => "<",
            Dir::Out => ">",
            Dir::Event => "*",
        }
    }
}

/// One event a server sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rec {
    /// Microseconds since the epoch.
    pub time: u64,
    /// The job (`number/user/name`).
    pub job: String,
    /// The session's user, blank before sign-on.
    pub user: String,
    /// The peer.
    pub remote: Option<SocketAddr>,
    /// This system's end.
    pub local: Option<SocketAddr>,
    /// Which way.
    pub dir: Dir,
    /// The line, command or event.
    pub text: String,
}

impl Rec {
    fn size(&self) -> u64 {
        64 + (self.job.len() + self.user.len() + self.text.len()) as u64
    }
}

/// One application's trace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trace {
    /// The application.
    pub app: App,
    /// Its filters.
    pub watch: Watch,
    /// `MAXSTG` in bytes.
    pub maxstg: u64,
    /// `TRCFULL(*WRAP)`.
    pub wrap: bool,
    /// Who started it.
    pub by: String,
    /// Started, microseconds since the epoch.
    pub started: u64,
    /// Ended, or stopped when full.
    pub ended: Option<u64>,
    /// Full with `*STOPTRC`.
    pub stopped: bool,
    /// The records, oldest first.
    pub records: VecDeque<Rec>,
    /// Storage taken.
    pub used: u64,
    /// Records numbered so far.
    pub numbered: u64,
}

impl Trace {
    /// A new trace.
    pub fn new(app: App, watch: Watch, maxstg_mb: u32, wrap: bool, by: &str, now: u64) -> Self {
        Self {
            app,
            watch,
            maxstg: u64::from(maxstg_mb) * 1024 * 1024,
            wrap,
            by: by.to_string(),
            started: now,
            ended: None,
            stopped: false,
            records: VecDeque::new(),
            used: 0,
            numbered: 0,
        }
    }

    /// Add a record; `false` once the trace no longer collects.
    pub fn push(&mut self, r: Rec) -> bool {
        if self.stopped {
            return false;
        }
        if !self.watch.keeps(&r.user, r.remote, r.local) {
            return true;
        }
        let need = r.size();
        while self.used + need > self.maxstg {
            if !self.wrap || self.records.is_empty() {
                self.stopped = true;
                self.ended = Some(r.time);
                return false;
            }
            if let Some(old) = self.records.pop_front() {
                self.used -= old.size();
            }
        }
        self.used += need;
        self.numbered += 1;
        self.records.push_back(r);
        true
    }
}

/// The system's application traces.
#[derive(Debug, Default)]
pub struct Registry {
    traces: Vec<Trace>,
}

impl Registry {
    /// `SET(*ON)`.
    pub fn on(&mut self, t: Trace) -> Result<Msg, Msg> {
        if self.traces.iter().any(|x| x.app == t.app) {
            return Err(msg::app_already(t.app.name()));
        }
        let m = msg::app_started(t.app.name());
        self.traces.push(t);
        Ok(m)
    }

    /// `SET(*OFF)` and `SET(*END)`: the trace taken out, ended at `now`
    /// unless it stopped before.
    pub fn take(&mut self, app: App, now: u64) -> Result<Trace, Msg> {
        let i = self
            .traces
            .iter()
            .position(|t| t.app == app)
            .ok_or_else(|| msg::app_none(app.name()))?;
        let mut t = self.traces.remove(i);
        if t.ended.is_none() {
            t.ended = Some(now);
        }
        Ok(t)
    }

    /// `SET(*CHK)`.
    pub fn check(&self, app: App) -> Msg {
        match self.traces.iter().find(|t| t.app == app) {
            Some(t) => msg::app_active(app.name(), t.records.len()),
            None => msg::app_inactive(app.name()),
        }
    }

    /// What a server of `app` should send, when its application is
    /// traced and collecting.
    pub fn watch(&self, app: App) -> Option<Watch> {
        self.traces
            .iter()
            .find(|t| t.app == app && !t.stopped)
            .map(|t| t.watch.clone())
    }

    /// Records a server sent; `false` when `app` is no longer traced.
    pub fn emit(&mut self, app: App, recs: Vec<Rec>) -> bool {
        let Some(t) = self.traces.iter_mut().find(|t| t.app == app) else {
            return false;
        };
        let mut on = !t.stopped;
        for r in recs {
            on = t.push(r);
        }
        on
    }
}

fn label(text: &str, value: &str) -> String {
    let mut l = format!(" {text} ");
    l.truncate(30);
    while l.len() < 30 {
        l.push(if l.len() % 2 == 0 { '.' } else { ' ' });
    }
    format!("{l}:   {value}")
}

fn addr(a: Option<&NetAdr>) -> String {
    a.map_or_else(
        || "*ALL".into(),
        |n| {
            let mut s = format!("{}/{}", n.addr, n.prefix);
            if let Some(p) = n.port {
                let _ = write!(s, " port {p}");
            }
            s
        },
    )
}

/// The listing's title: `TITLE`, or for `*DFT` (or blank) one naming
/// the application.
pub fn title(app: App, given: &str) -> String {
    let g = given.trim();
    if g.is_empty() || g.eq_ignore_ascii_case("*DFT") {
        format!("Trace of TCP/IP application {}", app.name())
    } else {
        g.to_string()
    }
}

/// The `SET(*OFF)` listing (132 columns): the title, the trace's
/// attributes, then a line per record with its time, direction, job,
/// user and peer, and the text (long text continues on its own lines).
/// Times in `offset` seconds from UTC.
pub fn listing(t: &Trace, title: &str, offset: i64) -> Vec<String> {
    let mut out = Vec::new();
    let (sd, st) = civil(t.started, offset);
    let (ed, et) = t
        .ended
        .map_or((String::new(), String::new()), |e| civil(e, offset));
    out.push(format!(" {title}"));
    out.push(String::new());
    out.push(label("Application", t.app.name()));
    out.push(label("Started", &format!("{sd}  {st}")));
    out.push(label("Ended", &format!("{ed}  {et}")));
    out.push(label("Started by", &t.by));
    out.push(label("User", t.watch.user.as_deref().unwrap_or("*ALL")));
    out.push(label(
        "Remote network address",
        &addr(t.watch.remote.as_ref()),
    ));
    out.push(label(
        "Local network address",
        &addr(t.watch.local.as_ref()),
    ));
    out.push(label("Maximum storage (bytes)", &t.maxstg.to_string()));
    out.push(label(
        "Trace full",
        if t.wrap { "*WRAP" } else { "*STOPTRC" },
    ));
    out.push(label("Records kept", &t.records.len().to_string()));
    out.push(label("Records numbered", &t.numbered.to_string()));
    out.push(String::new());
    out.push(format!(
        "{:>7}  {:<15}  {:1}  {:<28}  {:<10}  {:<40}",
        "Record", "Time", "", "Job", "User", "Remote address"
    ));
    let first = t.numbered - t.records.len() as u64 + 1;
    for (i, r) in t.records.iter().enumerate() {
        let (_, time) = civil(r.time, offset);
        out.push(
            format!(
                "{:>7}  {time:<15}  {}  {:<28}  {:<10}  {}",
                first + i as u64,
                r.dir.mark(),
                r.job,
                r.user,
                r.remote.map(|a| a.to_string()).unwrap_or_default()
            )
            .trim_end()
            .to_string(),
        );
        let text: String = r
            .text
            .chars()
            .map(|c| if c.is_control() { '.' } else { c })
            .collect();
        let chars: Vec<char> = text.chars().collect();
        for chunk in chars.chunks(100) {
            out.push(format!("{:9}{}", "", chunk.iter().collect::<String>()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(user: &str, remote: &str, dir: Dir, text: &str) -> Rec {
        Rec {
            time: 1_700_000_000_000_000,
            job: "000101/QTCP/QTFTP00001".into(),
            user: user.into(),
            remote: remote.parse().ok(),
            local: "10.0.0.1:21".parse().ok(),
            dir,
            text: text.into(),
        }
    }

    #[test]
    fn values_and_numbers() {
        assert_eq!(App::parse("*ftp"), Some(App::Ftp));
        assert_eq!(App::parse("26"), Some(App::Rexec));
        assert_eq!(App::Database.name(), "*DATABASE");
        assert_eq!(App::parse("*NONE"), None);
        assert!(App::Ftp.wired() && !App::Vpn.wired());
        assert!(App::Ftp.takes("USER") && !App::Ntp.takes("USER"));
        assert!(App::Ddm.takes("RMTNETADR") && !App::Http.takes("RMTNETADR"));
        assert!(App::Ppp.takes("ARGLIST") && !App::Ppp.takes("CFGOBJ"));
    }

    #[test]
    fn addresses_with_masks() {
        let n = NetAdr::parse("10.1.0.0", "255.255.0.0", "*ANY").unwrap();
        assert_eq!(n.prefix, 16);
        assert!(n.holds("10.1.2.3:5".parse().unwrap()));
        assert!(n.holds("[::ffff:10.1.2.3]:5".parse().unwrap()));
        assert!(!n.holds("10.2.0.1:5".parse().unwrap()));
        let n = NetAdr::parse("'10.1.2.3'", "*HOST", "21").unwrap();
        assert!(n.holds("10.1.2.3:21".parse().unwrap()));
        assert!(!n.holds("10.1.2.3:22".parse().unwrap()));
        let n = NetAdr::parse("fe80::", "64", "").unwrap();
        assert!(n.holds("[fe80::1]:9".parse().unwrap()));
        assert_eq!(NetAdr::parse("x", "", "").unwrap_err().id, "TCP4582");
        assert_eq!(
            NetAdr::parse("10.0.0.0", "255.0.255.0", "").unwrap_err().id,
            "TCP4582"
        );
        assert_eq!(
            NetAdr::parse("10.0.0.0", "33", "").unwrap_err().id,
            "TCP4582"
        );
    }

    #[test]
    fn a_trace_keeps_what_its_filters_pass() {
        let mut r = Registry::default();
        let w = Watch {
            user: Some("BOB".into()),
            remote: Some(NetAdr::parse("10.0.0.2", "", "").unwrap()),
            local: None,
        };
        assert_eq!(
            r.on(Trace::new(App::Ftp, w.clone(), 1, true, "QSECOFR", 0))
                .unwrap()
                .id,
            "TCP45B2"
        );
        assert_eq!(
            r.on(Trace::new(App::Ftp, w.clone(), 1, true, "QSECOFR", 0))
                .unwrap_err()
                .id,
            "TCP4580"
        );
        assert_eq!(r.watch(App::Ftp), Some(w));
        assert_eq!(r.watch(App::Telnet), None);
        assert!(r.emit(
            App::Ftp,
            vec![
                rec("BOB", "10.0.0.2:4000", Dir::In, "USER bob"),
                rec("ANN", "10.0.0.2:4000", Dir::In, "USER ann"),
                rec("BOB", "10.0.0.3:4000", Dir::In, "USER bob"),
                rec("", "10.0.0.2:4000", Dir::Out, "220 hello"),
            ]
        ));
        assert!(!r.emit(App::Telnet, vec![]));
        assert_eq!(r.check(App::Ftp).id, "TCP45B5");
        let t = r.take(App::Ftp, 99).unwrap();
        assert_eq!(t.records.len(), 1);
        assert_eq!(t.ended, Some(99));
        assert_eq!(r.check(App::Ftp).id, "TCP45B6");
        assert_eq!(r.take(App::Ftp, 1).unwrap_err().id, "TCP4581");
        let l = listing(&t, "FTP test", 0);
        assert_eq!(l[0], " FTP test");
        assert!(l.iter().any(|x| x.contains("*FTP")));
        assert!(l.last().unwrap().ends_with("USER bob"));
    }

    #[test]
    fn full_traces_wrap_or_stop() {
        let mut t = Trace::new(App::Ftp, Watch::default(), 1, false, "X", 0);
        t.maxstg = 300;
        let mut n = 0;
        while t.push(rec("", "10.0.0.2:1", Dir::In, "NOOP")) {
            n += 1;
        }
        assert_eq!(n, 3);
        assert!(t.stopped);
        let mut t = Trace::new(App::Ftp, Watch::default(), 1, true, "X", 0);
        t.maxstg = 300;
        for _ in 0..10 {
            assert!(t.push(rec("", "10.0.0.2:1", Dir::In, "NOOP")));
        }
        assert_eq!(t.records.len(), 3);
        assert_eq!(t.numbered, 10);
    }
}
