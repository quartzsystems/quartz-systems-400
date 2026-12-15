// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The tools as the system runs them: ping and trace route are the
//! `PING` and `TRACEROUTE` engines of `nettools` (their messages are
//! the commands'), the connection test [`crate::connect`]. Names
//! resolve through [`Names`], which the caller fills from the system's
//! host table and name servers. A DNS lookup goes to the engine the
//! caller gives ([`Lookups`]).

use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nettools::msg::{self as tmsg, Kind as MsgKind, Msg};
use nettools::{ping, route};

use crate::jobs::{Engines, Sink};
use crate::model::{Family, Hop, Line, Lookup, Probe, Tool};

/// How the system resolves names.
pub trait Names: Send + Sync {
    /// A name's addresses (the host table and the name servers, as
    /// `PING` resolves), those of version `v6` when given.
    fn addrs(&self, name: &str, v6: Option<bool>) -> Vec<IpAddr>;
    /// An address's host name, when known.
    fn name_of(&self, addr: IpAddr) -> Option<String>;
}

/// What answers a DNS lookup.
pub trait Lookups: Send + Sync {
    /// Look `l` up, telling `out` the answer.
    fn lookup(&self, l: &Lookup, out: &Sink) -> Result<(), Line>;
}

fn line(m: &Msg) -> Line {
    Line::new(m.id, m.text.clone())
}

/// A remote system: its address and the name it was given by.
pub struct Target {
    /// The address.
    pub addr: IpAddr,
    /// The name typed, when it was one.
    pub name: Option<String>,
}

/// Resolve `host` as `PING` does: an address as it is (of the version
/// asked), a name through `names`.
pub fn target(names: &dyn Names, host: &str, family: Family) -> Result<Target, Line> {
    if let Ok(addr) = host.parse::<IpAddr>() {
        if family.v6().is_some_and(|six| addr.is_ipv6() != six) {
            return Err(Line::new(
                tmsg::BAD_VERSION,
                format!(
                    "{addr} is not an address of the version {} asks for.",
                    family.special()
                ),
            ));
        }
        return Ok(Target { addr, name: None });
    }
    match names.addrs(host, family.v6()).first() {
        Some(a) => Ok(Target {
            addr: *a,
            name: Some(host.to_ascii_uppercase()),
        }),
        None => Err(Line::new(
            tmsg::UNKNOWN_HOST,
            format!("No address is known for host {host}."),
        )),
    }
}

/// An echoer that gives up when the run is stopped, waiting in short
/// steps so a cancel is seen at once.
struct Stoppable<'a> {
    inner: &'a mut dyn ping::Echoer,
    out: &'a Sink,
}

const STEP: Duration = Duration::from_millis(200);

impl ping::Echoer for Stoppable<'_> {
    fn send(&mut self, seq: u16, len: usize) -> Result<(), String> {
        if self.out.stopped() {
            return Err(String::new());
        }
        self.inner.send(seq, len)
    }

    fn recv(&mut self, deadline: Instant) -> Result<Option<ping::Reply>, String> {
        loop {
            if self.out.stopped() {
                return Ok(None);
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(None);
            }
            match self.inner.recv(deadline.min(now + STEP))? {
                Some(r) => return Ok(Some(r)),
                None if Instant::now() >= deadline => return Ok(None),
                None => {}
            }
        }
    }
}

/// Ping through `e` (a socket, or a fake in tests).
#[allow(clippy::many_single_char_names)]
pub fn run_ping(
    p: &crate::model::Ping,
    t: &Target,
    e: &mut dyn ping::Echoer,
    out: &Sink,
) -> Result<(), Line> {
    let target = ping::Target {
        rmtsys: t.name.clone().unwrap_or_else(|| "*INTNETADR".into()),
        name: t.name.clone(),
        addr: t.addr,
    };
    let len = usize::try_from(p.length)
        .unwrap_or(256)
        .min(ping::max_len(t.addr.is_ipv6()));
    let o = ping::Options {
        count: p.packets,
        len,
        wait: Duration::from_secs(u64::from(p.wait)),
        verbose: true,
        escape: false,
    };
    let mut s = Stoppable { inner: e, out };
    let done = ping::run_each(&target, &o, &mut s, &mut Instant::now, &mut |m| {
        if m.kind != MsgKind::Escape {
            out.line(line(m));
        }
    });
    match done.escape() {
        Some(m) => Err(line(m)),
        None => Ok(()),
    }
}

/// A prober that records each hop as its probes come back, and gives up
/// when the run is stopped.
struct Hops<'a> {
    inner: &'a mut dyn route::Prober,
    out: &'a Sink,
    names: &'a dyn Names,
    lookup: bool,
    probes: u32,
    cur: Option<Hop>,
}

impl Hops<'_> {
    fn flush(&mut self) {
        if let Some(h) = self.cur.take() {
            self.out.hop(h);
        }
    }
}

impl route::Prober for Hops<'_> {
    fn probe(&mut self, ttl: u8, n: u32, wait: Duration) -> Result<route::Answer, String> {
        if self.out.stopped() {
            return Err(String::new());
        }
        if self.cur.as_ref().is_some_and(|h| h.hop != ttl) {
            self.flush();
        }
        let a = self.inner.probe(ttl, n, wait)?;
        let h = self.cur.get_or_insert_with(|| Hop {
            hop: ttl,
            ..Hop::default()
        });
        match a {
            route::Answer::Timeout => h.rtt.push("*".into()),
            route::Answer::From {
                addr, rtt, mark, ..
            } => {
                if h.addr.is_empty() {
                    h.addr = addr.to_string();
                    if self.lookup {
                        h.name = self.names.name_of(addr).unwrap_or_default();
                    }
                }
                let mut t = route::millis(rtt);
                if let Some(m) = mark {
                    t.push_str(" !");
                    t.push(m);
                }
                h.rtt.push(t);
            }
        }
        if h.rtt.len() >= usize::try_from(self.probes).unwrap_or(usize::MAX) {
            self.flush();
        }
        Ok(a)
    }

    fn packets(&mut self) -> Vec<route::Packet> {
        self.inner.packets()
    }
}

/// Trace the route through `p` (a socket, or a fake in tests).
#[allow(clippy::many_single_char_names)]
pub fn run_route(
    r: &crate::model::Route,
    t: &Target,
    p: &mut dyn route::Prober,
    names: &dyn Names,
    out: &Sink,
) -> Result<(), Line> {
    let o = route::Options {
        first: 1,
        max: r.max_hops,
        probes: u32::from(r.probes),
        wait: Duration::from_secs(u64::from(r.wait)),
        lookup: r.lookup,
        verbose: false,
    };
    out.line(line(&route::probing(
        t.addr,
        t.name.as_deref(),
        None,
        o.max,
    )));
    let mut hops = Hops {
        inner: p,
        out,
        names,
        lookup: r.lookup,
        probes: o.probes,
        cur: None,
    };
    let msgs = route::run(&o, &mut hops, &mut |a| names.name_of(a));
    hops.flush();
    for m in &msgs {
        if m.kind == MsgKind::Escape {
            return Err(line(m));
        }
        out.line(line(m));
    }
    Ok(())
}

/// The system's engines.
pub struct Live {
    /// Name resolution.
    pub names: Arc<dyn Names>,
    /// DNS lookups; `None` where the system has no engine for them.
    pub lookups: Option<Arc<dyn Lookups>>,
}

fn socket_failed(what: &str, e: &std::io::Error) -> Line {
    Line::new(
        tmsg::SOCKET_FAILED,
        format!("The {what} socket could not be opened: {e}."),
    )
}

impl Engines for Live {
    fn run(&self, tool: &Tool, out: &Sink) -> Result<(), Line> {
        match tool {
            Tool::Ping(p) => {
                let t = target(&*self.names, &p.host, p.family)?;
                let local = p.local.parse::<IpAddr>().ok();
                let mut e = nettools::sys::Pinger::open(t.addr, local, None, 0)
                    .map_err(|e| socket_failed("echo", &e))?;
                run_ping(p, &t, &mut e, out)
            }
            Tool::Route(r) => {
                let t = target(&*self.names, &r.host, r.family)?;
                let kind = match r.probe {
                    Probe::Icmp => nettools::sys::ProbeKind::Icmp,
                    Probe::Udp => nettools::sys::ProbeKind::Udp { port: 33_434 },
                };
                // Forty bytes on the wire, as TRACEROUTE's default.
                let data = if t.addr.is_ipv6() { 0 } else { 12 };
                let mut p = nettools::sys::RouteProber::open(t.addr, None, kind, data, None)
                    .map_err(|e| socket_failed("probe", &e))?;
                run_route(r, &t, &mut p, &*self.names, out)
            }
            Tool::Lookup(l) => match &self.lookups {
                Some(x) => x.lookup(l, out),
                None => Err(Line::new(
                    "CPF9898",
                    "DNS lookups are not available on this system.",
                )),
            },
            Tool::Connect(c) => crate::connect::run(c, &*self.names, out),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::Jobs;
    use crate::model::{Ping, Route, State};

    struct Table;

    impl Names for Table {
        fn addrs(&self, name: &str, _: Option<bool>) -> Vec<IpAddr> {
            if name.eq_ignore_ascii_case("loop") {
                vec!["127.0.0.1".parse().unwrap()]
            } else {
                Vec::new()
            }
        }
        fn name_of(&self, a: IpAddr) -> Option<String> {
            a.is_loopback().then(|| "LOOPBACK".into())
        }
    }

    /// Answers every echo request at once.
    struct Echo(Option<u16>);

    impl ping::Echoer for Echo {
        fn send(&mut self, seq: u16, _: usize) -> Result<(), String> {
            self.0 = Some(seq);
            Ok(())
        }
        fn recv(&mut self, _: Instant) -> Result<Option<ping::Reply>, String> {
            Ok(self.0.take().map(|seq| ping::Reply {
                seq,
                from: "127.0.0.1".parse().unwrap(),
                ttl: Some(64),
                len: 256,
            }))
        }
    }

    /// Two routers, then the destination.
    struct Path;

    impl route::Prober for Path {
        fn probe(&mut self, ttl: u8, _: u32, _: Duration) -> Result<route::Answer, String> {
            let addrs = ["10.0.2.2", "192.0.2.9", "127.0.0.1"];
            let i = usize::from(ttl) - 1;
            if i == 1 {
                return Ok(route::Answer::Timeout);
            }
            Ok(route::Answer::From {
                addr: addrs[i].parse().unwrap(),
                rtt: Duration::from_micros(439),
                done: i == 2,
                mark: None,
            })
        }
    }

    /// Engines over the fakes.
    struct Fakes;

    impl Engines for Fakes {
        fn run(&self, tool: &Tool, out: &Sink) -> Result<(), Line> {
            match tool {
                Tool::Ping(p) => {
                    let t = target(&Table, &p.host, p.family)?;
                    run_ping(p, &t, &mut Echo(None), out)
                }
                Tool::Route(r) => {
                    let t = target(&Table, &r.host, r.family)?;
                    run_route(r, &t, &mut Path, &Table, out)
                }
                _ => Ok(()),
            }
        }
    }

    fn done(j: &Jobs, id: u32) -> crate::model::Run {
        for _ in 0..400 {
            let r = j.get("U", id).unwrap();
            if r.state.ended() {
                return r;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("not ended");
    }

    #[test]
    fn ping_gives_the_commands_messages() {
        let j = Jobs::new(Arc::new(Fakes));
        let id = j
            .start(
                "U",
                &Tool::Ping(Ping {
                    host: "loop".into(),
                    packets: 2,
                    ..Ping::default()
                }),
            )
            .unwrap();
        let r = done(&j, id);
        let ids: Vec<&str> = r.lines.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(ids, ["TCP3203", "TCP3215", "TCP3215", "TCP3211", "TCP3210"]);
        assert_eq!(r.state, State::Done);
    }

    #[test]
    fn an_unknown_host_fails() {
        let j = Jobs::new(Arc::new(Fakes));
        let id = j
            .start(
                "U",
                &Tool::Ping(Ping {
                    host: "nowhere".into(),
                    ..Ping::default()
                }),
            )
            .unwrap();
        let r = done(&j, id);
        assert_eq!(r.state, State::Failed);
        assert_eq!(r.lines[0].id, "TCP3202");
    }

    #[test]
    fn trace_route_hops() {
        let j = Jobs::new(Arc::new(Fakes));
        let id = j
            .start(
                "U",
                &Tool::Route(Route {
                    host: "loop".into(),
                    probes: 2,
                    ..Route::default()
                }),
            )
            .unwrap();
        let r = done(&j, id);
        assert_eq!(r.hops.len(), 3);
        assert_eq!(r.hops[0].addr, "10.0.2.2");
        assert_eq!(r.hops[1].rtt, ["*", "*"]);
        assert_eq!(r.hops[2].name, "LOOPBACK");
        assert_eq!(r.hops[2].rtt, ["0.439", "0.439"]);
        assert_eq!(r.lines[0].id, "TCP3260");
        assert_eq!(r.lines.last().unwrap().id, "TCP3261");
    }
}
