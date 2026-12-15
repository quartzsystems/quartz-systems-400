// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `/tcp/diag`: network diagnostics, seven sections on one page. Ping,
//! Trace route, DNS lookup and the Connection test post to
//! `/tcp/diag/run/<kind>`, which starts a run as the user and goes to
//! `/tcp/diag/run/<id>`: that page reloads itself while the run goes and
//! has Cancel (`/tcp/diag/run/<id>/cancel`). Each section shows its
//! latest run. Connections and listeners (`NETSTAT *CNN`) and the
//! neighbour table filter by query. The communications trace
//! (`STRCMNTRC`, `ENDCMNTRC`, `DLTCMNTRC`) posts to `/tcp/diag/trace`;
//! `/tcp/diag/trace/<line>/dump` downloads its dump (`DMPCMNTRC`); both
//! need `*SERVICE`. Every field is checked here before anything runs.

use std::fmt::Write as _;
use std::time::Instant;

use qsweb::frame::Page;
use qsweb::html::esc;
use qsweb::http::{Form, Response};
use qsweb::msg::{Kind, Message};
use qsweb::partials::{
    Button, Cell, Col, FilterField, List, Prop, PropGroup, buttons, checkbox, filter, form, grey,
    input, link, list_table, mono, props_table, select, status,
};

use super::GROUP;
use crate::env::netdiag::{self as nd, ConnFilter, Run, State, Tool, ToolKind, check};
use crate::env::{Need, Target};
use crate::routes::Rq;
use crate::routes::work::job_route;

/// The page's route.
const HOME: &str = "/tcp/diag";
/// The tree's item.
const ITEM: &str = "/tcp/diag";
/// Seconds between reloads of a running diagnostic.
const POLL: u32 = 2;
/// The trace sizes offered.
const SIZES: &[&str] = &[
    "128K", "256K", "512K", "1M", "2M", "4M", "8M", "16M", "32M", "64M",
];

/// Route `/tcp/diag/...`.
pub fn route(rq: &Rq<'_>, rest: &[&str]) -> Response {
    match rest {
        [] => main(rq, None, Vec::new()),
        ["run", kind] if ToolKind::of(kind).is_some() => {
            if rq.post() {
                start(rq, kind)
            } else {
                rq.redirect(HOME)
            }
        }
        ["run", id] => match id.parse() {
            Ok(n) => run(rq, n),
            Err(_) => rq.not_found(&format!("diagnostic {id}")),
        },
        ["run", id, "cancel"] => match id.parse() {
            Ok(n) => cancel(rq, n),
            Err(_) => rq.not_found(&format!("diagnostic {id}")),
        },
        ["trace"] => trace(rq),
        ["trace", line, "dump"] => dump(rq, line),
        _ => rq.not_found(&format!("page {}", rest.join("/"))),
    }
}

/// The posted form of a tool, to fill its section again.
struct Posted {
    kind: &'static str,
    form: Form,
}

/// A field of `kind`'s form: posted, or the default.
fn val(p: Option<&Posted>, kind: &str, name: &str, dft: &str) -> String {
    match p {
        Some(p) if p.kind == kind => p.form.str(name).to_string(),
        _ => dft.to_string(),
    }
}

/// A select of (value, label) pairs.
fn choice(name: &str, opts: &[(&str, &str)], chosen: &str) -> String {
    let mut s = format!("<select name=\"{}\">", esc(name));
    for (v, l) in opts {
        let sel = if *v == chosen { " selected" } else { "" };
        let _ = write!(s, "<option value=\"{}\"{sel}>{}</option>", esc(v), esc(l));
    }
    s.push_str("</select>");
    s
}

/// An input with a grey note after it.
fn field(name: &str, value: &str, size: u32, note: &str) -> String {
    if note.is_empty() {
        input(name, value, size)
    } else {
        format!("{} {}", input(name, value, size), grey(note))
    }
}

/// A run's state as a status word.
fn state(s: State) -> String {
    let good = match s {
        State::Running => None,
        State::Done => Some(true),
        State::Failed | State::Cancelled | State::TimedOut => Some(false),
    };
    status(s.word(), good)
}

/// Milliseconds as `1.25 s`.
fn secs(ms: u64) -> String {
    format!("{}.{:02} s", ms / 1000, (ms % 1000) / 10)
}

/// A run's messages as its job log would hold them.
fn log(r: &Run) -> String {
    if r.lines.is_empty() {
        return String::new();
    }
    let text: Vec<String> = r
        .lines
        .iter()
        .map(|l| {
            if l.id.is_empty() {
                l.text.clone()
            } else {
                format!("{:<8}{}", l.id, l.text)
            }
        })
        .collect();
    format!("<pre class=\"out\">{}\n</pre>", esc(&text.join("\n")))
}

/// A trace route's hops.
fn hops(r: &Run) -> String {
    let probes = r.hops.iter().map(|h| h.rtt.len()).max().unwrap_or(0);
    let mut cols = vec![Col::plain("Hop"), Col::plain("Address"), Col::plain("Name")];
    for i in 1..=probes {
        cols.push(Col::plain(&format!("Probe {i}")));
    }
    let rows = r
        .hops
        .iter()
        .map(|h| {
            let mut row = vec![
                Cell::num(&h.hop.to_string()),
                Cell::mono(if h.addr.is_empty() { "*" } else { &h.addr }),
                Cell::mono(&h.name),
            ];
            for i in 0..probes {
                row.push(Cell::num(h.rtt.get(i).map_or("", String::as_str)));
            }
            row
        })
        .collect();
    list_table(&List {
        cols,
        rows,
        empty: "No hop has answered yet.".into(),
        keep: Vec::new(),
    })
}

/// A run's facts as a properties table.
fn facts(rq: &Rq<'_>, r: &Run) -> String {
    if r.facts.is_empty() {
        return String::new();
    }
    let rows = r
        .facts
        .iter()
        .map(|f| Prop::new(&f.label, mono(&f.value)))
        .collect();
    props_table(rq.ctx.product, &[PropGroup { title: None, rows }], true)
}

/// What a run found, as its kind shows it.
fn result(rq: &Rq<'_>, r: &Run) -> String {
    let kind = r.tool.as_ref().map(Tool::kind);
    let mut s = String::new();
    match kind {
        Some(ToolKind::Route) => {
            s.push_str(&hops(r));
            s.push_str(&log(r));
        }
        Some(ToolKind::Lookup) => {
            if !r.text.is_empty() {
                let _ = write!(s, "<pre class=\"out\">{}\n</pre>", esc(&r.text.join("\n")));
            }
            s.push_str(&facts(rq, r));
            s.push_str(&log(r));
        }
        Some(ToolKind::Connect) => {
            s.push_str(&facts(rq, r));
            s.push_str(&log(r));
        }
        _ => s.push_str(&log(r)),
    }
    s
}

/// The run's route.
fn run_route(id: u32) -> String {
    format!("{HOME}/run/{id}")
}

/// The latest run of `kind`, under its section.
fn latest(rq: &Rq<'_>, runs: &[Run], kind: ToolKind) -> String {
    let Some(r) = runs
        .iter()
        .find(|r| r.tool.as_ref().is_some_and(|t| t.kind() == kind))
    else {
        return String::new();
    };
    let cmd = r.tool.as_ref().map(Tool::command).unwrap_or_default();
    format!(
        "<p class=\"small\">Last run: {} {} &nbsp; {} &nbsp; {}</p>{}",
        mono(&cmd),
        state(r.state),
        esc(&rq.when(r.started)),
        link(&rq.ctx.url(&run_route(r.id)), "Details"),
        result(rq, r)
    )
}

/// A tool's section: its form, then its latest run.
fn section(rq: &Rq<'_>, kind: ToolKind, rows: Vec<Prop>, note: &str, runs: &[Run]) -> String {
    let table = props_table(rq.ctx.product, &[PropGroup { title: None, rows }], true);
    let note = if note.is_empty() {
        String::new()
    } else {
        format!("<p class=\"small grey\">{}</p>", esc(note))
    };
    format!(
        "<h2>{}</h2>{note}{}{}",
        esc(kind.title()),
        form(
            &rq.ctx,
            &rq.ctx.url(&format!("{HOME}/run/{}", kind.name())),
            &format!("{table}\n{}", buttons(&[Button::new("run", "Run")]))
        ),
        latest(rq, runs, kind)
    )
}

fn ping_section(rq: &Rq<'_>, p: Option<&Posted>, runs: &[Run]) -> String {
    let l = check::LIMITS;
    let v = |n: &str, d: &str| val(p, "ping", n, d);
    let rows = vec![
        Prop::new("Remote system", input("host", &v("host", ""), 40)).required(),
        Prop::new(
            "Address version",
            choice(
                "family",
                &[("*CALC", "Either"), ("*IP4", "IPv4"), ("*IP6", "IPv6")],
                &v("family", "*CALC"),
            ),
        ),
        Prop::new(
            "Packets to send",
            field(
                "packets",
                &v("packets", "5"),
                4,
                &format!("1 to {}", l.packets),
            ),
        ),
        Prop::new(
            "Packet length",
            field(
                "length",
                &v("length", "256"),
                5,
                &format!("8 to {} bytes", l.length),
            ),
        ),
        Prop::new(
            "Wait for each reply",
            field(
                "wait",
                &v("wait", "1"),
                4,
                &format!("1 to {} seconds", l.ping_wait),
            ),
        ),
        Prop::new(
            "Local interface",
            field("local", &v("local", ""), 40, "blank for any"),
        ),
    ];
    section(rq, ToolKind::Ping, rows, "", runs)
}

fn route_section(rq: &Rq<'_>, p: Option<&Posted>, runs: &[Run]) -> String {
    let l = check::LIMITS;
    let v = |n: &str, d: &str| val(p, "route", n, d);
    let rows = vec![
        Prop::new("Remote system", input("host", &v("host", ""), 40)).required(),
        Prop::new(
            "Address version",
            choice(
                "family",
                &[("*CALC", "Either"), ("*IP4", "IPv4"), ("*IP6", "IPv6")],
                &v("family", "*CALC"),
            ),
        ),
        Prop::new(
            "Probe protocol",
            choice(
                "probe",
                &[("*ICMP", "ICMP"), ("*UDP", "UDP")],
                &v("probe", "*ICMP"),
            ),
        ),
        Prop::new(
            "Maximum hops",
            field("hops", &v("hops", "30"), 4, &format!("1 to {}", l.hops)),
        ),
        Prop::new(
            "Probes per hop",
            field(
                "probes",
                &v("probes", "3"),
                4,
                &format!("1 to {}", l.probes),
            ),
        ),
        Prop::new(
            "Wait for each probe",
            field(
                "wait",
                &v("wait", "3"),
                4,
                &format!("1 to {} seconds", l.probe_wait),
            ),
        ),
        Prop::new(
            "Look up names",
            choice(
                "lookup",
                &[("*YES", "Yes"), ("*NO", "No")],
                &v("lookup", "*YES"),
            ),
        ),
    ];
    section(rq, ToolKind::Route, rows, "", runs)
}

fn lookup_section(rq: &Rq<'_>, p: Option<&Posted>, runs: &[Run]) -> String {
    let v = |n: &str, d: &str| val(p, "lookup", n, d);
    let rows = vec![
        Prop::new("Name or address", input("name", &v("name", ""), 40)).required(),
        Prop::new(
            "Record type",
            select("type", check::RTYPES, &v("type", "A")),
        ),
        Prop::new(
            "Name server",
            field(
                "server",
                &v("server", ""),
                40,
                "blank for the configured ones",
            ),
        ),
        Prop::new(
            "Use TCP",
            checkbox(
                "tcp",
                p.is_some_and(|p| p.kind == "lookup" && p.form.has("tcp")),
            ),
        ),
    ];
    section(
        rq,
        ToolKind::Lookup,
        rows,
        "Record type PTR with an address finds its name.",
        runs,
    )
}

fn connect_section(rq: &Rq<'_>, p: Option<&Posted>, runs: &[Run]) -> String {
    let v = |n: &str, d: &str| val(p, "connect", n, d);
    let rows = vec![
        Prop::new("Remote system", input("host", &v("host", ""), 40)).required(),
        Prop::new("Port", field("port", &v("port", ""), 6, "1 to 65535")).required(),
        Prop::new(
            "Time-out",
            field(
                "timeout",
                &v("timeout", "10"),
                4,
                &format!("1 to {} seconds", check::LIMITS.connect_wait),
            ),
        ),
        Prop::new(
            "TLS handshake",
            checkbox(
                "tls",
                p.is_some_and(|p| p.kind == "connect" && p.form.has("tls")),
            ),
        ),
    ];
    section(
        rq,
        ToolKind::Connect,
        rows,
        "A QS/400 addition: opens a TCP connection to the port and, with TLS handshake checked, shows the protocol, the cipher suite and the server's certificate (shown, not checked).",
        runs,
    )
}

/// The state filter's words and the check's.
const STATES: &[(&str, &str)] = &[("All", ""), ("Listening", "listen"), ("Connected", "cnn")];

/// Connections and listeners, filtered by `?port=&remote=&state=`.
fn connections(rq: &Rq<'_>) -> (String, Option<Message>) {
    let q = rq.query();
    let shown = STATES
        .iter()
        .find(|(w, _)| *w == q.str("state"))
        .map_or("All", |(w, _)| *w);
    let fields = filter(
        &[
            FilterField::Text("Local port".into(), "port".into(), q.str("port").into(), 6),
            FilterField::Text(
                "Remote address".into(),
                "remote".into(),
                q.str("remote").into(),
                20,
            ),
            FilterField::Select(
                "State".into(),
                "state".into(),
                STATES.iter().map(|(w, _)| (*w).to_string()).collect(),
                shown.into(),
            ),
        ],
        true,
    );
    let state = STATES
        .iter()
        .find(|(w, _)| *w == shown)
        .map_or("", |(_, s)| *s);
    let get = |k: &str| match k {
        "state" => state.to_string(),
        _ => q.str(k).to_string(),
    };
    let (list, msg) = match check::conn_filter(&get)
        .and_then(|f: ConnFilter| rq.env().diag.connections(rq.user(), &f))
    {
        Ok(cs) => (cs, None),
        Err(e) => (Vec::new(), Some(nd::message(&e))),
    };
    let rows = list
        .iter()
        .map(|c| {
            let job = if c.job.is_empty() {
                Cell::mono("")
            } else {
                Cell::mono_html(link(
                    &rq.ctx.url(&format!("{}/general", job_route(&c.job))),
                    &c.job,
                ))
            };
            vec![
                Cell::mono(&c.protocol),
                Cell::mono(&c.local),
                Cell::num(&c.local_port),
                Cell::mono(&c.remote),
                Cell::num(&c.remote_port),
                Cell::text(&c.state),
                Cell::mono(&c.user),
                job,
                Cell::num(&c.idle),
            ]
        })
        .collect();
    let table = list_table(&List {
        cols: vec![
            Col::plain("Protocol"),
            Col::plain("Local address"),
            Col::plain("Local port"),
            Col::plain("Remote address"),
            Col::plain("Remote port"),
            Col::plain("State"),
            Col::plain("User"),
            Col::plain("Job"),
            Col::plain("Idle time"),
        ],
        rows,
        empty: "No connections match.".into(),
        keep: Vec::new(),
    });
    (
        format!("<h2>Connections and listeners</h2>{fields}{table}"),
        msg,
    )
}

/// The neighbour (ARP) table of `?line=`.
fn neighbours(rq: &Rq<'_>) -> (String, Option<Message>) {
    let d = &rq.env().diag;
    let lines = d.lines(rq.user()).unwrap_or_default();
    let chosen = rq.query().get("line").unwrap_or("*ALL").to_string();
    let mut opts = vec!["*ALL".to_string()];
    opts.extend(lines);
    let fields = filter(
        &[FilterField::Select(
            "Line".into(),
            "line".into(),
            opts,
            chosen.clone(),
        )],
        true,
    );
    let r = if chosen == "*ALL" {
        d.neighbours(rq.user(), "*ALL")
    } else {
        check::line_name(&chosen).and_then(|l| d.neighbours(rq.user(), &l))
    };
    let (list, msg) = match r {
        Ok(n) => (n, None),
        Err(e) => (Vec::new(), Some(nd::message(&e))),
    };
    let rows = list
        .iter()
        .map(|n| {
            vec![
                Cell::mono(&n.line),
                Cell::mono(&n.addr),
                Cell::mono(&n.mac),
                Cell::text(&n.state),
                Cell::text(&n.kind),
                Cell::num(&n.age.map(|a| a.to_string()).unwrap_or_default()),
            ]
        })
        .collect();
    let table = list_table(&List {
        cols: vec![
            Col::plain("Line"),
            Col::plain("Internet address"),
            Col::plain("Link address"),
            Col::plain("State"),
            Col::plain("Type"),
            Col::plain("Age (seconds)"),
        ],
        rows,
        empty: "No entries.".into(),
        keep: Vec::new(),
    });
    (format!("<h2>Neighbour table</h2>{fields}{table}"), msg)
}

/// The communications trace: for `*SERVICE` users its form and traces.
fn trace_section(rq: &Rq<'_>) -> String {
    let head = "<h2>Communications trace</h2>";
    if !rq.has(Need::Service) {
        return format!(
            "{head}<p class=\"small grey\">Starting, ending and downloading a communications trace (STRCMNTRC, ENDCMNTRC, DMPCMNTRC) needs *SERVICE special authority.</p>"
        );
    }
    let d = &rq.env().diag;
    let (traces, msg) = match d.traces(rq.user()) {
        Ok(t) => (t, None),
        Err(e) => (Vec::new(), Some(nd::message(&e))),
    };
    let lines = d.lines(rq.user()).unwrap_or_default();
    let rows = traces
        .iter()
        .map(|t| {
            vec![
                Cell::mono(&t.line),
                Cell::mono(&t.kind),
                Cell::text(&t.status),
                Cell::html(link(
                    &rq.ctx.url(&format!("{HOME}/trace/{}/dump", t.line)),
                    "Download",
                )),
            ]
        })
        .collect();
    let table = list_table(&List {
        cols: vec![
            Col::plain("Line"),
            Col::plain("Type"),
            Col::plain("Status"),
            Col::plain("Dump (pcap)"),
        ],
        rows,
        empty: "No communications traces.".into(),
        keep: Vec::new(),
    });
    let line_opts: Vec<&str> = lines.iter().map(String::as_str).collect();
    let props = props_table(
        rq.ctx.product,
        &[PropGroup {
            title: None,
            rows: vec![
                Prop::new("Line", select("line", &line_opts, "")).required(),
                Prop::new("Buffer size", select("size", SIZES, "1M")),
                Prop::new(
                    "When full",
                    choice(
                        "full",
                        &[("*WRAP", "Wrap"), ("*STOPTRC", "Stop the trace")],
                        "*WRAP",
                    ),
                ),
            ],
        }],
        true,
    );
    let f = form(
        &rq.ctx,
        &rq.ctx.url(&format!("{HOME}/trace")),
        &format!(
            "{props}\n{}",
            buttons(&[
                Button::new("start", "Start"),
                Button::new("end", "End"),
                Button::new("delete", "Delete"),
            ])
        ),
    );
    let warn = msg
        .map(|m| format!("<p class=\"small\">{} {}</p>", mono(&m.id), esc(&m.text)))
        .unwrap_or_default();
    format!("{head}{warn}{table}{f}")
}

/// `/tcp/diag`: the seven sections; `posted` refills a tool's form,
/// `messages` head the page.
fn main(rq: &Rq<'_>, posted: Option<&Posted>, mut messages: Vec<Message>) -> Response {
    let runs = rq.env().diag.runs(rq.user());
    let (cnn, m1) = connections(rq);
    let (nbr, m2) = neighbours(rq);
    messages.extend(m1);
    messages.extend(m2);
    let body = format!(
        "{}{}{}{}{cnn}{nbr}{}",
        ping_section(rq, posted, &runs),
        route_section(rq, posted, &runs),
        lookup_section(rq, posted, &runs),
        connect_section(rq, posted, &runs),
        trace_section(rq),
    );
    rq.page(Page {
        title: "Diagnostics".into(),
        crumb: vec![GROUP.into(), "Diagnostics".into()],
        h1: "Diagnostics".into(),
        desc: Some(
            "Network diagnostics (PING / TRACEROUTE / NSLOOKUP / DIG / NETSTAT). Each runs on this system as your user profile.".into(),
        ),
        messages,
        body,
        help: "netdiag".into(),
        nav: Some((GROUP, Some(ITEM))),
        ..Page::default()
    })
}

/// `POST /tcp/diag/run/<kind>`: check the form, start the run, follow it.
fn start(rq: &Rq<'_>, kind: &str) -> Response {
    let Some(k) = ToolKind::of(kind) else {
        return rq.redirect(HOME);
    };
    let f = rq.form();
    let posted = Posted {
        kind: k.name(),
        form: f.clone(),
    };
    let get = |n: &str| f.str(n).to_string();
    let tool = match check::tool(kind, &get) {
        Ok(t) => t,
        Err(e) => return main(rq, Some(&posted), vec![nd::message(&e)]),
    };
    let admitted = rq
        .nav
        .diag_starts
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .admit(&rq.session.id, Instant::now());
    if !admitted {
        let e = netdiag::jobs::too_fast(check::LIMITS.per_minute);
        return main(rq, Some(&posted), vec![nd::message(&e)]);
    }
    match rq.env().diag.start(rq.user(), &tool) {
        Ok(id) => rq.redirect(&run_route(id)),
        Err(e) => main(rq, Some(&posted), vec![nd::message(&e)]),
    }
}

/// The message a run ends with, for the message bar.
fn ending(r: &Run) -> Option<Message> {
    let last = r.lines.last()?;
    let kind = match r.state {
        State::Running | State::Done => return None,
        State::Failed => Kind::Error,
        State::Cancelled | State::TimedOut => Kind::Info,
    };
    Some(Message::new(kind, &last.id, &last.text))
}

/// `/tcp/diag/run/<id>`: the run; it reloads itself while it goes.
fn run(rq: &Rq<'_>, id: u32) -> Response {
    let r = match rq.env().diag.get(rq.user(), id) {
        Ok(r) => r,
        Err(e) => return rq.done(HOME, nd::message(&e)),
    };
    let (title, subject, cmd) = r.tool.as_ref().map_or_else(
        || ("Diagnostic", String::new(), String::new()),
        |t| (t.kind().title(), t.subject().to_string(), t.command()),
    );
    let going = r.state == State::Running;
    let rows = vec![
        Prop::new("Command", mono(&cmd)),
        Prop::new("Status", state(r.state)),
        Prop::new("Started", esc(&rq.when(r.started))),
        Prop::new("Elapsed", esc(&secs(r.elapsed_ms))),
    ];
    let mut body = props_table(rq.ctx.product, &[PropGroup { title: None, rows }], true);
    body.push_str(&result(rq, &r));
    if going {
        let _ = write!(
            body,
            "<p class=\"small grey\">This page reloads every {POLL} seconds until the diagnostic ends.</p>{}",
            form(
                &rq.ctx,
                &rq.ctx.url(&format!("{}/cancel", run_route(id))),
                &buttons(&[Button::new("cancel", "Cancel")])
            )
        );
    } else {
        let _ = write!(
            body,
            "<p>{}</p>",
            link(&rq.ctx.url(HOME), "Back to Diagnostics")
        );
    }
    let h1 = format!("{title}: {subject}");
    let crumb_item = format!("{title} {id}");
    rq.page(Page {
        title: h1.clone(),
        crumb: vec![GROUP.into(), "Diagnostics".into(), crumb_item],
        h1,
        desc: Some(format!("Diagnostic {id}, run as {}.", rq.user())),
        messages: ending(&r).into_iter().collect(),
        body,
        help: "netdiagrun".into(),
        nav: Some((GROUP, None)),
        refresh: going.then_some(POLL),
        ..Page::default()
    })
}

/// `POST /tcp/diag/run/<id>/cancel`.
fn cancel(rq: &Rq<'_>, id: u32) -> Response {
    if !rq.post() {
        return rq.redirect(&run_route(id));
    }
    match rq.env().diag.cancel(rq.user(), id) {
        Ok(_) => rq.redirect(&run_route(id)),
        Err(e) => rq.done(HOME, nd::message(&e)),
    }
}

/// `*SERVICE` for the trace's `function`, or the Not authorized page.
fn need_service(rq: &Rq<'_>, function: &str, cmd: &str) -> Result<(), Response> {
    let mut t = Target::obj("QSYS", cmd, "*CMD");
    t.shown = cmd.to_string();
    rq.require(Need::Service, function, &t, &[GROUP, "Diagnostics"])
}

/// `POST /tcp/diag/trace`: Start, End or Delete the trace of the line.
fn trace(rq: &Rq<'_>) -> Response {
    if !rq.post() {
        return rq.redirect(HOME);
    }
    let f = rq.form();
    let (function, cmd) = if f.has("end") {
        ("End communications trace", "ENDCMNTRC")
    } else if f.has("delete") {
        ("Delete communications trace", "DLTCMNTRC")
    } else {
        ("Start communications trace", "STRCMNTRC")
    };
    if let Err(r) = need_service(rq, function, cmd) {
        return r;
    }
    let d = &rq.env().diag;
    let get = |n: &str| f.str(n).to_string();
    let r = match cmd {
        "STRCMNTRC" => check::trace_start(&get).and_then(|t| d.start_trace(rq.user(), &t)),
        "ENDCMNTRC" => check::line_name(f.str("line")).and_then(|l| d.end_trace(rq.user(), &l)),
        _ => check::line_name(f.str("line")).and_then(|l| d.delete_trace(rq.user(), &l)),
    };
    match r {
        Ok(l) => rq.done(HOME, nd::done(&l)),
        Err(e) => rq.done(HOME, nd::message(&e)),
    }
}

/// `/tcp/diag/trace/<line>/dump`: `DMPCMNTRC` to a stream file, sent
/// as a download and removed.
fn dump(rq: &Rq<'_>, line: &str) -> Response {
    if let Err(r) = need_service(rq, "Dump communications trace", "DMPCMNTRC") {
        return r;
    }
    let d = &rq.env().diag;
    let r = check::line_name(line).and_then(|l| {
        let path = nd::dump_path(rq.user(), &l);
        d.dump_trace(rq.user(), &l, &path)?;
        d.take_dump(rq.user(), &path).map(|b| (l, b))
    });
    match r {
        Ok((l, bytes)) => Response::download(
            &format!("{}.pcap", l.to_ascii_lowercase()),
            "application/vnd.tcpdump.pcap",
            bytes,
        ),
        Err(e) => rq.done(HOME, nd::message(&e)),
    }
}
