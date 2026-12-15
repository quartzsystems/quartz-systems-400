// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! What the diagnostics take and give: the four tools a run is made of
//! (ping, trace route, a DNS lookup, a connection test), what a run has
//! produced so far, the connections and neighbours the system lists,
//! the communications traces, and a refusal.

use std::fmt::Write as _;

/// The address version asked for (`ADRVERFMT`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Family {
    /// Either, as the name resolves (`*CALC`).
    #[default]
    Any,
    /// IPv4 (`*IP4`).
    V4,
    /// IPv6 (`*IP6`).
    V6,
}

impl Family {
    /// The command's special value.
    pub fn special(self) -> &'static str {
        match self {
            Family::Any => "*CALC",
            Family::V4 => "*IP4",
            Family::V6 => "*IP6",
        }
    }

    /// `Some(true)` for IPv6, `Some(false)` for IPv4.
    pub fn v6(self) -> Option<bool> {
        match self {
            Family::Any => None,
            Family::V4 => Some(false),
            Family::V6 => Some(true),
        }
    }
}

/// A ping (`PING`): echo requests one after the other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ping {
    /// The remote system: a name or an address (`RMTSYS`).
    pub host: String,
    /// `ADRVERFMT`.
    pub family: Family,
    /// `NBRPKT`.
    pub packets: u32,
    /// `PKTLEN`, data bytes.
    pub length: u32,
    /// `WAITTIME`, seconds.
    pub wait: u32,
    /// `LCLINTNETA`: an address of this system, empty for `*ANY`.
    pub local: String,
}

impl Default for Ping {
    fn default() -> Self {
        Self {
            host: String::new(),
            family: Family::Any,
            packets: 5,
            length: 256,
            wait: 1,
            local: String::new(),
        }
    }
}

/// The probe protocol of a trace route (`PROBEPCL`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Probe {
    /// ICMP echo requests.
    #[default]
    Icmp,
    /// UDP datagrams to an unused port.
    Udp,
}

impl Probe {
    /// The command's special value.
    pub fn special(self) -> &'static str {
        match self {
            Probe::Icmp => "*ICMP",
            Probe::Udp => "*UDP",
        }
    }
}

/// A trace route (`TRACEROUTE`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// The remote system (`RMTSYS`).
    pub host: String,
    /// `ADRVERFMT`.
    pub family: Family,
    /// `PROBEPCL`.
    pub probe: Probe,
    /// `RANGE`'s last hop.
    pub max_hops: u8,
    /// `PROBES` per hop.
    pub probes: u8,
    /// `WAITTIME`, seconds a probe waits.
    pub wait: u32,
    /// `NAMELOOKUP`.
    pub lookup: bool,
}

impl Default for Route {
    fn default() -> Self {
        Self {
            host: String::new(),
            family: Family::Any,
            probe: Probe::Icmp,
            max_hops: 30,
            probes: 3,
            wait: 3,
            lookup: true,
        }
    }
}

/// A DNS lookup (`DIG`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lookup {
    /// A name, or an address for a reverse lookup.
    pub name: String,
    /// The record type (`A`, `AAAA`, `MX`, ...; `PTR` for an address).
    pub rtype: String,
    /// The name server's address; empty for the configured ones.
    pub server: String,
    /// Ask over TCP.
    pub tcp: bool,
}

impl Default for Lookup {
    fn default() -> Self {
        Self {
            name: String::new(),
            rtype: "A".into(),
            server: String::new(),
            tcp: false,
        }
    }
}

/// A connection test: a TCP connection to a port and, when asked, a TLS
/// handshake over it (a QS/400 addition; no CL command does it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connect {
    /// The remote system.
    pub host: String,
    /// The port.
    pub port: u16,
    /// Seconds the connection may take.
    pub timeout: u32,
    /// Shake hands with TLS once connected.
    pub tls: bool,
}

impl Default for Connect {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: 443,
            timeout: 10,
            tls: false,
        }
    }
}

/// One run's tool and what it was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tool {
    /// `PING`.
    Ping(Ping),
    /// `TRACEROUTE`.
    Route(Route),
    /// `DIG`.
    Lookup(Lookup),
    /// The connection test.
    Connect(Connect),
}

/// A tool's kind, as the page and the protocol name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Ping.
    Ping,
    /// Trace route.
    Route,
    /// DNS lookup.
    Lookup,
    /// Connection test.
    Connect,
}

impl Kind {
    /// Every kind, in the page's order.
    pub const ALL: [Kind; 4] = [Kind::Ping, Kind::Route, Kind::Lookup, Kind::Connect];

    /// The short name (`ping`, `route`, `lookup`, `connect`).
    pub fn name(self) -> &'static str {
        match self {
            Kind::Ping => "ping",
            Kind::Route => "route",
            Kind::Lookup => "lookup",
            Kind::Connect => "connect",
        }
    }

    /// The kind of a short name.
    pub fn of(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == name)
    }

    /// As a page titles it.
    pub fn title(self) -> &'static str {
        match self {
            Kind::Ping => "Ping",
            Kind::Route => "Trace route",
            Kind::Lookup => "DNS lookup",
            Kind::Connect => "Connection test",
        }
    }
}

/// A CL string: quoted when it has anything a name may not.
fn cl(s: &str) -> String {
    let plain = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        && s.starts_with(|c: char| c.is_ascii_alphabetic());
    if plain {
        s.to_ascii_uppercase()
    } else {
        format!("'{}'", s.replace('\'', "''"))
    }
}

impl Tool {
    /// The kind.
    pub fn kind(&self) -> Kind {
        match self {
            Tool::Ping(_) => Kind::Ping,
            Tool::Route(_) => Kind::Route,
            Tool::Lookup(_) => Kind::Lookup,
            Tool::Connect(_) => Kind::Connect,
        }
    }

    /// The host or name it is about.
    pub fn subject(&self) -> &str {
        match self {
            Tool::Ping(p) => &p.host,
            Tool::Route(r) => &r.host,
            Tool::Lookup(l) => &l.name,
            Tool::Connect(c) => &c.host,
        }
    }

    /// The equivalent command, as the page shows it. The connection test
    /// has none and shows what it does.
    pub fn command(&self) -> String {
        match self {
            Tool::Ping(p) => {
                let mut s = format!("PING RMTSYS({})", cl(&p.host));
                if p.family != Family::Any {
                    let _ = write!(s, " ADRVERFMT({})", p.family.special());
                }
                let _ = write!(
                    s,
                    " PKTLEN({}) NBRPKT({}) WAITTIME({})",
                    p.length, p.packets, p.wait
                );
                if !p.local.is_empty() {
                    let _ = write!(s, " LCLINTNETA('{}')", p.local);
                }
                s
            }
            Tool::Route(r) => {
                let mut s = format!(
                    "TRACEROUTE RMTSYS({}) RANGE(1 {}) PROBES({}) WAITTIME({})",
                    cl(&r.host),
                    r.max_hops,
                    r.probes,
                    r.wait
                );
                if r.family != Family::Any {
                    let _ = write!(s, " ADRVERFMT({})", r.family.special());
                }
                let _ = write!(
                    s,
                    " NAMELOOKUP({}) PROBEPCL({})",
                    if r.lookup { "*YES" } else { "*NO" },
                    r.probe.special()
                );
                s
            }
            Tool::Lookup(l) => {
                let mut s = format!("DIG HOSTNAME({}) TYPE({})", cl(&l.name), l.rtype);
                if !l.server.is_empty() {
                    let _ = write!(s, " DMNNAMSVR('{}')", l.server);
                }
                if l.tcp {
                    s.push_str(" TCP(*YES)");
                }
                s
            }
            Tool::Connect(c) => {
                let mut s = format!("connect {}:{} (time-out {} s)", c.host, c.port, c.timeout);
                if c.tls {
                    s.push_str(", TLS handshake");
                }
                s
            }
        }
    }
}

/// A message a run sent, as the job log has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// The message identifier (`TCP3215`).
    pub id: String,
    /// Its text.
    pub text: String,
}

impl Line {
    /// A line.
    pub fn new(id: &str, text: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
        }
    }
}

/// One hop of a trace route.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hop {
    /// The TTL (hop limit).
    pub hop: u8,
    /// The node that answered first; empty when none did.
    pub addr: String,
    /// Its name, when looked up and known.
    pub name: String,
    /// Each probe's round trip in milliseconds (`0.439`), `*` for none,
    /// an unreachable mark after it (`!H`).
    pub rtt: Vec<String>,
}

/// A label and its value (the connection test's results).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fact {
    /// The label.
    pub label: String,
    /// The value.
    pub value: String,
}

/// Where a run stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// Still running.
    #[default]
    Running,
    /// Ended normally.
    Done,
    /// Ended with an escape message (the last line).
    Failed,
    /// Cancelled by its user.
    Cancelled,
    /// Stopped at its time limit.
    TimedOut,
}

impl State {
    /// Whether it has ended.
    pub fn ended(self) -> bool {
        self != State::Running
    }

    /// As a page shows it.
    pub fn word(self) -> &'static str {
        match self {
            State::Running => "Running",
            State::Done => "Completed",
            State::Failed => "Failed",
            State::Cancelled => "Cancelled",
            State::TimedOut => "Time limit reached",
        }
    }
}

/// A run: what it was asked and what it has produced so far.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    /// Its number.
    pub id: u32,
    /// The user who started it.
    pub owner: String,
    /// What it runs; `None` only in a default value.
    pub tool: Option<Tool>,
    /// Where it stands.
    pub state: State,
    /// When it started, seconds since 1970.
    pub started: u64,
    /// How long it has run (or ran), milliseconds.
    pub elapsed_ms: u64,
    /// The messages, in order.
    pub lines: Vec<Line>,
    /// A trace route's hops.
    pub hops: Vec<Hop>,
    /// A lookup's answer as text (the sections, as `DIG` prints them).
    pub text: Vec<String>,
    /// A connection test's results, or a lookup's summary.
    pub facts: Vec<Fact>,
}

/// What a refusal stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// A value not accepted.
    Invalid,
    /// The user lacks an authority.
    NotAuthorized,
    /// Too many runs or too many starts.
    Busy,
    /// No such run, line or trace.
    NotFound,
    /// The function is not available here.
    Unavailable,
    /// The command or engine failed.
    Failed,
}

/// A refusal: a message, by identifier and substitution data, and its
/// text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// What it stands for.
    pub why: Why,
    /// The message identifier.
    pub id: String,
    /// Its substitution values, in order.
    pub data: Vec<String>,
    /// The text, substitution done.
    pub text: String,
}

impl Refusal {
    /// A refusal.
    pub fn new(why: Why, id: &str, data: &[&str], text: impl Into<String>) -> Self {
        Self {
            why,
            id: id.into(),
            data: data.iter().map(ToString::to_string).collect(),
            text: text.into(),
        }
    }

    /// A command's escape as a refusal.
    pub fn of_line(why: Why, l: &Line) -> Self {
        Self {
            why,
            id: l.id.clone(),
            data: Vec::new(),
            text: l.text.clone(),
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.id, self.text)
    }
}

impl std::error::Error for Refusal {}

/// Which connections to list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnFilter {
    /// Only this local port; 0 for any.
    pub port: u16,
    /// Only remote addresses starting so; empty for any.
    pub remote: String,
    /// `listen` (listeners only), `cnn` (connections only) or empty.
    pub state: String,
}

/// A TCP or UDP socket (`NETSTAT` options 3 and 6).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Connection {
    /// `*TCP` or `*UDP`.
    pub protocol: String,
    /// The local address (`*` for any).
    pub local: String,
    /// The local port.
    pub local_port: String,
    /// The remote address (`*` for a listener).
    pub remote: String,
    /// The remote port.
    pub remote_port: String,
    /// The state (`Listen`, `Established`, ...; `*UDP`).
    pub state: String,
    /// The user of the job holding it.
    pub user: String,
    /// The job holding it, `number/user/name`, when known.
    pub job: String,
    /// Idle time, `hhh:mm:ss`.
    pub idle: String,
}

/// A neighbour cache entry (`ARPT0100`, `NNCT0100`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Neighbour {
    /// The line description.
    pub line: String,
    /// The internet address.
    pub addr: String,
    /// The physical address, `XX:XX:XX:XX:XX:XX`; empty while resolving.
    pub mac: String,
    /// `Complete`, `Pending`, `Stale`, `Failed`, ...
    pub state: String,
    /// `Dynamic` or `Static`.
    pub kind: String,
    /// Seconds since it last changed, when known.
    pub age: Option<u32>,
}

/// A communications trace (`CHKCMNTRC`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trace {
    /// The configuration object (the line).
    pub line: String,
    /// Its type (`*LIN`).
    pub kind: String,
    /// `Active`, `Stopped`, ...
    pub status: String,
}

/// What `STRCMNTRC` is asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceStart {
    /// The line (`CFGOBJ`).
    pub line: String,
    /// `MAXSTG` (`1M`, `16M`, ...).
    pub size: String,
    /// `TRCFULL(*WRAP)`, else `*STOPTRC`.
    pub wrap: bool,
}

impl Default for TraceStart {
    fn default() -> Self {
        Self {
            line: String::new(),
            size: "1M".into(),
            wrap: true,
        }
    }
}

impl TraceStart {
    /// The command.
    pub fn command(&self) -> String {
        format!(
            "STRCMNTRC CFGOBJ({}) CFGTYPE(*LIN) MAXSTG({}) TRCFULL({})",
            self.line,
            self.size,
            if self.wrap { "*WRAP" } else { "*STOPTRC" }
        )
    }
}

/// A command's answer: its completion, or the line it failed with.
pub type Answer = Result<Line, Refusal>;
