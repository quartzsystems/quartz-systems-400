// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The command line: what `main` runs, callable from the tests.

use std::io::Write;
use std::time::{Duration, Instant};

use crate::client::send::{self, Notice};
use crate::client::{How, Session, resolve, walk};
use crate::notify::Receiver;
use crate::scenarios::{self, Ctx};
use crate::structure::Structure;
use crate::target::{Command, Target, USAGE};
use crate::usm::{User, user};
use crate::wire::{Oid, Pdu, Value, Version, status};
use crate::{Error, bench};

/// The exit code of a usage error.
pub const USAGE_EXIT: i32 = 101;

/// Runs the command line `args` (after the program name) with `env`,
/// printing to `out`: the exit code.
pub fn run(args: &[String], env: &dyn Fn(&str) -> Option<String>, out: &mut dyn Write) -> i32 {
    let t = match Target::from_args(args, env) {
        Ok(t) => t,
        Err(e) => {
            let _ = writeln!(out, "{e}\n{USAGE}");
            return USAGE_EXIT;
        }
    };
    match dispatch(&t, out) {
        Ok(code) => code,
        Err(Error::Usage(e)) => {
            let _ = writeln!(out, "{e}\n{USAGE}");
            USAGE_EXIT
        }
        Err(e) => {
            let _ = writeln!(out, "error: {e}");
            1
        }
    }
}

/// A session as the command line describes it.
pub fn session(t: &Target) -> Result<Session, Error> {
    let peer = resolve(t.host.as_deref().unwrap_or_default(), 161)?;
    let mut s = match t.version {
        Version::V3 => {
            let u = t
                .single_user()
                .ok_or_else(|| Error::Usage("-v 3 needs --users".into()))?;
            let mut s = Session::v3(peer, u.clone(), t.timeout)?;
            if let Some(l) = t.level {
                s.v3_state()?.level = l;
            }
            s
        }
        v => Session::community(peer, v, &t.community, t.timeout)?,
    };
    s.retries = t.retries;
    Ok(s)
}

fn print_pdu(out: &mut dyn Write, p: &Pdu) -> i32 {
    for (o, v) in &p.varbinds {
        let _ = writeln!(out, "{o} = {v}");
    }
    if p.error_status == 0 {
        0
    } else {
        let _ = writeln!(
            out,
            "error: {} at {}",
            status::name(p.error_status),
            p.error_index
        );
        1
    }
}

fn oids(t: &Target) -> Result<Vec<Oid>, Error> {
    if t.args.is_empty() {
        return Err(Error::Usage("no OID".into()));
    }
    t.args.iter().map(|a| Oid::parse(a)).collect()
}

fn triples(args: &[String]) -> Result<Vec<(Oid, Value)>, Error> {
    if !args.len().is_multiple_of(3) {
        return Err(Error::Usage("bindings are OID TYPE VALUE".into()));
    }
    args.chunks(3)
        .map(|c| Ok((Oid::parse(&c[0])?, Value::parse(&c[1], &c[2])?)))
        .collect()
}

/// The `ADDUSRSNMP` command that makes `u` on the agent.
pub fn add_usr_snmp(u: &User) -> String {
    use std::fmt::Write as _;
    let mut cl = format!(
        "ADDUSRSNMP USRNAME({}) AUTPCL({})",
        u.name,
        u.auth.cl_value()
    );
    if !u.auth_pw.is_empty() {
        let _ = write!(cl, " AUTPWD('{}')", u.auth_pw);
    }
    let _ = write!(cl, " PVYPCL({})", u.privacy.cl_value());
    if !u.priv_pw.is_empty() {
        let _ = write!(cl, " PVYPWD('{}')", u.priv_pw);
    }
    cl
}

fn dispatch(t: &Target, out: &mut dyn Write) -> Result<i32, Error> {
    match t.command {
        Command::List => {
            for n in scenarios::names() {
                writeln!(out, "{n}")?;
            }
            Ok(0)
        }
        Command::Users => {
            for u in user::matrix() {
                writeln!(out, "{}", add_usr_snmp(&u))?;
            }
            Ok(0)
        }
        Command::Run => {
            let c = Ctx::new(t.clone())?;
            let rep = scenarios::run(&c);
            write!(out, "{rep}")?;
            Ok(i32::try_from(rep.failures().len().min(100)).unwrap_or(100))
        }
        Command::Get => Ok(print_pdu(out, &session(t)?.get(&oids(t)?)?)),
        Command::GetNext => Ok(print_pdu(out, &session(t)?.get_next(&oids(t)?)?)),
        Command::GetBulk => Ok(print_pdu(
            out,
            &session(t)?.get_bulk(t.non_repeaters, t.max_repetitions, &oids(t)?)?,
        )),
        Command::Set => Ok(print_pdu(out, &session(t)?.set(triples(&t.args)?)?)),
        Command::Walk | Command::BulkWalk => {
            let root = match t.args.first() {
                Some(a) => Oid::parse(a)?,
                None => t.root.clone(),
            };
            let how = if t.command == Command::Walk {
                How::Next
            } else {
                How::Bulk(t.max_reps)
            };
            let w = walk(&mut session(t)?, &root, how)?;
            for (o, v) in &w.rows {
                writeln!(out, "{o} = {v}")?;
            }
            Ok(0)
        }
        Command::Record => {
            let w = walk(&mut session(t)?, &t.root, How::Bulk(t.max_reps))?;
            let mut st = Structure::default();
            st.add(&w.rows);
            let text = st.to_text(&format!(
                "root {}, {} objects walked, {} in the structure",
                t.root,
                w.rows.len(),
                st.objects.len()
            ));
            match &t.out {
                Some(p) => {
                    std::fs::write(p, &text)?;
                    writeln!(
                        out,
                        "{} objects written to {}",
                        st.objects.len(),
                        p.display()
                    )?;
                }
                None => write!(out, "{text}")?,
            }
            Ok(0)
        }
        Command::Bench => {
            for l in bench::run(&mut session(t)?, t.requests, &t.root, t.max_reps)? {
                writeln!(out, "{l}")?;
            }
            Ok(0)
        }
        Command::Listen => listen(t, out),
        Command::Trap | Command::Inform => {
            let trap_oid = t
                .trap_oid
                .clone()
                .ok_or_else(|| Error::Usage("no --trap-oid".into()))?;
            let n = Notice {
                trap_oid,
                uptime: t.uptime,
                varbinds: triples(&t.args)?,
            };
            let mut s = session(t)?;
            if t.command == Command::Trap {
                send::trap(&mut s, &n, &t.engine_id)?;
                writeln!(out, "sent")?;
                Ok(0)
            } else {
                let p = send::inform(&mut s, &n)?;
                writeln!(out, "acknowledged")?;
                Ok(print_pdu(out, &p))
            }
        }
    }
}

fn listen(t: &Target, out: &mut dyn Write) -> Result<i32, Error> {
    let addr = ([0, 0, 0, 0], t.trap_port).into();
    let mut r = Receiver::bind(addr, t.users.clone())?;
    writeln!(out, "listening on {}", r.local_addr()?)?;
    let end = t.secs.map(|s| Instant::now() + Duration::from_secs(s));
    let mut n = 0usize;
    loop {
        if t.count.is_some_and(|c| n >= c) {
            return Ok(0);
        }
        let wait = match end {
            Some(e) => e.saturating_duration_since(Instant::now()),
            None => Duration::from_secs(3600),
        };
        if wait.is_zero() {
            return Ok(0);
        }
        if let Some(x) = r.recv(wait)? {
            n += 1;
            writeln!(out, "{}", x.line())?;
            for (o, v) in &x.varbinds {
                writeln!(out, "  {o} = {v}")?;
            }
            out.flush()?;
        }
        for d in r.dropped.drain(..) {
            writeln!(out, "dropped {d}")?;
        }
    }
}
