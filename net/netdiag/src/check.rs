// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The forms' values checked before anything runs: each field by the
//! rules of the command parameter it stands for, within the hard limits
//! a run from a browser or a client has ([`LIMITS`]). A value refused
//! is the analyzer's own message for that parameter (`CPD0015`,
//! `CPD0074`, `CPD0078`, `CPD0084`, `CPD0093`). Nothing typed reaches a
//! shell; names and addresses are kept to the characters they may have.

use std::net::IpAddr;

use crate::model::{
    ConnFilter, Connect, Family, Lookup, Ping, Probe, Refusal, Route, Tool, TraceStart, Why,
};

/// The hard limits on what a run may ask.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Most echo requests a ping sends.
    pub packets: u32,
    /// Most data bytes a ping packet carries.
    pub length: u32,
    /// Most seconds a ping waits for each reply.
    pub ping_wait: u32,
    /// Most hops a trace route probes.
    pub hops: u8,
    /// Most probes a hop gets.
    pub probes: u8,
    /// Most seconds a probe waits.
    pub probe_wait: u32,
    /// Most seconds a connection test waits.
    pub connect_wait: u32,
    /// Most seconds any run lasts; it is then stopped.
    pub run_secs: u64,
    /// Runs a user may have going at once.
    pub running: usize,
    /// Runs a user may start in a minute.
    pub per_minute: usize,
}

/// The limits.
pub const LIMITS: Limits = Limits {
    packets: 20,
    length: 9000,
    ping_wait: 10,
    hops: 30,
    probes: 5,
    probe_wait: 5,
    connect_wait: 30,
    run_secs: 120,
    running: 2,
    per_minute: 10,
};

/// The record types a lookup may ask for.
pub const RTYPES: &[&str] = &[
    "A", "AAAA", "ANY", "CAA", "CNAME", "MX", "NS", "PTR", "SOA", "SRV", "TXT",
];

/// The buffer sizes a trace may be started with (`MAXSTG`).
pub const SIZES: &[&str] = &[
    "128K", "256K", "512K", "1M", "2M", "4M", "8M", "16M", "32M", "64M",
];

/// The longest host name.
pub const HOST_MAX: usize = 255;

fn required(parm: &str) -> Refusal {
    Refusal::new(
        Why::Invalid,
        "CPD0015",
        &[parm],
        format!("Parameter {parm} is required."),
    )
}

fn too_long(parm: &str) -> Refusal {
    Refusal::new(
        Why::Invalid,
        "CPD0074",
        &[parm],
        format!("The value of parameter {parm} is too long."),
    )
}

fn not_allowed(parm: &str) -> Refusal {
    Refusal::new(
        Why::Invalid,
        "CPD0084",
        &[parm],
        format!("The value of parameter {parm} is not allowed."),
    )
}

fn out_of_range(parm: &str) -> Refusal {
    Refusal::new(
        Why::Invalid,
        "CPD0093",
        &[parm],
        format!("The value of parameter {parm} is outside its range."),
    )
}

fn not_name(parm: &str) -> Refusal {
    Refusal::new(
        Why::Invalid,
        "CPD0078",
        &[parm],
        format!("The value of parameter {parm} is not a valid name."),
    )
}

/// A host name or an address: letters, digits, `.`, `-` and `_` (an
/// IPv6 address its colons, hexadecimal digits and a zone after `%`).
pub fn host(parm: &str, v: &str) -> Result<String, Refusal> {
    let v = v.trim();
    if v.is_empty() {
        return Err(required(parm));
    }
    if v.len() > HOST_MAX {
        return Err(too_long(parm));
    }
    if v.parse::<IpAddr>().is_ok() {
        return Ok(v.to_string());
    }
    let ok = v
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        && !v.starts_with(['.', '-'])
        && !v.contains("..");
    if ok {
        Ok(v.to_string())
    } else {
        Err(not_allowed(parm))
    }
}

/// An address of this system or blank (`*ANY`).
fn address_or_blank(parm: &str, v: &str) -> Result<String, Refusal> {
    let v = v.trim();
    if v.is_empty() || v.eq_ignore_ascii_case("*ANY") {
        return Ok(String::new());
    }
    v.parse::<IpAddr>()
        .map(|a| a.to_string())
        .map_err(|_| not_allowed(parm))
}

/// A whole number in `lo..=hi`, `dft` when blank.
fn number(parm: &str, v: &str, dft: u64, lo: u64, hi: u64) -> Result<u64, Refusal> {
    let v = v.trim();
    if v.is_empty() {
        return Ok(dft);
    }
    if v.len() > 10 || !v.bytes().all(|b| b.is_ascii_digit()) {
        return Err(not_allowed(parm));
    }
    let n: u64 = v.parse().map_err(|_| not_allowed(parm))?;
    if (lo..=hi).contains(&n) {
        Ok(n)
    } else {
        Err(out_of_range(parm))
    }
}

fn family(v: &str) -> Result<Family, Refusal> {
    match v.trim().to_ascii_uppercase().as_str() {
        "" | "*CALC" => Ok(Family::Any),
        "*IP4" | "4" => Ok(Family::V4),
        "*IP6" | "6" => Ok(Family::V6),
        _ => Err(not_allowed("ADRVERFMT")),
    }
}

/// A checkbox or a yes/no select: on when present and not `0`/`*NO`.
fn flag(v: &str) -> bool {
    let v = v.trim();
    !(v.is_empty() || v == "0" || v.eq_ignore_ascii_case("*NO") || v.eq_ignore_ascii_case("no"))
}

fn small<T: TryFrom<u64> + Default>(n: u64) -> T {
    T::try_from(n).unwrap_or_default()
}

/// A ping's fields: `host`, `family`, `packets`, `length`, `wait`,
/// `local`.
pub fn ping(get: &dyn Fn(&str) -> String) -> Result<Ping, Refusal> {
    let l = LIMITS;
    Ok(Ping {
        host: host("RMTSYS", &get("host"))?,
        family: family(&get("family"))?,
        packets: small(number(
            "NBRPKT",
            &get("packets"),
            5,
            1,
            u64::from(l.packets),
        )?),
        length: small(number(
            "PKTLEN",
            &get("length"),
            256,
            8,
            u64::from(l.length),
        )?),
        wait: small(number(
            "WAITTIME",
            &get("wait"),
            1,
            1,
            u64::from(l.ping_wait),
        )?),
        local: address_or_blank("LCLINTNETA", &get("local"))?,
    })
}

/// A trace route's fields: `host`, `family`, `probe`, `hops`, `probes`,
/// `wait`, `lookup`.
pub fn route(get: &dyn Fn(&str) -> String) -> Result<Route, Refusal> {
    let l = LIMITS;
    let probe = match get("probe").trim().to_ascii_uppercase().as_str() {
        "" | "*ICMP" => Probe::Icmp,
        "*UDP" => Probe::Udp,
        _ => return Err(not_allowed("PROBEPCL")),
    };
    let lookup = get("lookup");
    Ok(Route {
        host: host("RMTSYS", &get("host"))?,
        family: family(&get("family"))?,
        probe,
        max_hops: small(number("RANGE", &get("hops"), 30, 1, u64::from(l.hops))?),
        probes: small(number("PROBES", &get("probes"), 3, 1, u64::from(l.probes))?),
        wait: small(number(
            "WAITTIME",
            &get("wait"),
            3,
            1,
            u64::from(l.probe_wait),
        )?),
        lookup: lookup.trim().is_empty() || flag(&lookup),
    })
}

/// A lookup's fields: `name`, `type`, `server`, `tcp`. An address with
/// no type given asks for its `PTR` record.
pub fn lookup(get: &dyn Fn(&str) -> String) -> Result<Lookup, Refusal> {
    let name = host("HOSTNAME", &get("name"))?;
    let t = get("type").trim().to_ascii_uppercase();
    let rtype = if t.is_empty() {
        if name.parse::<IpAddr>().is_ok() {
            "PTR".to_string()
        } else {
            "A".to_string()
        }
    } else if RTYPES.contains(&t.as_str()) {
        t
    } else {
        return Err(not_allowed("TYPE"));
    };
    Ok(Lookup {
        name,
        rtype,
        server: address_or_blank("DMNNAMSVR", &get("server"))?,
        tcp: flag(&get("tcp")),
    })
}

/// A connection test's fields: `host`, `port`, `timeout`, `tls`.
pub fn connect(get: &dyn Fn(&str) -> String) -> Result<Connect, Refusal> {
    let port = get("port");
    if port.trim().is_empty() {
        return Err(required("RMTPORT"));
    }
    Ok(Connect {
        host: host("RMTSYS", &get("host"))?,
        port: small(number("RMTPORT", &port, 0, 1, 65_535)?),
        timeout: small(number(
            "TIMEOUT",
            &get("timeout"),
            10,
            1,
            u64::from(LIMITS.connect_wait),
        )?),
        tls: flag(&get("tls")),
    })
}

/// The tool named `kind` (`ping`, `route`, `lookup`, `connect`) from its
/// form's fields.
pub fn tool(kind: &str, get: &dyn Fn(&str) -> String) -> Result<Tool, Refusal> {
    match kind {
        "ping" => ping(get).map(Tool::Ping),
        "route" => route(get).map(Tool::Route),
        "lookup" => lookup(get).map(Tool::Lookup),
        "connect" => connect(get).map(Tool::Connect),
        _ => Err(not_allowed("TOOL")),
    }
}

/// A tool already built (from the protocol) held to the same rules.
pub fn again(t: &Tool) -> Result<Tool, Refusal> {
    let v = |s: &str| s.to_string();
    match t {
        Tool::Ping(p) => {
            let f = |k: &str| match k {
                "host" => v(&p.host),
                "family" => v(p.family.special()),
                "packets" => p.packets.to_string(),
                "length" => p.length.to_string(),
                "wait" => p.wait.to_string(),
                "local" => v(&p.local),
                _ => String::new(),
            };
            tool("ping", &f)
        }
        Tool::Route(r) => {
            let f = |k: &str| match k {
                "host" => v(&r.host),
                "family" => v(r.family.special()),
                "probe" => v(r.probe.special()),
                "hops" => r.max_hops.to_string(),
                "probes" => r.probes.to_string(),
                "wait" => r.wait.to_string(),
                "lookup" => v(if r.lookup { "*YES" } else { "*NO" }),
                _ => String::new(),
            };
            tool("route", &f)
        }
        Tool::Lookup(l) => {
            let f = |k: &str| match k {
                "name" => v(&l.name),
                "type" => v(&l.rtype),
                "server" => v(&l.server),
                "tcp" => v(if l.tcp { "1" } else { "" }),
                _ => String::new(),
            };
            tool("lookup", &f)
        }
        Tool::Connect(c) => {
            let f = |k: &str| match k {
                "host" => v(&c.host),
                "port" => c.port.to_string(),
                "timeout" => c.timeout.to_string(),
                "tls" => v(if c.tls { "1" } else { "" }),
                _ => String::new(),
            };
            tool("connect", &f)
        }
    }
}

/// A line description's name (`CFGOBJ`): up to ten characters, a
/// letter, `$`, `#` or `@` first.
pub fn line_name(v: &str) -> Result<String, Refusal> {
    let v = v.trim().to_ascii_uppercase();
    if v.is_empty() {
        return Err(required("CFGOBJ"));
    }
    let ok = v.len() <= 10
        && v.starts_with(|c: char| c.is_ascii_uppercase() || matches!(c, '$' | '#' | '@'))
        && v.chars().all(|c| {
            c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '$' | '#' | '@' | '_' | '.')
        });
    if ok { Ok(v) } else { Err(not_name("CFGOBJ")) }
}

/// A trace start's fields: `line`, `size`, `full` (`*WRAP` or
/// `*STOPTRC`).
pub fn trace_start(get: &dyn Fn(&str) -> String) -> Result<TraceStart, Refusal> {
    let size = get("size").trim().to_ascii_uppercase();
    let size = if size.is_empty() {
        "1M".to_string()
    } else if SIZES.contains(&size.as_str()) {
        size
    } else {
        return Err(not_allowed("MAXSTG"));
    };
    let wrap = match get("full").trim().to_ascii_uppercase().as_str() {
        "" | "*WRAP" => true,
        "*STOPTRC" => false,
        _ => return Err(not_allowed("TRCFULL")),
    };
    Ok(TraceStart {
        line: line_name(&get("line"))?,
        size,
        wrap,
    })
}

/// The connection list's filter: `port`, `remote`, `state`.
pub fn conn_filter(get: &dyn Fn(&str) -> String) -> Result<ConnFilter, Refusal> {
    let remote = get("remote").trim().to_string();
    let ok = remote.len() <= 45
        && remote
            .chars()
            .all(|c| c.is_ascii_hexdigit() || matches!(c, '.' | ':'));
    if !ok {
        return Err(not_allowed("RMTADR"));
    }
    let state = match get("state").trim() {
        "" | "all" => String::new(),
        s @ ("listen" | "cnn") => s.to_string(),
        _ => return Err(not_allowed("STATE")),
    };
    Ok(ConnFilter {
        port: small(number("LCLPORT", &get("port"), 0, 0, 65_535)?),
        remote,
        state,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> String + 'a {
        move |k| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| (*v).to_string())
                .unwrap_or_default()
        }
    }

    #[test]
    fn ping_defaults_and_limits() {
        let p = ping(&fields(&[("host", "router.example")])).unwrap();
        assert_eq!(p.packets, 5);
        assert_eq!(p.length, 256);
        let e = ping(&fields(&[("host", "x"), ("packets", "21")])).unwrap_err();
        assert_eq!((e.id.as_str(), e.data[0].as_str()), ("CPD0093", "NBRPKT"));
        let e = ping(&fields(&[("host", "")])).unwrap_err();
        assert_eq!(e.id, "CPD0015");
        let e = ping(&fields(&[("host", "a;rm -rf /")])).unwrap_err();
        assert_eq!(e.id, "CPD0084");
        let e = ping(&fields(&[("host", "x"), ("local", "here")])).unwrap_err();
        assert_eq!(e.data[0], "LCLINTNETA");
    }

    #[test]
    fn addresses_pass_names_are_kept_plain() {
        assert!(host("RMTSYS", "2001:db8::1").is_ok());
        assert!(host("RMTSYS", "fe80::1%eth0").is_err());
        assert!(host("RMTSYS", "-x").is_err());
        assert!(host("RMTSYS", "a..b").is_err());
        assert!(host("RMTSYS", &"a".repeat(256)).is_err());
    }

    #[test]
    fn lookup_of_an_address_is_ptr() {
        let l = lookup(&fields(&[("name", "10.0.10.1")])).unwrap();
        assert_eq!(l.rtype, "PTR");
        let e = lookup(&fields(&[("name", "x"), ("type", "AXFR")])).unwrap_err();
        assert_eq!(e.data[0], "TYPE");
    }

    #[test]
    fn connect_needs_a_port() {
        let e = connect(&fields(&[("host", "x")])).unwrap_err();
        assert_eq!((e.id.as_str(), e.data[0].as_str()), ("CPD0015", "RMTPORT"));
        let c = connect(&fields(&[("host", "x"), ("port", "443"), ("tls", "on")])).unwrap();
        assert!(c.tls);
    }

    #[test]
    fn trace_start_names_and_sizes() {
        let t = trace_start(&fields(&[("line", "ethlin01")])).unwrap();
        assert_eq!(
            t.command(),
            "STRCMNTRC CFGOBJ(ETHLIN01) CFGTYPE(*LIN) MAXSTG(1M) TRCFULL(*WRAP)"
        );
        assert!(trace_start(&fields(&[("line", "1BAD")])).is_err());
        assert!(trace_start(&fields(&[("line", "L"), ("size", "1G")])).is_err());
    }

    #[test]
    fn a_built_tool_is_checked_again() {
        let t = Tool::Ping(Ping {
            host: "x".into(),
            packets: 999,
            ..Ping::default()
        });
        assert_eq!(again(&t).unwrap_err().id, "CPD0093");
    }

    #[test]
    fn equivalent_commands() {
        let p = ping(&fields(&[("host", "router.example"), ("family", "*IP4")])).unwrap();
        assert_eq!(
            Tool::Ping(p).command(),
            "PING RMTSYS(ROUTER.EXAMPLE) ADRVERFMT(*IP4) PKTLEN(256) NBRPKT(5) WAITTIME(1)"
        );
        let r = route(&fields(&[("host", "10.0.0.1"), ("lookup", "*NO")])).unwrap();
        assert_eq!(
            Tool::Route(r).command(),
            "TRACEROUTE RMTSYS('10.0.0.1') RANGE(1 30) PROBES(3) WAITTIME(3) NAMELOOKUP(*NO) PROBEPCL(*ICMP)"
        );
    }
}
