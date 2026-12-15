// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The tools run from an argument list as BIND 9.16 runs them: what
//! IBM's DNS commands do (their parameters map to the tools' options,
//! and the processing program builds the command line). The caller
//! gives the configured name servers and search list, the clock and
//! files through an [`Env`].
//!
//! - [`args`] splits the argument words and their options.
//! - [`dig`] runs `dig`, its batch file, `+trace` and `+nssearch`.
//! - [`host`] runs `host`.
//! - [`lookup`] runs `nslookup`, one name or a session line by line.
//! - [`nsupdate`] runs `nsupdate` over a script or line by line.

#![allow(clippy::many_single_char_names)] // r, o, q, x: run, options, query, exchange

use std::net::{IpAddr, SocketAddr};

use super::client::{self, ClientError, Exchange, Options};
use super::name::Name;
use super::tsig::Key;
use super::wire::Message;

pub mod args;
pub mod dig;
pub mod host;
pub mod lookup;
pub mod nsupdate;

/// What a run reaches outside itself.
pub trait Env {
    /// The configured name servers at their port.
    fn servers(&self) -> Vec<SocketAddr>;
    /// The configured search list (the domain name when there is none).
    fn search(&self) -> Vec<String>;
    /// Seconds since 1970 (signatures).
    fn now(&self) -> u64;
    /// The `;; WHEN:` text of the moment.
    fn when(&self) -> String;
    /// A file's text (a batch file, a key file); the error is shown.
    fn read(&mut self, path: &str) -> Result<String, String>;
    /// One exchange; the client's by default.
    fn exchange(&mut self, query: &[u8], o: &Options) -> Result<Exchange, ClientError> {
        client::exchange(query, o)
    }
}

/// What a run printed and its exit status (BIND's: 0 done, 1 usage
/// or not found, 9 no answer, 10 internal).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    /// Standard output.
    pub out: String,
    /// Standard error.
    pub err: String,
    /// The status.
    pub status: i32,
}

impl Run {
    /// A usage error: the text on standard error, status 1.
    #[must_use]
    pub fn usage(text: &str) -> Self {
        Self {
            out: String::new(),
            err: format!("{text}\n"),
            status: 1,
        }
    }
}

/// A server given by address or by name (looked up through the
/// configured servers); every address it has.
pub fn server_addrs(env: &mut dyn Env, s: &str, port: u16, v4: bool, v6: bool) -> Vec<SocketAddr> {
    let fits = |a: &IpAddr| (!v4 || a.is_ipv4()) && (!v6 || a.is_ipv6());
    if let Ok(a) = s.parse::<IpAddr>() {
        return vec![SocketAddr::new(a, port)];
    }
    let mut found = Vec::new();
    let o = Options {
        servers: env.servers(),
        ..Options::default()
    };
    for t in [super::types::rtype::A, super::types::rtype::AAAA] {
        let Ok(n) = Name::parse(s) else {
            return found;
        };
        let q = Message::query(client::new_id(), n, t, super::types::class::IN, true);
        let Ok(bytes) = q.encode() else {
            continue;
        };
        if let Ok(x) = env.exchange(&bytes, &o) {
            for r in &x.answer.answers {
                let a = match &r.data {
                    super::wire::Rdata::A(a) => IpAddr::V4(*a),
                    super::wire::Rdata::Aaaa(a) => IpAddr::V6(*a),
                    _ => continue,
                };
                if fits(&a) {
                    found.push(SocketAddr::new(a, port));
                }
            }
        }
    }
    found
}

/// The configured servers (at `port` when one is given), kept to one
/// family when asked.
pub fn configured(env: &dyn Env, port: Option<u16>, v4: bool, v6: bool) -> Vec<SocketAddr> {
    env.servers()
        .into_iter()
        .filter(|a| (!v4 || a.is_ipv4()) && (!v6 || a.is_ipv6()))
        .map(|a| SocketAddr::new(a.ip(), port.unwrap_or(a.port())))
        .collect()
}

/// A key from `-y [alg:]name:secret` or a key file's text.
pub fn key_of(
    env: &mut dyn Env,
    spec: Option<&str>,
    file: Option<&str>,
) -> Result<Option<Key>, String> {
    if let Some(s) = spec {
        return Key::from_spec(s)
            .map(Some)
            .map_err(|e| format!("could not create key from {s}: {e}"));
    }
    if let Some(f) = file {
        let text = env.read(f)?;
        let base = f.rsplit('/').next().unwrap_or(f);
        return Key::from_file(&text, base)
            .map(Some)
            .map_err(|e| format!("could not read key from {f}: {e}"));
    }
    Ok(None)
}

#[cfg(test)]
pub(crate) mod testenv {
    //! An [`Env`] over the fixture server.

    use std::net::SocketAddr;

    use super::Env;

    /// The fixture at `addr` as the only configured server.
    pub struct Fixed {
        pub servers: Vec<SocketAddr>,
        pub search: Vec<String>,
        pub files: Vec<(String, String)>,
    }

    impl Env for Fixed {
        fn servers(&self) -> Vec<SocketAddr> {
            self.servers.clone()
        }
        fn search(&self) -> Vec<String> {
            self.search.clone()
        }
        fn now(&self) -> u64 {
            1_800_000_000
        }
        fn when(&self) -> String {
            "Tue Dec 15 12:00:00 UTC 2026".to_string()
        }
        fn read(&mut self, path: &str) -> Result<String, String> {
            self.files
                .iter()
                .find(|(p, _)| p == path)
                .map(|(_, t)| t.clone())
                .ok_or_else(|| format!("open: {path}: file not found"))
        }
    }
}
