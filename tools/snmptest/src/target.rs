// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The command line: what to do, against which agent, as whom.

use std::path::PathBuf;
use std::time::Duration;

use crate::Error;
use crate::usm::{Level, User, user};
use crate::wire::{Oid, Version};

/// The usage text.
pub const USAGE: &str = "\
usage: snmptest run --target HOST[:PORT] [options]        the scenarios
       snmptest get|getnext|getbulk|walk|bulkwalk --target HOST[:PORT] [options] OID...
       snmptest set --target HOST[:PORT] [options] OID TYPE VALUE...  (TYPE s x i u c t o a C)
       snmptest record --target HOST[:PORT] --out FILE [--root OID] [options]
       snmptest bench --target HOST[:PORT] [--requests N] [options]
       snmptest listen [--trap-port N] [--secs N] [--count N] [options]
       snmptest trap|inform --target HOST[:PORT] --trap-oid OID [options] [OID TYPE VALUE...]
       snmptest users        the v3 users of `--users matrix`, as ADDUSRSNMP commands
       snmptest --list       every scenario and its suite
options:
  --target HOST[:PORT]  the agent (port 161; IPv6 as [ADDR]:PORT)
  --agent-port N  the agent's own UDP port, when the target's is forwarded to it
  -v 1|2c|3 (2c)  -c COMMUNITY (public)  --write-community C
  --users U,U...  v3 users NAME[:AUTH:AUTHPW[:PRIV:PRIVPW]] (also SNMPTEST_USERS);
                  AUTH md5 sha sha224 sha256 sha384 sha512, PRIV des aes aes192 aes256;
                  `matrix` adds every pair `snmptest users` lists
  -u NAME         the user of a single request or of the set suite (default the first)
  -l LEVEL        noAuthNoPriv, authNoPriv or authPriv (default the user's)
  --timeout SECS (2)  --retries N (1)
  --suite read,errors,v3,set,traps,structure (default all)  --only A,B  --skip A,B
  --no-v1         the agent does not take v1 (v1 checks skip)
  --max-size N (484)    msgMaxSize of the tooBig checks
  --max-reps N (25)     repetitions of bulk walks; -N N -M N a getbulk's non-repeaters
                        and max-repetitions (0, 10)
  --trap-port N (162)   --trap-wait SECS (30)
  --expect-traps coldStart,warmStart,linkDown,linkUp,authenticationFailure,inform
                        (default authenticationFailure, which the suite causes)
  --record FILE   the structure suite's recorded walk  --ignore OID,...  --root OID (1.3.6.1)
  --out FILE      record's output  --requests N (2000) bench's GETs  --secs N  --count N
  --trap-oid OID  --uptime N  --engine-id HEX  (traps sent)";

/// What to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// The scenarios.
    Run,
    /// `GetRequest`.
    Get,
    /// `GetNextRequest`.
    GetNext,
    /// `GetBulkRequest`.
    GetBulk,
    /// `SetRequest`.
    Set,
    /// A walk by `GetNext`.
    Walk,
    /// A walk by `GetBulk`.
    BulkWalk,
    /// A structure record.
    Record,
    /// Timings.
    Bench,
    /// Receive notifications.
    Listen,
    /// Send a trap.
    Trap,
    /// Send an inform.
    Inform,
    /// The matrix users.
    Users,
    /// The scenarios' names.
    List,
}

/// A group of scenarios.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suite {
    /// Reads of the standard MIBs.
    Read,
    /// Errors and what the agent counts of them.
    Errors,
    /// v3 and the USM.
    V3,
    /// Sets.
    Set,
    /// Notifications from the agent.
    Traps,
    /// A walk's structure against a record.
    Structure,
}

impl Suite {
    /// Every suite.
    pub const ALL: [Suite; 6] = [
        Suite::Read,
        Suite::Errors,
        Suite::V3,
        Suite::Set,
        Suite::Traps,
        Suite::Structure,
    ];

    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Suite::Read => "read",
            Suite::Errors => "errors",
            Suite::V3 => "v3",
            Suite::Set => "set",
            Suite::Traps => "traps",
            Suite::Structure => "structure",
        }
    }

    fn parse(s: &str) -> Result<Suite, Error> {
        Suite::ALL
            .into_iter()
            .find(|x| x.name() == s)
            .ok_or_else(|| Error::Usage(format!("no suite {s}")))
    }
}

/// Everything the command line says.
#[derive(Clone, Debug)]
pub struct Target {
    /// What to do.
    pub command: Command,
    /// The agent, `HOST[:PORT]`.
    pub host: Option<String>,
    /// The agent's own UDP port when it differs from the target's (a
    /// forwarded port).
    pub agent_port: Option<u16>,
    /// The version of single requests.
    pub version: Version,
    /// The community.
    pub community: String,
    /// A community with write access.
    pub write_community: Option<String>,
    /// The v3 users.
    pub users: Vec<User>,
    /// The user of single requests and the set suite.
    pub user: Option<String>,
    /// The level of single requests.
    pub level: Option<Level>,
    /// Per answer.
    pub timeout: Duration,
    /// Retries per request.
    pub retries: u32,
    /// The suites to run.
    pub suites: Vec<Suite>,
    /// Only these scenarios.
    pub only: Vec<String>,
    /// Scenarios left out, each with `skip`.
    pub skip: Vec<String>,
    /// Whether the agent takes v1.
    pub v1: bool,
    /// `msgMaxSize` of the tooBig checks.
    pub max_size: i64,
    /// Repetitions of bulk walks.
    pub max_reps: i64,
    /// A getbulk's non-repeaters.
    pub non_repeaters: i64,
    /// A getbulk's max-repetitions.
    pub max_repetitions: i64,
    /// The notification port.
    pub trap_port: u16,
    /// How long the traps suite waits.
    pub trap_wait: Duration,
    /// The notifications the traps suite waits for.
    pub expect_traps: Vec<String>,
    /// The structure record to compare with.
    pub record: Option<PathBuf>,
    /// Subtrees left out of the structure comparison.
    pub ignore: Vec<Oid>,
    /// The record's root.
    pub root: Oid,
    /// An output file.
    pub out: Option<PathBuf>,
    /// The bench's GETs.
    pub requests: u32,
    /// `listen`: how long.
    pub secs: Option<u64>,
    /// `listen`: how many.
    pub count: Option<usize>,
    /// A notification's OID.
    pub trap_oid: Option<Oid>,
    /// A notification's `sysUpTime`.
    pub uptime: u32,
    /// The engine ID of v3 traps sent.
    pub engine_id: Vec<u8>,
    /// Positional arguments (OIDs, set triples).
    pub args: Vec<String>,
}

impl Target {
    fn empty(command: Command) -> Target {
        Target {
            command,
            host: None,
            agent_port: None,
            version: Version::V2c,
            community: "public".into(),
            write_community: None,
            users: Vec::new(),
            user: None,
            level: None,
            timeout: Duration::from_secs(2),
            retries: 1,
            suites: Suite::ALL.to_vec(),
            only: Vec::new(),
            skip: Vec::new(),
            v1: true,
            max_size: 484,
            max_reps: 25,
            non_repeaters: 0,
            max_repetitions: 10,
            trap_port: 162,
            trap_wait: Duration::from_secs(30),
            expect_traps: vec!["authenticationFailure".into()],
            record: None,
            ignore: Vec::new(),
            root: Oid::new(&[1, 3, 6, 1]),
            out: None,
            requests: 2000,
            secs: None,
            count: None,
            trap_oid: None,
            uptime: 0,
            engine_id: b"\x80\x00\x7e\xd9\x04snmptest".to_vec(),
            args: Vec::new(),
        }
    }

    /// Parses the arguments after the program name; `env` gives
    /// `SNMPTEST_USERS`.
    pub fn from_args(
        args: &[String],
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Target, Error> {
        let mut it = args.iter();
        let first = it.next().ok_or_else(|| Error::Usage("no command".into()))?;
        let command = match first.as_str() {
            "run" => Command::Run,
            "get" => Command::Get,
            "getnext" => Command::GetNext,
            "getbulk" => Command::GetBulk,
            "set" => Command::Set,
            "walk" => Command::Walk,
            "bulkwalk" => Command::BulkWalk,
            "record" => Command::Record,
            "bench" => Command::Bench,
            "listen" => Command::Listen,
            "trap" => Command::Trap,
            "inform" => Command::Inform,
            "users" => Command::Users,
            "--list" | "list" => Command::List,
            other => return Err(Error::Usage(format!("no command {other}"))),
        };
        let mut t = Target::empty(command);
        if let Some(u) = env("SNMPTEST_USERS") {
            add_users(&mut t.users, &u)?;
        }
        while let Some(a) = it.next() {
            let mut val = || {
                it.next()
                    .cloned()
                    .ok_or_else(|| Error::Usage(format!("{a} needs a value")))
            };
            match a.as_str() {
                "--target" => t.host = Some(val()?),
                "--agent-port" => t.agent_port = Some(num(a, &val()?)?),
                "-v" | "--version" => t.version = Version::parse(&val()?)?,
                "-c" | "--community" => t.community = val()?,
                "--write-community" => t.write_community = Some(val()?),
                "--users" => add_users(&mut t.users, &val()?)?,
                "-u" | "--user" => t.user = Some(val()?),
                "-l" | "--level" => t.level = Some(parse_level(&val()?)?),
                "--timeout" => t.timeout = Duration::from_secs_f64(num(a, &val()?)?),
                "--retries" => t.retries = num(a, &val()?)?,
                "--suite" => {
                    t.suites = val()?
                        .split(',')
                        .map(Suite::parse)
                        .collect::<Result<_, _>>()?;
                }
                "--only" => t.only = val()?.split(',').map(str::to_string).collect(),
                "--skip" => t.skip = val()?.split(',').map(str::to_string).collect(),
                "--no-v1" => t.v1 = false,
                "--max-size" => t.max_size = num(a, &val()?)?,
                "--max-reps" => t.max_reps = num(a, &val()?)?,
                "-N" | "--non-repeaters" => t.non_repeaters = num(a, &val()?)?,
                "-M" | "--max-repetitions" => t.max_repetitions = num(a, &val()?)?,
                "--trap-port" => t.trap_port = num(a, &val()?)?,
                "--trap-wait" => t.trap_wait = Duration::from_secs_f64(num(a, &val()?)?),
                "--expect-traps" => {
                    t.expect_traps = val()?
                        .split(',')
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect();
                }
                "--record" => t.record = Some(val()?.into()),
                "--ignore" => {
                    for o in val()?.split(',') {
                        t.ignore.push(Oid::parse(o)?);
                    }
                }
                "--root" => t.root = Oid::parse(&val()?)?,
                "--out" => t.out = Some(val()?.into()),
                "--requests" => t.requests = num(a, &val()?)?,
                "--secs" => t.secs = Some(num(a, &val()?)?),
                "--count" => t.count = Some(num(a, &val()?)?),
                "--trap-oid" => t.trap_oid = Some(Oid::parse(&val()?)?),
                "--uptime" => t.uptime = num(a, &val()?)?,
                "--engine-id" => t.engine_id = unhex(&val()?)?,
                s if s.starts_with("--") => return Err(Error::Usage(format!("no option {s}"))),
                _ => t.args.push(a.clone()),
            }
        }
        for e in &t.expect_traps {
            let known =
                crate::wire::mib::GENERIC_TRAPS.iter().any(|(n, _)| n == e) || e == "inform";
            if !known {
                return Err(Error::Usage(format!("no notification {e} to expect")));
            }
        }
        let needs_host = !matches!(t.command, Command::Users | Command::List | Command::Listen);
        if needs_host && t.host.is_none() {
            return Err(Error::Usage("no --target".into()));
        }
        if let Some(u) = &t.user
            && !t.users.iter().any(|x| &x.name == u)
        {
            return Err(Error::Usage(format!("-u {u} is not in --users")));
        }
        Ok(t)
    }

    /// The user of single requests: `-u`, else the first of `--users`.
    pub fn single_user(&self) -> Option<&User> {
        match &self.user {
            Some(n) => self.users.iter().find(|u| &u.name == n),
            None => self.users.first(),
        }
    }
}

fn add_users(v: &mut Vec<User>, s: &str) -> Result<(), Error> {
    for spec in s.split(',').filter(|x| !x.is_empty()) {
        if spec == "matrix" {
            for u in user::matrix() {
                if !v.iter().any(|x| x.name == u.name) {
                    v.push(u);
                }
            }
        } else {
            let u = User::parse(spec)?;
            v.retain(|x| x.name != u.name);
            v.push(u);
        }
    }
    Ok(())
}

fn parse_level(s: &str) -> Result<Level, Error> {
    match s.to_ascii_lowercase().as_str() {
        "noauthnopriv" => Ok(Level::NoAuthNoPriv),
        "authnopriv" => Ok(Level::AuthNoPriv),
        "authpriv" => Ok(Level::AuthPriv),
        _ => Err(Error::Usage(format!("no level {s}"))),
    }
}

fn num<T: std::str::FromStr>(opt: &str, v: &str) -> Result<T, Error> {
    v.parse()
        .map_err(|_| Error::Usage(format!("{opt}: {v} is not a number")))
}

/// Hex digits (spaces and colons allowed) to bytes.
pub fn unhex(s: &str) -> Result<Vec<u8>, Error> {
    let h: String = s
        .trim_start_matches("0x")
        .chars()
        .filter(|c| !matches!(c, ' ' | ':'))
        .collect();
    if !h.len().is_multiple_of(2) || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(Error::Usage(format!("{s} is not hex")));
    }
    Ok((0..h.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0))
        .collect())
}

/// Bytes as hex.
pub fn hex(b: &[u8]) -> String {
    use std::fmt::Write as _;
    b.iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<Target, Error> {
        let v: Vec<String> = s.split_whitespace().map(str::to_string).collect();
        Target::from_args(&v, &|_| None)
    }

    #[test]
    fn reads_a_step_line() {
        let t = parse(
            "run --target 127.0.0.1:1161 --suite read,v3 --users matrix,X:sha:abcdefgh -u X --trap-port 1162 --expect-traps coldStart,inform",
        )
        .unwrap();
        assert_eq!(t.command, Command::Run);
        assert_eq!(t.suites, [Suite::Read, Suite::V3]);
        assert_eq!(t.users.len(), 32);
        assert_eq!(t.single_user().unwrap().name, "X");
        assert_eq!(t.trap_port, 1162);
        assert_eq!(t.expect_traps, ["coldStart", "inform"]);
    }

    #[test]
    fn refuses_bad_lines() {
        assert!(parse("run").is_err());
        assert!(parse("run --target h --suite nope").is_err());
        assert!(parse("run --target h --bogus").is_err());
        assert!(parse("run --target h -u nobody").is_err());
        assert!(parse("run --target h --expect-traps nothing").is_err());
        assert!(parse("frob").is_err());
        assert!(parse("users").is_ok());
        assert_eq!(unhex("80:00 7e").unwrap(), [0x80, 0, 0x7e]);
        assert!(unhex("8").is_err());
    }
}
