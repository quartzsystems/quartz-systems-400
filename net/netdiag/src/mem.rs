// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! [`MemDiag`]: the diagnostics of a sample system, for tests and the
//! demo servers. Runs end at once with canned results, but for host
//! `slow.example`, which runs until cancelled, and `nowhere.example`,
//! which no name resolves. The trace commands need `*SERVICE`, as the
//! real ones do; the caller says who has it.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{Mutex, MutexGuard};

use crate::api::Diag;
use crate::check::{self, LIMITS};
use crate::model::{
    Answer, ConnFilter, Connection, Fact, Hop, Line, Neighbour, Refusal, Run, State, Tool, Trace,
    TraceStart, Why,
};
use crate::msg;

/// The sample's clock: 10/29/26 14:03:40 UTC.
pub const NOW: u64 = 1_793_282_620;

/// The host that runs until cancelled.
pub const SLOW: &str = "slow.example";
/// The host no name resolves.
pub const NOWHERE: &str = "nowhere.example";

#[derive(Default)]
struct State0 {
    next: u32,
    runs: Vec<Run>,
    traces: Vec<Trace>,
    files: HashMap<String, Vec<u8>>,
}

/// Who has `*SERVICE`.
pub type HasService = Box<dyn Fn(&str) -> bool + Send + Sync>;

/// The sample system's diagnostics.
pub struct MemDiag {
    state: Mutex<State0>,
    service: HasService,
}

fn not_found(id: u32) -> Refusal {
    let n = id.to_string();
    Refusal::new(
        Why::NotFound,
        msg::NO_RUN,
        &[&n],
        format!("Diagnostic {n} is not known; it may have ended some time ago."),
    )
}

fn fact(label: &str, value: &str) -> Fact {
    Fact {
        label: label.into(),
        value: value.into(),
    }
}

/// The address the sample resolves a name to.
fn addr_of(host: &str) -> String {
    if host.parse::<std::net::IpAddr>().is_ok() {
        return host.to_string();
    }
    match host.to_ascii_lowercase().as_str() {
        "router.example" | "router" => "10.0.10.1".into(),
        "loopback" | "localhost" => "127.0.0.1".into(),
        _ => "192.0.2.80".into(),
    }
}

fn shown(host: &str) -> String {
    if host.parse::<std::net::IpAddr>().is_ok() {
        host.to_string()
    } else {
        host.to_ascii_uppercase()
    }
}

/// What a run of `tool` produces on the sample system.
#[allow(clippy::too_many_lines)] // one sample a tool
fn canned(tool: &Tool, r: &mut Run) {
    let host = tool.subject().to_string();
    if host.eq_ignore_ascii_case(NOWHERE) {
        r.lines.push(Line::new(
            "TCP3202",
            format!("No address is known for host {host}."),
        ));
        r.state = State::Failed;
        return;
    }
    let addr = addr_of(&host);
    match tool {
        Tool::Ping(p) => {
            r.lines.push(if host == addr {
                Line::new(
                    "TCP3204",
                    format!("Checking the connection to host {host}."),
                )
            } else {
                Line::new(
                    "TCP3203",
                    format!(
                        "Checking the connection to host {} at {addr}.",
                        shown(&host)
                    ),
                )
            });
            if host.eq_ignore_ascii_case(SLOW) {
                return;
            }
            let ms = [1, 1, 2, 1, 3];
            for n in 1..=p.packets {
                let t = ms[usize::try_from(n - 1).unwrap_or(0) % ms.len()];
                r.lines.push(Line::new(
                    "TCP3215",
                    format!(
                        "Reply {n} from {addr} in {t} ms: {} bytes, TTL 64.",
                        p.length
                    ),
                ));
            }
            r.lines.push(Line::new(
                "TCP3211",
                "Round trip in milliseconds, least/average/most: 1/1/3.",
            ));
            r.lines.push(Line::new(
                "TCP3210",
                format!("{0} of {0} packets answered (100 %).", p.packets),
            ));
        }
        Tool::Route(rt) => {
            let to = if host == addr {
                addr.clone()
            } else {
                format!("{} ({addr})", shown(&host))
            };
            r.lines.push(Line::new(
                "TCP3260",
                format!(
                    "Tracing the route to {to} from *ANY interface, at most {} hops.",
                    rt.max_hops
                ),
            ));
            if host.eq_ignore_ascii_case(SLOW) {
                return;
            }
            let path = [
                ("10.0.10.1", "ROUTER.EXAMPLE", ["0.412", "0.388", "0.401"]),
                ("192.0.2.9", "", ["*", "*", "*"]),
                (addr.as_str(), "", ["5.42", "5.37", "5.61"]),
            ];
            for (i, (a, n, t)) in path.iter().enumerate() {
                let hop = u8::try_from(i + 1).unwrap_or(1);
                let quiet = t[0] == "*";
                let name = if rt.lookup {
                    (*n).to_string()
                } else {
                    String::new()
                };
                let rtt: Vec<String> = t
                    .iter()
                    .take(usize::from(rt.probes))
                    .map(ToString::to_string)
                    .collect();
                let mut text = hop.to_string();
                if !quiet {
                    if name.is_empty() {
                        let _ = write!(text, " {a}");
                    } else {
                        let _ = write!(text, " {name} ({a})");
                    }
                }
                for x in &rtt {
                    let _ = write!(text, " {x}");
                }
                r.hops.push(Hop {
                    hop,
                    addr: if quiet {
                        String::new()
                    } else {
                        (*a).to_string()
                    },
                    name,
                    rtt,
                });
                r.lines.push(Line::new("TCP3261", text));
                if hop >= rt.max_hops {
                    break;
                }
            }
        }
        Tool::Lookup(l) => {
            let name = l.name.trim_end_matches('.').to_ascii_lowercase();
            let server = if l.server.is_empty() {
                "10.0.10.2"
            } else {
                l.server.as_str()
            };
            let data = match l.rtype.as_str() {
                "AAAA" => "2001:db8:10::80".to_string(),
                "MX" => format!("10 mail.{name}."),
                "TXT" => "\"v=spf1 mx -all\"".to_string(),
                "PTR" => "router.example.".to_string(),
                "NS" => "ns1.example.".to_string(),
                _ => addr.clone(),
            };
            let qname = if l.rtype == "PTR" {
                let mut o: Vec<&str> = name.split('.').collect();
                o.reverse();
                format!("{}.in-addr.arpa.", o.join("."))
            } else {
                format!("{name}.")
            };
            for t in [
                ";; ->>HEADER<<- opcode: QUERY, status: NOERROR, id: 4242".to_string(),
                ";; flags: qr rd ra; QUERY: 1, ANSWER: 1, AUTHORITY: 0, ADDITIONAL: 1".into(),
                String::new(),
                ";; QUESTION SECTION:".into(),
                format!(";{qname:<31}IN\t{}", l.rtype),
                String::new(),
                ";; ANSWER SECTION:".into(),
                format!("{qname:<24}3600\tIN\t{}\t{data}", l.rtype),
                String::new(),
                ";; Query time: 2 msec".into(),
                format!(
                    ";; SERVER: {server}#53({server}) ({})",
                    if l.tcp { "TCP" } else { "UDP" }
                ),
                ";; WHEN: Thu Oct 29 14:03:40 EDT 2026".into(),
                ";; MSG SIZE  rcvd: 72".into(),
            ] {
                r.text.push(t);
            }
            r.facts.push(fact("Resolved to", &data));
        }
        Tool::Connect(c) => {
            if host.eq_ignore_ascii_case(SLOW) {
                return;
            }
            r.facts.push(fact("Address", &addr));
            r.facts.push(fact("Connected in", "1 ms"));
            r.facts.push(fact("Local address", "10.0.10.20:50312"));
            r.lines.push(Line::new(
                msg::CONNECTED,
                format!("Connected to {} port {} in 1 ms.", shown(&host), c.port),
            ));
            if c.tls {
                for (l, v) in [
                    ("TLS protocol", "TLSV1.3"),
                    ("Cipher suite", "TLS_AES_256_GCM_SHA384"),
                    ("Handshake", "4 ms"),
                    ("Certificate subject", "CN=router.example"),
                    (
                        "Certificate issuer",
                        "CN=Quartz Example CA,O=Quartz Systems",
                    ),
                    ("Valid from", "2026-01-01"),
                    ("Valid until", "2027-01-01"),
                ] {
                    r.facts.push(fact(l, v));
                }
                r.lines.push(Line::new(
                    msg::TLS_DONE,
                    format!(
                        "The TLS handshake with {} completed: TLSV1.3, TLS_AES_256_GCM_SHA384.",
                        shown(&host)
                    ),
                ));
            }
        }
    }
    r.state = State::Done;
    r.elapsed_ms = 1_204;
}

impl MemDiag {
    /// The sample; `service` says who has `*SERVICE`.
    pub fn new(service: HasService) -> Self {
        let mut s = State0::default();
        s.traces.push(Trace {
            line: "ETHLIN02".into(),
            kind: "*LIN".into(),
            status: "Stopped".into(),
        });
        Self {
            state: Mutex::new(s),
            service,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State0> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn service(&self, user: &str) -> Result<(), Refusal> {
        if (self.service)(user) {
            Ok(())
        } else {
            Err(Refusal::new(
                Why::NotAuthorized,
                "CPF39A8",
                &[],
                "Using the communications trace needs *SERVICE special authority.",
            ))
        }
    }

    fn trace_missing(line: &str) -> Refusal {
        Refusal::new(
            Why::NotFound,
            "CPF39B1",
            &[line, "*LIN"],
            format!("There is no communications trace of {line} type *LIN."),
        )
    }
}

impl Diag for MemDiag {
    fn start(&self, user: &str, tool: &Tool) -> Result<u32, Refusal> {
        let tool = check::again(tool)?;
        let mut s = self.lock();
        let going = s
            .runs
            .iter()
            .filter(|r| r.owner == user && r.state == State::Running)
            .count();
        if going >= LIMITS.running {
            let n = LIMITS.running.to_string();
            return Err(Refusal::new(
                Why::Busy,
                msg::TOO_MANY,
                &[user, &n],
                format!(
                    "User {user} already has {n} diagnostics running. Wait for one to end, or cancel one."
                ),
            ));
        }
        s.next += 1;
        let mut r = Run {
            id: s.next,
            owner: user.into(),
            tool: Some(tool.clone()),
            state: State::Running,
            started: NOW,
            elapsed_ms: 0,
            ..Run::default()
        };
        canned(&tool, &mut r);
        let id = r.id;
        s.runs.push(r);
        Ok(id)
    }

    fn get(&self, user: &str, id: u32) -> Result<Run, Refusal> {
        self.lock()
            .runs
            .iter()
            .find(|r| r.id == id && r.owner == user)
            .cloned()
            .ok_or_else(|| not_found(id))
    }

    fn cancel(&self, user: &str, id: u32) -> Result<Run, Refusal> {
        let mut s = self.lock();
        let r = s
            .runs
            .iter_mut()
            .find(|r| r.id == id && r.owner == user)
            .ok_or_else(|| not_found(id))?;
        if r.state == State::Running {
            r.state = State::Cancelled;
            r.elapsed_ms = 7_350;
            r.lines.push(Line::new(
                msg::CANCELLED,
                format!("Diagnostic {id} was cancelled."),
            ));
        }
        Ok(r.clone())
    }

    fn runs(&self, user: &str) -> Vec<Run> {
        let mut v: Vec<Run> = self
            .lock()
            .runs
            .iter()
            .filter(|r| r.owner == user)
            .cloned()
            .collect();
        v.reverse();
        v
    }

    #[allow(clippy::too_many_lines)] // the canned table
    fn connections(&self, _user: &str, f: &ConnFilter) -> Result<Vec<Connection>, Refusal> {
        let c =
            |p: &str, l: &str, lp: &str, r: &str, rp: &str, st: &str, u: &str, j: &str, i: &str| {
                Connection {
                    protocol: p.into(),
                    local: l.into(),
                    local_port: lp.into(),
                    remote: r.into(),
                    remote_port: rp.into(),
                    state: st.into(),
                    user: u.into(),
                    job: j.into(),
                    idle: i.into(),
                }
            };
        let all = vec![
            c(
                "*TCP",
                "*",
                "22",
                "*",
                "*",
                "Listen",
                "QSYS",
                "123210/QSYS/QP0ZSPWP",
                "012:13:01",
            ),
            c(
                "*TCP",
                "*",
                "23",
                "*",
                "*",
                "Listen",
                "QTCP",
                "123380/QTCP/QTVTELNET",
                "048:05:27",
            ),
            c(
                "*TCP",
                "10.0.10.20",
                "23",
                "10.0.10.55",
                "50211",
                "Established",
                "QTCP",
                "123488/TESTUSER/QPADEV0003",
                "000:00:12",
            ),
            c(
                "*TCP",
                "*",
                "2002",
                "*",
                "*",
                "Listen",
                "QTMHHTTP",
                "123457/QTMHHTTP/NAVIGATOR",
                "000:00:00",
            ),
            c(
                "*TCP",
                "10.0.10.20",
                "2002",
                "10.0.10.55",
                "50300",
                "Established",
                "QTMHHTTP",
                "123457/QTMHHTTP/NAVIGATOR",
                "000:00:00",
            ),
            c(
                "*TCP",
                "*",
                "8470",
                "*",
                "*",
                "Listen",
                "QUSER",
                "123301/QUSER/QZSOSMAPD",
                "048:05:22",
            ),
            c(
                "*TCP",
                "10.0.10.20",
                "8471",
                "10.0.10.61",
                "49822",
                "Established",
                "QUSER",
                "123411/QUSER/QZDASOINIT",
                "000:02:40",
            ),
            c(
                "*UDP",
                "*",
                "123",
                "*",
                "*",
                "*UDP",
                "QTCP",
                "123390/QTCP/QTOTNTP",
                "000:01:04",
            ),
        ];
        Ok(filtered(all, f))
    }

    fn lines(&self, _user: &str) -> Result<Vec<String>, Refusal> {
        Ok(vec!["ETHLIN01".into(), "ETHLIN02".into()])
    }

    fn neighbours(&self, _user: &str, line: &str) -> Result<Vec<Neighbour>, Refusal> {
        let n = |l: &str, a: &str, m: &str, s: &str, age: Option<u32>| Neighbour {
            line: l.into(),
            addr: a.into(),
            mac: m.into(),
            state: s.into(),
            kind: "Dynamic".into(),
            age,
        };
        let all = vec![
            n(
                "ETHLIN01",
                "10.0.10.1",
                "00:1B:21:3A:4F:01",
                "Complete",
                Some(42),
            ),
            n(
                "ETHLIN01",
                "10.0.10.2",
                "00:1B:21:3A:4F:02",
                "Complete",
                Some(118),
            ),
            n(
                "ETHLIN01",
                "10.0.10.55",
                "3C:52:82:11:9E:C4",
                "Stale",
                Some(940),
            ),
            n("ETHLIN01", "10.0.10.77", "", "Failed", Some(3)),
            n(
                "ETHLIN02",
                "2001:db8:10::1",
                "00:1B:21:3A:4F:11",
                "Complete",
                Some(51),
            ),
        ];
        if line == "*ALL" || line.is_empty() {
            return Ok(all);
        }
        if !matches!(line, "ETHLIN01" | "ETHLIN02") {
            return Err(Refusal::new(
                Why::NotFound,
                "TCP9509",
                &[line],
                format!("Line {line} does not exist."),
            ));
        }
        Ok(all.into_iter().filter(|x| x.line == line).collect())
    }

    fn traces(&self, user: &str) -> Result<Vec<Trace>, Refusal> {
        self.service(user)?;
        Ok(self.lock().traces.clone())
    }

    fn start_trace(&self, user: &str, t: &TraceStart) -> Answer {
        self.service(user)?;
        let mut s = self.lock();
        if s.traces.iter().any(|x| x.line == t.line) {
            return Err(Refusal::new(
                Why::Failed,
                "CPF39AA",
                &[&t.line, "*LIN"],
                format!(
                    "A communications trace of {} type *LIN exists already.",
                    t.line
                ),
            ));
        }
        s.traces.push(Trace {
            line: t.line.clone(),
            kind: "*LIN".into(),
            status: "Active".into(),
        });
        Ok(Line::new(
            "CPF39A0",
            format!("Communications trace of {} type *LIN started.", t.line),
        ))
    }

    fn end_trace(&self, user: &str, line: &str) -> Answer {
        self.service(user)?;
        let mut s = self.lock();
        let t = s
            .traces
            .iter_mut()
            .find(|x| x.line == line)
            .ok_or_else(|| Self::trace_missing(line))?;
        t.status = "Stopped".into();
        Ok(Line::new(
            "CPF39A1",
            format!("Communications trace of {line} type *LIN ended."),
        ))
    }

    fn delete_trace(&self, user: &str, line: &str) -> Answer {
        self.service(user)?;
        let mut s = self.lock();
        let before = s.traces.len();
        s.traces.retain(|x| x.line != line);
        if s.traces.len() == before {
            return Err(Self::trace_missing(line));
        }
        Ok(Line::new(
            "CPF39A2",
            format!("Communications trace of {line} type *LIN deleted."),
        ))
    }

    fn dump_trace(&self, user: &str, line: &str, path: &str) -> Answer {
        self.service(user)?;
        let mut s = self.lock();
        if !s.traces.iter().any(|x| x.line == line) {
            return Err(Self::trace_missing(line));
        }
        s.files.insert(path.to_string(), sample_pcap());
        Ok(Line::new(
            "CPC3929",
            format!("Communications trace of {line} type *LIN dumped to {path}."),
        ))
    }

    fn take_dump(&self, user: &str, path: &str) -> Result<Vec<u8>, Refusal> {
        self.service(user)?;
        self.lock().files.remove(path).ok_or_else(|| {
            Refusal::new(
                Why::NotFound,
                "CPFA0A9",
                &[path],
                format!("{path} was not found."),
            )
        })
    }
}

/// A classic pcap file with one Ethernet frame.
fn sample_pcap() -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(&0xa1b2_c3d4_u32.to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&4u16.to_le_bytes());
    v.extend_from_slice(&0i32.to_le_bytes());
    v.extend_from_slice(&0u32.to_le_bytes());
    v.extend_from_slice(&65_535u32.to_le_bytes());
    v.extend_from_slice(&1u32.to_le_bytes());
    let frame = [0u8; 60];
    let secs = u32::try_from(NOW).unwrap_or(0);
    v.extend_from_slice(&secs.to_le_bytes());
    v.extend_from_slice(&0u32.to_le_bytes());
    v.extend_from_slice(&60u32.to_le_bytes());
    v.extend_from_slice(&60u32.to_le_bytes());
    v.extend_from_slice(&frame);
    v
}

/// `all` as `f` filters it.
pub fn filtered(all: Vec<Connection>, f: &ConnFilter) -> Vec<Connection> {
    all.into_iter()
        .filter(|c| f.port == 0 || c.local_port == f.port.to_string())
        .filter(|c| f.remote.is_empty() || c.remote.starts_with(&f.remote))
        .filter(|c| match f.state.as_str() {
            "listen" => c.state == "Listen" || c.state == "*UDP",
            "cnn" => c.state != "Listen" && c.state != "*UDP",
            _ => true,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Connect, Ping};

    fn mem() -> MemDiag {
        MemDiag::new(Box::new(|u| u == "QSECOFR"))
    }

    #[test]
    fn canned_runs() {
        let d = mem();
        let id = d
            .start(
                "QSECOFR",
                &Tool::Ping(Ping {
                    host: "router.example".into(),
                    packets: 3,
                    ..Ping::default()
                }),
            )
            .unwrap();
        let r = d.get("QSECOFR", id).unwrap();
        assert_eq!(r.state, State::Done);
        assert_eq!(r.lines.len(), 6);
        let id = d
            .start(
                "QSECOFR",
                &Tool::Connect(Connect {
                    host: SLOW.into(),
                    ..Connect::default()
                }),
            )
            .unwrap();
        assert_eq!(d.get("QSECOFR", id).unwrap().state, State::Running);
        assert_eq!(d.cancel("QSECOFR", id).unwrap().state, State::Cancelled);
    }

    #[test]
    fn traces_need_service() {
        let d = mem();
        assert_eq!(d.traces("WEBUSER").unwrap_err().why, Why::NotAuthorized);
        let t = TraceStart {
            line: "ETHLIN01".into(),
            ..TraceStart::default()
        };
        assert_eq!(d.start_trace("QSECOFR", &t).unwrap().id, "CPF39A0");
        assert_eq!(d.start_trace("QSECOFR", &t).unwrap_err().id, "CPF39AA");
        assert_eq!(d.end_trace("QSECOFR", "ETHLIN01").unwrap().id, "CPF39A1");
        let p = crate::api::dump_path("QSECOFR", "ETHLIN01");
        d.dump_trace("QSECOFR", "ETHLIN01", &p).unwrap();
        assert_eq!(
            &d.take_dump("QSECOFR", &p).unwrap()[..4],
            &[0xd4, 0xc3, 0xb2, 0xa1]
        );
    }

    #[test]
    fn connection_filter() {
        let d = mem();
        let f = ConnFilter {
            state: "listen".into(),
            ..ConnFilter::default()
        };
        assert!(
            d.connections("U", &f)
                .unwrap()
                .iter()
                .all(|c| c.remote == "*")
        );
        let f = ConnFilter {
            port: 2002,
            ..ConnFilter::default()
        };
        assert_eq!(d.connections("U", &f).unwrap().len(), 2);
    }
}
