// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `nsupdate [-dv] [-k keyfile] [-y [alg:]name:secret] [-t timeout] [-u
//! udptimeout] [-r retries] [file]` as BIND 9.16 runs it, over the
//! session in [`crate::dns::update`]: a script's lines, or lines typed
//! one at a time. Local mode (`-l`, a key the local server made) is
//! not offered.

use std::time::Duration;

use super::{Env, Run, key_of};
use crate::dns::update::{Flow, Session};

/// `nsupdate`'s options.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Opts {
    /// `-d`.
    pub debug: bool,
    /// `-y`.
    pub keyspec: Option<String>,
    /// `-k`.
    pub keyfile: Option<String>,
    /// `-t`: the whole time an update may take; 0 for no limit.
    pub limit: u32,
    /// `-u`: the time to wait for each UDP answer; 0 to work it out.
    pub interval: u32,
    /// `-r`: UDP retries.
    pub retries: u32,
    /// `-v`: TCP.
    pub tcp: bool,
}

/// A session with `o`'s settings; the error is printed.
pub fn session(env: &mut dyn Env, o: &Opts) -> Result<Session, String> {
    let servers = env.servers();
    let mut s = Session::new(servers.iter().map(std::net::SocketAddr::ip).collect());
    if let Some(first) = servers.first() {
        s.port = first.port();
    }
    s.debug = o.debug;
    s.tcp = o.tcp;
    s.key = key_of(env, o.keyspec.as_deref(), o.keyfile.as_deref())?;
    s.limit = Duration::from_secs(u64::from(o.limit));
    s.tries = o.retries + 1;
    s.timeout = if o.interval == 0 {
        // Worked out as BIND does: the whole time over the tries.
        let whole = if o.limit == 0 { 300 } else { o.limit };
        Duration::from_secs(u64::from((whole / s.tries).max(1)))
    } else {
        Duration::from_secs(u64::from(o.interval))
    };
    Ok(s)
}

/// Run a script: every line, then whatever is left is sent. Status 0,
/// 1 for a bad line, 2 for an update that failed.
pub fn run(env: &mut dyn Env, o: &Opts, script: &str) -> Run {
    let mut r = Run::default();
    let mut s = match session(env, o) {
        Ok(s) => s,
        Err(e) => {
            r.err = format!("{e}\n");
            r.status = 1;
            return r;
        }
    };
    let mut quit = false;
    for line in script.lines() {
        if s.line(line, &mut r.out) == Flow::Quit {
            quit = true;
            break;
        }
    }
    if !quit {
        s.line("", &mut r.out);
    }
    if s.failed {
        r.status = 2;
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dns::fixture::{Server, sample};
    use crate::dns::run::testenv::Fixed;
    use crate::dns::tsig::Key;

    #[test]
    fn signed_script() {
        let mut data = sample();
        data.update_key =
            Some(Key::from_spec("hmac-sha256:upd.example.test:c2VjcmV0c2VjcmV0").unwrap());
        let s = Server::start("127.0.0.1:0".parse().unwrap(), data).unwrap();
        let mut e = Fixed {
            servers: vec![s.addr],
            search: Vec::new(),
            files: Vec::new(),
        };
        let script = format!(
            "server {} {}\nzone example.test\nupdate add new.example.test 300 A 192.0.2.99\nsend\n",
            s.addr.ip(),
            s.addr.port()
        );
        let unsigned = run(&mut e, &Opts::default(), &script);
        assert_eq!(unsigned.status, 2, "{unsigned:?}");
        let o = Opts {
            keyspec: Some("hmac-sha256:upd.example.test:c2VjcmV0c2VjcmV0".into()),
            ..Opts::default()
        };
        let signed = run(&mut e, &o, &script);
        assert_eq!(signed.status, 0, "{signed:?}");
    }
}
