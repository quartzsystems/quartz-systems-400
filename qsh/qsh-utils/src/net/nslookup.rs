// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `nslookup [-option ...] [name | -] [server]`: ask the name server.
//! With a name it answers and ends; without one it reads commands from
//! standard input (`name [server]`, `server name`, `set type=x`, `set
//! all`, `exit`). The session is the DNS engine's (`nettools::dns::
//! nslookup`) in QSH's wording, asking through the system's resolver.

use nettools::dns::dig::Style;
use nettools::dns::nslookup::{Ask, Flow, Settings, command, lookup, use_server};
use nettools::dns::types::rtype;
use qsh::sys::UtilCtx;

use super::dns::Resolver;
use crate::common::complain;
use crate::common::io::{Lines, Out, stdin};

const NAME: &str = "nslookup";

/// Run `nslookup`.
pub fn run(cx: &mut UtilCtx<'_>) -> i32 {
    let mut st = Settings::new(Style::Fixed);
    let mut ops: Vec<String> = Vec::new();
    let mut interactive_dash = false;
    for a in &cx.argv[1..] {
        if a == "-" {
            interactive_dash = true;
        } else if let Some(opt) = a.strip_prefix('-') {
            if let Err(msg) = st.set_option(opt) {
                complain(cx, NAME, &msg);
                return 2;
            }
        } else {
            ops.push(a.clone());
        }
    }
    let mut out = Out::stdout(cx);
    let server_op = if interactive_dash {
        ops.first()
    } else {
        ops.get(1)
    };
    if let Some(s) = server_op
        && let Err(msg) = use_server(&mut Resolver { cx }, &mut st, s)
    {
        complain(cx, NAME, &msg);
        return 1;
    }
    let status = match ops.first() {
        Some(name) if !interactive_dash => {
            let mut text = String::new();
            let r = lookup(&mut Resolver { cx }, &mut text, &st, name);
            out.text(&text);
            match r {
                Ok(status) => status,
                Err(e) => {
                    complain(cx, NAME, &e);
                    1
                }
            }
        }
        _ => interactive(cx, &mut out, &mut st),
    };
    out.finish(cx, NAME, status)
}

/// The configured server: the one that answers a question for the root.
fn default_server(ask: &mut dyn Ask) -> String {
    let st = Settings::new(Style::Fixed);
    ask.ask(".", rtype::NS, None, &st)
        .map(|a| a.server)
        .unwrap_or_default()
}

fn interactive(cx: &UtilCtx<'_>, out: &mut Out, st: &mut Settings) -> i32 {
    let mut lines = Lines::new(stdin(cx));
    loop {
        out.text("> ");
        out.flush();
        let Ok(Some((line, _))) = lines.next_text() else {
            out.text("\n");
            return 0;
        };
        let line = String::from_utf8_lossy(&line).into_owned();
        let mut text = String::new();
        let mut err = String::new();
        let flow = command(
            &mut Resolver { cx },
            &mut text,
            &mut err,
            st,
            &line,
            &default_server,
        );
        out.text(&text);
        if !err.is_empty() {
            complain(cx, NAME, err.trim_end());
        }
        if flow == Flow::Exit {
            return 0;
        }
    }
}
