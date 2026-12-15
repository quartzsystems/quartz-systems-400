// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The `NetDiag` service (version 15, draft; docs/QAP.md "Service 16
//! `NetDiag`") on a secondary thread: each request passes the exit point
//! `QS400_QAP_MGMT` (server `*QAPDIAG`), then runs as the signed-on
//! profile through the diagnostics the host gives
//! ([`ThreadHost::netdiag`]), the ones Navigator's Diagnostics page
//! runs: the form is checked there as on the page, runs are bounded, and
//! the trace operations need `*SERVICE`.

use netdiag::model::{self as m, Refusal as Why, State, Tool};
use qap_proto::ops::netdiag::{
    NetDiagConnFilter, NetDiagConnection, NetDiagConnections, NetDiagDump, NetDiagFact, NetDiagHop,
    NetDiagLine, NetDiagLineRef, NetDiagNeighbour, NetDiagNeighbours, NetDiagRef, NetDiagRun,
    NetDiagRuns, NetDiagStart, NetDiagTrace, NetDiagTraceStart, NetDiagTraces,
};
use qap_proto::{Envelope, Op, ServerMessage, Status};

use crate::conn::Answer;
use crate::host::{Refusal, ThreadHost, no_database};
use crate::manage::{EXIT_FORMAT, EXIT_POINT, ExitRequest, NO_MANAGE};

/// The server field of this service's exit requests.
pub const SERVER: &str = "*QAPDIAG";

/// The status a refusal stands for.
#[must_use]
pub fn status_of(w: m::Why) -> Status {
    match w {
        m::Why::NotAuthorized => Status::NotAuthorized,
        m::Why::NotFound => Status::NotFound,
        m::Why::Busy => Status::Busy,
        m::Why::Invalid => Status::InvalidRequest,
        m::Why::Unavailable | m::Why::Failed => Status::Error,
    }
}

/// A message as the job sends it: the host's for its ID with the data,
/// the refusal's own text when it has one.
fn server_message(
    host: &mut dyn ThreadHost,
    id: &str,
    data: &[String],
    text: &str,
    severity: u8,
) -> ServerMessage {
    let d: Vec<&str> = data.iter().map(String::as_str).collect();
    let mut msg = host.message(id, &d);
    if !text.is_empty() {
        msg.text = text.to_string();
    }
    msg.id = id.to_string();
    msg.severity = severity;
    msg
}

fn refusal(host: &mut dyn ThreadHost, r: &Why) -> Refusal {
    Refusal {
        status: status_of(r.why),
        message: server_message(host, &r.id, &r.data, &r.text, 40),
    }
}

/// A state as the protocol words it.
#[must_use]
pub fn state_out(s: State) -> &'static str {
    match s {
        State::Running => "running",
        State::Done => "done",
        State::Failed => "failed",
        State::Cancelled => "cancelled",
        State::TimedOut => "timed-out",
    }
}

/// A run as the protocol carries it.
#[must_use]
pub fn run_out(r: &m::Run) -> NetDiagRun {
    NetDiagRun {
        id: r.id,
        owner: r.owner.clone(),
        kind: r
            .tool
            .as_ref()
            .map(|t| t.kind().name().to_string())
            .unwrap_or_default(),
        command: r.tool.as_ref().map(Tool::command).unwrap_or_default(),
        state: state_out(r.state).into(),
        started: i64::try_from(r.started)
            .unwrap_or(i64::MAX)
            .saturating_mul(1000),
        elapsed_ms: r.elapsed_ms,
        lines: r
            .lines
            .iter()
            .map(|l| NetDiagLine {
                id: l.id.clone(),
                text: l.text.clone(),
            })
            .collect(),
        hops: r
            .hops
            .iter()
            .map(|h| NetDiagHop {
                hop: h.hop,
                addr: h.addr.clone(),
                name: h.name.clone(),
                rtt: h.rtt.clone(),
            })
            .collect(),
        text: r.text.clone(),
        facts: r
            .facts
            .iter()
            .map(|f| NetDiagFact {
                label: f.label.clone(),
                value: f.value.clone(),
            })
            .collect(),
    }
}

fn connection_out(c: &m::Connection) -> NetDiagConnection {
    NetDiagConnection {
        protocol: c.protocol.clone(),
        local: c.local.clone(),
        local_port: c.local_port.clone(),
        remote: c.remote.clone(),
        remote_port: c.remote_port.clone(),
        state: c.state.clone(),
        user: c.user.clone(),
        job: c.job.clone(),
        idle: c.idle.clone(),
    }
}

fn neighbour_out(n: &m::Neighbour) -> NetDiagNeighbour {
    NetDiagNeighbour {
        line: n.line.clone(),
        addr: n.addr.clone(),
        mac: n.mac.clone(),
        state: n.state.clone(),
        kind: n.kind.clone(),
        age: n.age,
    }
}

fn trace_out(t: &m::Trace) -> NetDiagTrace {
    NetDiagTrace {
        line: t.line.clone(),
        kind: t.kind.clone(),
        status: t.status.clone(),
    }
}

/// A field getter over a list of fields; one not given is empty.
fn getter(fields: &[(String, String)]) -> impl Fn(&str) -> String + '_ {
    move |k| {
        fields
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }
}

/// The exit request for `op` with body `req`; `None` when the body
/// does not decode.
fn exit_request(user: &str, op: Op, req: &Envelope) -> Option<ExitRequest> {
    let (target, detail) = match op {
        Op::StartDiagnostic => {
            let b = req.body_as::<NetDiagStart>().ok()?;
            let host = b
                .fields
                .iter()
                .find(|f| f.name == "host" || f.name == "name")
                .map(|f| f.value.clone())
                .unwrap_or_default();
            (host, b.kind)
        }
        Op::GetDiagnostic | Op::CancelDiagnostic => (
            req.body_as::<NetDiagRef>().ok()?.id.to_string(),
            String::new(),
        ),
        Op::ListDiagnostics | Op::ListTraces => ("*ALL".into(), String::new()),
        Op::ListConnections => {
            let b = req.body_as::<NetDiagConnFilter>().ok()?;
            (
                "*CNN".into(),
                format!("{} {} {}", b.port, b.remote, b.state),
            )
        }
        Op::ListNeighbours | Op::EndTrace | Op::DeleteTrace | Op::DumpTrace => {
            (req.body_as::<NetDiagLineRef>().ok()?.line, String::new())
        }
        Op::StartTrace => {
            let b = req.body_as::<NetDiagTraceStart>().ok()?;
            let full = if b.wrap { "*WRAP" } else { "*STOPTRC" };
            (b.line, format!("{} {full}", b.size))
        }
        _ => return None,
    };
    let (_, code) = op.code();
    Some(ExitRequest {
        user: user.to_string(),
        server: SERVER.to_string(),
        op: code,
        name: format!("{op:?}"),
        target,
        detail,
    })
}

/// What an operation gave: a reply, or a command's completion message.
enum Out {
    Answer(Answer),
    Done(m::Line),
}

#[allow(clippy::too_many_lines)] // one arm per operation
fn run_op(d: &dyn netdiag::Diag, user: &str, op: Op, req: &Envelope) -> Result<Out, Why> {
    let invalid = || Out::Answer(Answer::status(Status::InvalidRequest));
    Ok(match op {
        Op::StartDiagnostic => {
            let Ok(b) = req.body_as::<NetDiagStart>() else {
                return Ok(invalid());
            };
            let fields: Vec<(String, String)> =
                b.fields.into_iter().map(|f| (f.name, f.value)).collect();
            let tool = netdiag::check::tool(&b.kind, &getter(&fields))?;
            let id = d.start(user, &tool)?;
            Out::Answer(Answer::ok(&run_out(&d.get(user, id)?)))
        }
        Op::GetDiagnostic | Op::CancelDiagnostic => {
            let Ok(b) = req.body_as::<NetDiagRef>() else {
                return Ok(invalid());
            };
            let r = if op == Op::GetDiagnostic {
                d.get(user, b.id)?
            } else {
                d.cancel(user, b.id)?
            };
            Out::Answer(Answer::ok(&run_out(&r)))
        }
        Op::ListDiagnostics => Out::Answer(Answer::ok(&NetDiagRuns {
            runs: d.runs(user).iter().map(run_out).collect(),
        })),
        Op::ListConnections => {
            let Ok(b) = req.body_as::<NetDiagConnFilter>() else {
                return Ok(invalid());
            };
            let port = if b.port == 0 {
                String::new()
            } else {
                b.port.to_string()
            };
            let fields = vec![
                ("port".to_string(), port),
                ("remote".to_string(), b.remote),
                ("state".to_string(), b.state),
            ];
            let f = netdiag::check::conn_filter(&getter(&fields))?;
            Out::Answer(Answer::ok(&NetDiagConnections {
                connections: d
                    .connections(user, &f)?
                    .iter()
                    .map(connection_out)
                    .collect(),
            }))
        }
        Op::ListNeighbours => {
            let Ok(b) = req.body_as::<NetDiagLineRef>() else {
                return Ok(invalid());
            };
            let line = if b.line.is_empty() || b.line.eq_ignore_ascii_case("*ALL") {
                "*ALL".to_string()
            } else {
                netdiag::check::line_name(&b.line)?
            };
            Out::Answer(Answer::ok(&NetDiagNeighbours {
                lines: d.lines(user)?,
                neighbours: d
                    .neighbours(user, &line)?
                    .iter()
                    .map(neighbour_out)
                    .collect(),
            }))
        }
        Op::ListTraces => Out::Answer(Answer::ok(&NetDiagTraces {
            traces: d.traces(user)?.iter().map(trace_out).collect(),
            lines: d.lines(user)?,
        })),
        Op::StartTrace => {
            let Ok(b) = req.body_as::<NetDiagTraceStart>() else {
                return Ok(invalid());
            };
            let full = if b.wrap { "*WRAP" } else { "*STOPTRC" };
            let fields = vec![
                ("line".to_string(), b.line),
                ("size".to_string(), b.size),
                ("full".to_string(), full.to_string()),
            ];
            let t = netdiag::check::trace_start(&getter(&fields))?;
            Out::Done(d.start_trace(user, &t)?)
        }
        Op::EndTrace | Op::DeleteTrace => {
            let Ok(b) = req.body_as::<NetDiagLineRef>() else {
                return Ok(invalid());
            };
            let line = netdiag::check::line_name(&b.line)?;
            Out::Done(if op == Op::EndTrace {
                d.end_trace(user, &line)?
            } else {
                d.delete_trace(user, &line)?
            })
        }
        Op::DumpTrace => {
            let Ok(b) = req.body_as::<NetDiagLineRef>() else {
                return Ok(invalid());
            };
            let line = netdiag::check::line_name(&b.line)?;
            let path = netdiag::api::dump_path(user, &line);
            let done = d.dump_trace(user, &line, &path)?;
            let mut a = Answer::ok(&NetDiagDump { path });
            a.message = Some(ServerMessage {
                id: done.id,
                text: done.text,
                ..ServerMessage::default()
            });
            Out::Answer(a)
        }
        _ => invalid(),
    })
}

/// Answer one `NetDiag` operation as `user`, on a secondary thread.
pub(crate) fn serve(host: &mut dyn ThreadHost, user: &str, op: Op, req: &Envelope) -> Answer {
    let Some(exit) = exit_request(user, op, req) else {
        return Answer::status(Status::InvalidRequest);
    };
    if let Err(r) = host.exit_allows(EXIT_POINT, EXIT_FORMAT, &exit) {
        return Answer::refused(r);
    }
    let Some(diag) = host.netdiag() else {
        let msg = host.message(NO_MANAGE, &[]);
        return Answer::refused(no_database(msg));
    };
    let r = run_op(diag, user, op, req);
    match r {
        Ok(Out::Answer(a)) => a,
        Ok(Out::Done(l)) => {
            let mut a = Answer::status(Status::Ok);
            a.message = Some(server_message(host, &l.id, &[], &l.text, 0));
            a
        }
        Err(e) => {
            let r = refusal(host, &e);
            Answer::refused(r)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_are_words() {
        assert_eq!(state_out(State::TimedOut), "timed-out");
        assert_eq!(status_of(m::Why::Busy), Status::Busy);
    }
}
