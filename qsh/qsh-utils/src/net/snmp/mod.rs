// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The SNMP tools (docs/SNMP.md §16): `snmpget`, `snmpgetnext`,
//! `snmpwalk`, `snmpbulkwalk`, `snmpset` and `snmptrap`, with Net-SNMP's
//! option letters and output, over the `snmp` crate's client on the
//! job's own UDP sockets. QS/400 ships no MIB modules: objects are given
//! and shown in numbers. What QS/400 does not build (MIB files, debug
//! and logging options, other transports) is refused with a message and
//! status 1.

pub mod format;
pub mod get;
pub mod set;
pub mod trap;
pub mod values;
pub mod walk;

use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::time::Duration;

use qsh::sys::UtilCtx;
use snmp::Oid;
use snmp::client::{Client, ClientError, KeySource, Options, Security, UsmCredentials};
use snmp::msg::Version;
use snmp::pdu::ErrorStatus;
use snmp::usm::{AuthProtocol, EngineState, PrivProtocol, SecurityLevel};

use crate::common::complain;
use format::Out;

/// Exit status: a usage error, a time-out or a failure to send.
pub const FAIL: i32 = 1;
/// Exit status: the agent answered with an error status.
pub const PACKET: i32 = 2;

/// The options every tool takes that carry an argument.
const WITH_ARG: &str = "vculaAxXnEetrOCmMDLIPYZT3";
/// The options without one.
const FLAGS: &str = "dhHV";

/// What the command line gave.
#[derive(Debug, Clone, Default)]
pub struct Line {
    /// Every option, in order, with its argument (`-3m` as `3m`).
    pub opts: Vec<(String, String)>,
    /// The operands.
    pub operands: Vec<String>,
}

impl Line {
    /// The last argument of `-name`.
    #[must_use]
    pub fn value(&self, name: &str) -> Option<&str> {
        self.opts
            .iter()
            .rev()
            .find(|(o, _)| o == name)
            .map(|(_, v)| v.as_str())
    }

    /// Whether `-name` was given.
    #[must_use]
    pub fn has(&self, name: &str) -> bool {
        self.opts.iter().any(|(o, _)| o == name)
    }

    /// Every `-C` letter cluster, joined.
    #[must_use]
    pub fn app(&self) -> String {
        self.opts
            .iter()
            .filter(|(o, _)| o == "C")
            .map(|(_, v)| v.as_str())
            .collect()
    }
}

/// Parses the arguments as Net-SNMP's tools do: options anywhere before
/// `--`, an argument attached (`-v2c`) or next (`-v 2c`), `-3m KEY` and
/// its siblings with the letter attached.
///
/// # Errors
/// The message for an unknown option or a missing argument.
pub fn parse(args: &[String]) -> Result<Line, String> {
    let mut out = Line::default();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--" {
            out.operands.extend(args[i + 1..].iter().cloned());
            break;
        }
        let Some(body) = a.strip_prefix('-').filter(|b| !b.is_empty()) else {
            out.operands.push(a.clone());
            i += 1;
            continue;
        };
        let mut chars = body.chars();
        while let Some(c) = chars.next() {
            if FLAGS.contains(c) {
                out.opts.push((c.to_string(), String::new()));
                continue;
            }
            if !WITH_ARG.contains(c) {
                return Err(format!("Option -{c} is not valid."));
            }
            let mut rest: String = chars.collect();
            let mut name = c.to_string();
            if c == '3' {
                let Some(k) = rest.chars().next() else {
                    return Err("Option -3 needs a key letter: -3m, -3M, -3k or -3K.".into());
                };
                name.push(k);
                rest = rest[k.len_utf8()..].to_string();
            }
            let v = if rest.is_empty() {
                i += 1;
                args.get(i)
                    .cloned()
                    .ok_or_else(|| format!("Option -{name} needs an argument."))?
            } else {
                rest
            };
            out.opts.push((name, v));
            break;
        }
        i += 1;
    }
    Ok(out)
}

/// What the options refuse: Net-SNMP features QS/400 does not build.
#[must_use]
pub fn refused(l: &Line) -> Option<String> {
    for (o, v) in &l.opts {
        let why = match o.as_str() {
            "m" | "M" | "P" => {
                "MIB modules are not available; give objects as numeric OIDs".to_string()
            }
            "D" | "d" => "debug output is not available; use the communications trace".into(),
            "L" => "logging options are not available; messages go to standard error".into(),
            "I" => "input options are not available".into(),
            "Y" => "configuration directives are not available".into(),
            "Z" => "setting the engine's boots and time is not available".into(),
            "T" => "transport options are not available".into(),
            _ => continue,
        };
        let shown = if v.is_empty() {
            format!("-{o}")
        } else {
            format!("-{o} {v}")
        };
        return Some(format!("{shown}: {why}."));
    }
    None
}

/// A tool's run.
pub struct Tool<'c, 'a> {
    /// The context.
    pub cx: &'c UtilCtx<'a>,
    /// The tool's name.
    pub name: &'static str,
    /// Its usage text.
    pub usage: &'static str,
}

impl Tool<'_, '_> {
    /// Writes to standard output.
    pub fn say(&self, s: &str) {
        let _ = self.cx.out(s);
    }

    /// Reports `text`; status 1.
    pub fn fail(&self, text: &str) -> i32 {
        complain(self.cx, self.name, text);
        FAIL
    }

    /// Reports a usage error and the usage; status 1.
    pub fn bad_usage(&self, text: &str) -> i32 {
        complain(self.cx, self.name, text);
        let _ = self.cx.err(self.usage);
        FAIL
    }

    /// The common start: parse, refusals, `-h` and `-V`. `Err` is the
    /// status to return now.
    ///
    /// # Errors
    /// The status after a message, or 0 after help or the version.
    pub fn start(&self) -> Result<Line, i32> {
        let l = parse(&self.cx.argv[1..]).map_err(|e| self.bad_usage(&e))?;
        if l.has("h") || l.has("H") {
            let _ = self.cx.out(self.usage);
            return Err(0);
        }
        if l.has("V") {
            self.say(&format!(
                "{}: QS/400 SNMP tools, {}\n",
                self.name,
                release::full()
            ));
            return Err(0);
        }
        if let Some(r) = refused(&l) {
            return Err(self.fail(&r));
        }
        Ok(l)
    }

    /// The timeout message Net-SNMP's scripts look for.
    pub fn timeout(&self, agent: &str) -> i32 {
        let _ = self
            .cx
            .err(&format!("Timeout: No Response from {agent}.\n"));
        FAIL
    }

    /// Reports a client error; status 1.
    pub fn client_error(&self, agent: &str, e: &ClientError) -> i32 {
        match e {
            ClientError::Timeout => self.timeout(agent),
            e => self.fail(&e.to_string()),
        }
    }

    /// Reports an error status in an answer: Net-SNMP's three lines;
    /// status 2.
    pub fn packet_error(&self, status: i32, index: i32, asked: &[Oid]) -> i32 {
        let mut s = format!("Error in packet\nReason: {}\n", status_text(status));
        if let Some(o) = usize::try_from(index - 1).ok().and_then(|i| asked.get(i)) {
            s.push_str(&format!("Failed object: {}\n", format::oid(o)));
        }
        let _ = self.cx.err(&s);
        PACKET
    }
}

/// An error status as `(name) what it means`.
#[must_use]
pub fn status_text(status: i32) -> String {
    let (name, what) = match ErrorStatus::from_i32(status) {
        Some(ErrorStatus::NoError) => ("noError", "no error"),
        Some(ErrorStatus::TooBig) => ("tooBig", "the answer would be too large"),
        Some(ErrorStatus::NoSuchName) => ("noSuchName", "the agent has no such object"),
        Some(ErrorStatus::BadValue) => ("badValue", "the value is not right for the object"),
        Some(ErrorStatus::ReadOnly) => ("readOnly", "the object cannot be changed"),
        Some(ErrorStatus::GenErr) => ("genErr", "the agent failed"),
        Some(ErrorStatus::NoAccess) => ("noAccess", "the object is not accessible"),
        Some(ErrorStatus::WrongType) => ("wrongType", "the value has the wrong type"),
        Some(ErrorStatus::WrongLength) => ("wrongLength", "the value has the wrong length"),
        Some(ErrorStatus::WrongEncoding) => ("wrongEncoding", "the value is wrongly encoded"),
        Some(ErrorStatus::WrongValue) => ("wrongValue", "the value cannot be set"),
        Some(ErrorStatus::NoCreation) => ("noCreation", "the object cannot be created"),
        Some(ErrorStatus::InconsistentValue) => {
            ("inconsistentValue", "the value is not possible now")
        }
        Some(ErrorStatus::ResourceUnavailable) => {
            ("resourceUnavailable", "the agent lacks the resources")
        }
        Some(ErrorStatus::CommitFailed) => ("commitFailed", "the change could not be made"),
        Some(ErrorStatus::UndoFailed) => ("undoFailed", "the change could not be undone"),
        Some(ErrorStatus::AuthorizationError) => {
            ("authorizationError", "the request is not authorized")
        }
        Some(ErrorStatus::NotWritable) => ("notWritable", "the object cannot be written"),
        Some(ErrorStatus::InconsistentName) => {
            ("inconsistentName", "the object cannot be created now")
        }
        None => return format!("({status}) an unknown error status"),
    };
    format!("({name}) {what}")
}

/// An OID operand: numbers, with or without the leading dot; `iso` for
/// the first arc.
///
/// # Errors
/// The message for a name or a malformed OID.
pub fn oid(text: &str) -> Result<Oid, String> {
    let t = text.strip_prefix('.').unwrap_or(text);
    let t = match t.strip_prefix("iso") {
        Some(rest) if rest.is_empty() || rest.starts_with('.') => format!("1{rest}"),
        _ => t.to_string(),
    };
    if !t.is_empty()
        && t.split('.')
            .all(|a| !a.is_empty() && a.bytes().all(|b| b.is_ascii_digit()))
    {
        return t
            .parse::<Oid>()
            .map_err(|e| format!("{text}: not a valid object identifier ({e})."));
    }
    Err(format!(
        "{text}: Unknown Object Identifier (MIB names are not available; give the OID in numbers)."
    ))
}

/// The agent operand: `[udp:|udp6:]host[:port]`, `[v6]:port`.
///
/// # Errors
/// The message for another transport, a bad port or an unknown host.
pub fn agent(text: &str, default_port: u16) -> Result<SocketAddr, String> {
    let lower = text.to_ascii_lowercase();
    let (rest, v6) = if let Some(r) = ["udp6:", "udpv6:", "udpipv6:"]
        .iter()
        .find_map(|p| lower.starts_with(p).then(|| &text[p.len()..]))
    {
        (r, true)
    } else if lower.starts_with("udp:") {
        (&text[4..], false)
    } else if let Some((t, _)) = lower.split_once(':').filter(|(t, _)| {
        [
            "tcp", "tcp6", "tcpv6", "tcpipv6", "unix", "ipx", "aal5pvc", "dtlsudp", "tls",
            "tlstcp", "ssh",
        ]
        .contains(t)
    }) {
        return Err(format!(
            "{text}: the {t} transport is not available; QS/400's tools speak UDP."
        ));
    } else {
        (text, false)
    };
    let (host, port) = split_port(rest, v6).map_err(|e| format!("{text}: {e}"))?;
    let port = port.unwrap_or(default_port);
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, port));
    }
    let found = (host, port)
        .to_socket_addrs()
        .map_err(|_| format!("Unknown host ({host})"))?
        .find(|a| a.is_ipv6() == v6 || !v6)
        .ok_or_else(|| format!("Unknown host ({host})"))?;
    Ok(found)
}

fn split_port(s: &str, v6: bool) -> Result<(&str, Option<u16>), String> {
    let port = |p: &str| {
        p.parse::<u16>()
            .map_err(|_| format!("the port {p} is not valid"))
    };
    if let Some(r) = s.strip_prefix('[') {
        let (h, after) = r
            .split_once(']')
            .ok_or("an IPv6 address is not closed by ]")?;
        return match after.strip_prefix(':') {
            Some(p) => Ok((h, Some(port(p)?))),
            None if after.is_empty() => Ok((h, None)),
            None => Err("text follows the IPv6 address".into()),
        };
    }
    if v6 || s.parse::<IpAddr>().is_ok() {
        return Ok((s, None));
    }
    match s.rsplit_once(':') {
        Some((h, p)) => Ok((h, Some(port(p)?))),
        None => Ok((s, None)),
    }
}

/// Hex bytes, `0x` first or not.
///
/// # Errors
/// The message for a bad digit or an odd count.
pub fn hex(text: &str) -> Result<Vec<u8>, String> {
    let t = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .unwrap_or(text);
    let digits: Vec<u8> = t.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !digits.len().is_multiple_of(2) {
        return Err(format!("{text}: an odd number of hex digits."));
    }
    digits
        .chunks(2)
        .map(|p| {
            std::str::from_utf8(p)
                .ok()
                .and_then(|s| u8::from_str_radix(s, 16).ok())
                .ok_or_else(|| format!("{text}: not hex."))
        })
        .collect()
}

/// The session the options describe, before the agent is known.
#[derive(Debug, Clone)]
pub struct Session {
    /// How to speak.
    pub security: Security,
    /// Time-out and retries.
    pub options: Options,
    /// `-e`: the security engine (v3).
    pub engine: Option<Vec<u8>>,
    /// The output options.
    pub out: Out,
}

impl Session {
    /// The version.
    #[must_use]
    pub fn version(&self) -> Version {
        match &self.security {
            Security::Community { version, .. } => *version,
            Security::Usm { .. } => Version::V3,
        }
    }

    /// A client for `peer`; with `-e`, the engine taken as known.
    ///
    /// # Errors
    /// The client's error.
    pub fn client(&self, peer: SocketAddr) -> Result<Client, ClientError> {
        let mut c = Client::new(peer, self.security.clone(), self.options.clone())?;
        if let (Some(id), Security::Usm { .. }) = (&self.engine, &self.security) {
            c.assume_engine(&EngineState {
                id: id.clone(),
                boots: 0,
                time: 0,
            })?;
        }
        Ok(c)
    }
}

fn auth_protocol(s: &str) -> Option<AuthProtocol> {
    Some(match s.to_ascii_uppercase().as_str() {
        "MD5" => AuthProtocol::Md5,
        "SHA" | "SHA1" | "SHA-1" => AuthProtocol::Sha1,
        "SHA-224" | "SHA224" => AuthProtocol::Sha224,
        "SHA-256" | "SHA256" => AuthProtocol::Sha256,
        "SHA-384" | "SHA384" => AuthProtocol::Sha384,
        "SHA-512" | "SHA512" => AuthProtocol::Sha512,
        _ => return None,
    })
}

fn priv_protocol(s: &str) -> Option<PrivProtocol> {
    Some(match s.to_ascii_uppercase().as_str() {
        "DES" => PrivProtocol::Des,
        "AES" | "AES128" | "AES-128" => PrivProtocol::Aes128,
        "AES192" | "AES-192" => PrivProtocol::Aes192,
        "AES256" | "AES-256" => PrivProtocol::Aes256,
        _ => return None,
    })
}

fn level(s: &str) -> Option<SecurityLevel> {
    Some(match s.to_ascii_lowercase().as_str() {
        "noauthnopriv" | "1" | "nanp" => SecurityLevel::NoAuthNoPriv,
        "authnopriv" | "2" | "anp" => SecurityLevel::AuthNoPriv,
        "authpriv" | "3" | "ap" => SecurityLevel::AuthPriv,
        _ => return None,
    })
}

/// The session from the options: `-v` (3 when absent, as Net-SNMP),
/// `-c`, `-u`, `-l`, `-a`, `-A`, `-x`, `-X`, `-3m`/`-3M`/`-3k`/`-3K`,
/// `-n`, `-E`, `-e`, `-t`, `-r`, `-O`.
///
/// # Errors
/// The message for a bad option value.
pub fn session(l: &Line) -> Result<Session, String> {
    let mut options = Options::default();
    if let Some(t) = l.value("t") {
        let secs: f64 = t
            .parse()
            .ok()
            .filter(|s: &f64| *s > 0.0 && *s <= 3600.0)
            .ok_or_else(|| format!("The time-out {t} is not valid."))?;
        options.timeout = Duration::from_secs_f64(secs);
    }
    if let Some(r) = l.value("r") {
        options.retries = r
            .parse()
            .map_err(|_| format!("The retry count {r} is not valid."))?;
    }
    let out = Out::from_letters(
        &l.opts
            .iter()
            .filter(|(o, _)| o == "O")
            .map(|(_, v)| v.as_str())
            .collect::<String>(),
    )?;
    let version = match l.value("v").unwrap_or("3") {
        "1" => Version::V1,
        "2c" | "2C" => Version::V2c,
        "3" => Version::V3,
        v => return Err(format!("The version {v} is not valid; give 1, 2c or 3.")),
    };
    let engine = l.value("e").map(hex).transpose()?;
    if version != Version::V3 {
        let community = l
            .value("c")
            .ok_or("A community is needed for versions 1 and 2c (-c).")?;
        return Ok(Session {
            security: Security::Community {
                version,
                community: community.as_bytes().to_vec(),
            },
            options,
            engine: None,
            out,
        });
    }
    let name = l.value("u").ok_or("A user is needed for version 3 (-u).")?;
    let lvl = match l.value("l") {
        Some(s) => level(s).ok_or_else(|| format!("The security level {s} is not valid."))?,
        None => SecurityLevel::NoAuthNoPriv,
    };
    let ap = match l.value("a") {
        Some(s) => auth_protocol(s)
            .ok_or_else(|| format!("The authentication protocol {s} is not valid."))?,
        None => AuthProtocol::Md5,
    };
    let pp = match l.value("x") {
        Some(s) => {
            priv_protocol(s).ok_or_else(|| format!("The privacy protocol {s} is not valid."))?
        }
        None => PrivProtocol::Des,
    };
    let key =
        |pass: &str, master: &str, local: &str, what: &str| -> Result<Option<KeySource>, String> {
            if let Some(k) = l.value(local) {
                return Ok(Some(KeySource::Localized(hex(k)?)));
            }
            if let Some(k) = l.value(master) {
                return Ok(Some(KeySource::Master(hex(k)?)));
            }
            match l.value(pass) {
                Some(p) if p.len() < 8 => Err(format!(
                    "The {what} pass phrase is shorter than the USM's 8 characters."
                )),
                Some(p) => Ok(Some(KeySource::Password(p.as_bytes().to_vec()))),
                None => Ok(None),
            }
        };
    let auth = if lvl.auth() {
        let k = key("A", "3m", "3k", "authentication")?
            .ok_or("The security level needs an authentication pass phrase (-A).")?;
        Some((ap, k))
    } else {
        None
    };
    let privacy = if lvl.privacy() {
        let k = key("X", "3M", "3K", "privacy")?
            .ok_or("The security level needs a privacy pass phrase (-X).")?;
        Some((pp, k))
    } else {
        None
    };
    Ok(Session {
        security: Security::Usm {
            user: UsmCredentials {
                name: name.as_bytes().to_vec(),
                auth,
                privacy,
            },
            level: lvl,
            context_name: l.value("n").unwrap_or("").as_bytes().to_vec(),
            context_engine_id: l.value("E").map(hex).transpose()?,
        },
        options,
        engine,
        out,
    })
}

/// The common setup of a request tool: the line, the session, the agent
/// and its client. `Err` is the status to return.
///
/// # Errors
/// The status after a message.
pub fn setup(t: &Tool<'_, '_>, default_port: u16) -> Result<(Line, Session, String, Client), i32> {
    let l = t.start()?;
    let s = session(&l).map_err(|e| t.bad_usage(&e))?;
    let Some(a) = l.operands.first().cloned() else {
        return Err(t.bad_usage("No agent was given."));
    };
    let peer = agent(&a, default_port).map_err(|e| t.fail(&e))?;
    let c = s.client(peer).map_err(|e| t.client_error(&a, &e))?;
    Ok((l, s, a, c))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn options_attached_next_and_anywhere() {
        let l = parse(&v(&[
            "-v2c", "host", "-c", "public", "-On", "-3m", "0a0b", "1.3",
        ]))
        .unwrap();
        assert_eq!(l.value("v"), Some("2c"));
        assert_eq!(l.value("c"), Some("public"));
        assert_eq!(l.value("O"), Some("n"));
        assert_eq!(l.value("3m"), Some("0a0b"));
        assert_eq!(l.operands, ["host", "1.3"]);
        assert!(parse(&v(&["-q"])).is_err());
        assert!(parse(&v(&["-c"])).is_err());
        let l = parse(&v(&["host", "--", "-5"])).unwrap();
        assert_eq!(l.operands, ["host", "-5"]);
        assert!(
            refused(&parse(&v(&["-m", "ALL"])).unwrap())
                .unwrap()
                .contains("MIB")
        );
    }

    #[test]
    fn agents_and_oids() {
        assert_eq!(
            agent("127.0.0.1", 161).unwrap(),
            "127.0.0.1:161".parse().unwrap()
        );
        assert_eq!(
            agent("udp:127.0.0.1:1161", 161).unwrap(),
            "127.0.0.1:1161".parse().unwrap()
        );
        assert_eq!(agent("[::1]:9", 161).unwrap(), "[::1]:9".parse().unwrap());
        assert_eq!(
            agent("udp6:::1", 162).unwrap(),
            "[::1]:162".parse().unwrap()
        );
        assert_eq!(agent("::1", 161).unwrap(), "[::1]:161".parse().unwrap());
        assert!(agent("tcp:host:161", 161).unwrap_err().contains("tcp"));
        assert!(agent("127.0.0.1:x", 161).is_err());
        assert_eq!(oid(".1.3.6.1").unwrap().to_string(), "1.3.6.1");
        assert_eq!(oid("iso.3.6").unwrap().to_string(), "1.3.6");
        assert!(
            oid("sysDescr.0")
                .unwrap_err()
                .contains("Unknown Object Identifier")
        );
        assert!(oid("1..3").is_err());
        assert_eq!(hex("0x80001F88").unwrap(), [0x80, 0x00, 0x1f, 0x88]);
        assert!(hex("abc").is_err());
    }

    #[test]
    fn sessions() {
        let s = session(&parse(&v(&["-v", "1", "-c", "x"])).unwrap()).unwrap();
        assert_eq!(s.version(), Version::V1);
        assert!(
            session(&parse(&v(&["-v", "2c"])).unwrap())
                .unwrap_err()
                .contains("-c")
        );
        assert!(
            session(&parse(&v(&[])).unwrap())
                .unwrap_err()
                .contains("-u")
        );
        let s = session(
            &parse(&v(&[
                "-u",
                "u",
                "-l",
                "authPriv",
                "-a",
                "SHA",
                "-A",
                "longenough",
                "-x",
                "AES",
                "-X",
                "longenough2",
            ]))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(s.version(), Version::V3);
        assert!(
            session(&parse(&v(&["-u", "u", "-l", "authNoPriv", "-A", "short"])).unwrap()).is_err()
        );
        assert!(session(&parse(&v(&["-u", "u", "-l", "authNoPriv"])).unwrap()).is_err());
        assert!(session(&parse(&v(&["-v", "4"])).unwrap()).is_err());
        assert!(session(&parse(&v(&["-u", "u", "-t", "0"])).unwrap()).is_err());
    }
}
