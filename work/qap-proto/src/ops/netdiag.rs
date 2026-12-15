// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `NetDiag` (version 15, draft): network diagnostics as the signed-on
//! profile, the ones Navigator's Network > Diagnostics page runs (docs/QAP.md,
//! "Service 16 `NetDiag`"). A ping, trace route, DNS lookup or
//! connection test starts as a run the client polls and may cancel; the
//! server checks the form's fields as the page does and bounds every run
//! in time and number. The connection and neighbour tables are read as
//! `NETSTAT` reads them; the communications trace is `STRCMNTRC`,
//! `ENDCMNTRC`, `DLTCMNTRC` and `DMPCMNTRC` (`*SERVICE`).

use ipc::wire_struct;

/// One field of a diagnostic's form, as the page names it (`host`,
/// `packets`, `type`, `tls`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagField {
    /// The field's name.
    pub name: String,
    /// Its value as typed.
    pub value: String,
}

wire_struct!(NetDiagField { name, value });

/// `StartDiagnostic`'s body: the form.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagStart {
    /// `ping`, `route`, `lookup` or `connect`.
    pub kind: String,
    /// The fields; one not given takes its default.
    pub fields: Vec<NetDiagField>,
}

wire_struct!(NetDiagStart { kind, fields });

/// `GetDiagnostic`'s and `CancelDiagnostic`'s body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagRef {
    /// The run's number.
    pub id: u32,
}

wire_struct!(NetDiagRef { id });

/// A message a run wrote, as its command's job log would hold it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagLine {
    /// The message ID; empty for a plain line.
    pub id: String,
    /// The text.
    pub text: String,
}

wire_struct!(NetDiagLine { id, text });

/// One hop of a trace route.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagHop {
    /// Its number, from 1.
    pub hop: u8,
    /// The address that answered; empty when none did.
    pub addr: String,
    /// Its name when looked up.
    pub name: String,
    /// Each probe's time (`1.204 ms`) or `*`.
    pub rtt: Vec<String>,
}

wire_struct!(NetDiagHop {
    hop,
    addr,
    name,
    rtt
});

/// A labelled fact of a run (`TLS protocol`, `Resolved to`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagFact {
    /// The label.
    pub label: String,
    /// The value.
    pub value: String,
}

wire_struct!(NetDiagFact { label, value });

/// A run: `StartDiagnostic`'s, `GetDiagnostic`'s and
/// `CancelDiagnostic`'s reply.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagRun {
    /// Its number.
    pub id: u32,
    /// The profile that started it.
    pub owner: String,
    /// `ping`, `route`, `lookup` or `connect`.
    pub kind: String,
    /// The command it is equivalent to.
    pub command: String,
    /// `running`, `done`, `failed`, `cancelled` or `timed-out`.
    pub state: String,
    /// When it started, milliseconds since 1970.
    pub started: i64,
    /// How long it has run, milliseconds.
    pub elapsed_ms: u64,
    /// Its messages.
    pub lines: Vec<NetDiagLine>,
    /// A trace route's hops.
    pub hops: Vec<NetDiagHop>,
    /// A DNS lookup's answer, as DIG prints it.
    pub text: Vec<String>,
    /// Its facts.
    pub facts: Vec<NetDiagFact>,
}

wire_struct!(NetDiagRun {
    id,
    owner,
    kind,
    command,
    state,
    started,
    elapsed_ms,
    lines,
    hops,
    text,
    facts
});

/// `ListDiagnostics`'s reply: the profile's runs, newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagRuns {
    /// The runs.
    pub runs: Vec<NetDiagRun>,
}

wire_struct!(NetDiagRuns { runs });

/// `ListConnections`' body: what to show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagConnFilter {
    /// Only this local port; 0 is any.
    pub port: u16,
    /// Only remote addresses that start with this.
    pub remote: String,
    /// `listen`, `cnn` (not listening) or empty for both.
    pub state: String,
}

wire_struct!(NetDiagConnFilter {
    port,
    remote,
    state
});

/// One connection or listener, as `NETSTAT *CNN` shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagConnection {
    /// `TCP` or `UDP`.
    pub protocol: String,
    /// The local address.
    pub local: String,
    /// The local port.
    pub local_port: String,
    /// The remote address.
    pub remote: String,
    /// The remote port.
    pub remote_port: String,
    /// The state (`Listen`, `Established`).
    pub state: String,
    /// The user.
    pub user: String,
    /// The job, `number/user/name`, when known.
    pub job: String,
    /// The idle time.
    pub idle: String,
}

wire_struct!(NetDiagConnection {
    protocol,
    local,
    local_port,
    remote,
    remote_port,
    state,
    user,
    job,
    idle
});

/// `ListConnections`' reply.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagConnections {
    /// The rows.
    pub connections: Vec<NetDiagConnection>,
}

wire_struct!(NetDiagConnections { connections });

/// A line's name: `ListNeighbours`' (`*ALL` for every line),
/// `EndTrace`'s, `DeleteTrace`'s and `DumpTrace`'s body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagLineRef {
    /// The line description.
    pub line: String,
}

wire_struct!(NetDiagLineRef { line });

/// One neighbour cache entry (ARP or IPv6 neighbour discovery).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagNeighbour {
    /// The line.
    pub line: String,
    /// The internet address.
    pub addr: String,
    /// The link-layer address.
    pub mac: String,
    /// The entry's state (`REACHABLE`, `STALE`).
    pub state: String,
    /// `Dynamic`, `Static` or `Router`.
    pub kind: String,
    /// Seconds since it was confirmed; `None` when unknown.
    pub age: Option<u32>,
}

wire_struct!(NetDiagNeighbour {
    line,
    addr,
    mac,
    state,
    kind,
    age
});

/// `ListNeighbours`' reply.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagNeighbours {
    /// The lines there are, for the client's choice.
    pub lines: Vec<String>,
    /// The entries.
    pub neighbours: Vec<NetDiagNeighbour>,
}

wire_struct!(NetDiagNeighbours { lines, neighbours });

/// One communications trace, as `CHKCMNTRC` reports it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagTrace {
    /// The line.
    pub line: String,
    /// The configuration type (`*LIN`).
    pub kind: String,
    /// Its status (`Active`, `Stopped`).
    pub status: String,
}

wire_struct!(NetDiagTrace { line, kind, status });

/// `ListTraces`' reply.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagTraces {
    /// The lines there are.
    pub lines: Vec<String>,
    /// The traces.
    pub traces: Vec<NetDiagTrace>,
}

wire_struct!(NetDiagTraces { lines, traces });

/// `StartTrace`'s body (`STRCMNTRC`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagTraceStart {
    /// The line.
    pub line: String,
    /// `MAXSTG`: `128K` to `64M`.
    pub size: String,
    /// `TRCFULL(*WRAP)`; false is `*STOPTRC`.
    pub wrap: bool,
}

wire_struct!(NetDiagTraceStart { line, size, wrap });

/// `DumpTrace`'s reply: where the dump was written, in the integrated
/// file system, for the `Ifs` service to read and remove.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetDiagDump {
    /// The stream file (classic pcap).
    pub path: String,
}

wire_struct!(NetDiagDump { path });

#[cfg(test)]
mod tests {
    use super::*;
    use ipc::Wire;

    fn round<T: Wire + PartialEq + std::fmt::Debug>(v: &T) {
        let mut b = Vec::new();
        v.put(&mut b);
        assert_eq!(&T::get(&mut ipc::Dec::new(&b)).unwrap(), v);
    }

    #[test]
    fn bodies_round_trip() {
        round(&NetDiagStart {
            kind: "ping".into(),
            fields: vec![NetDiagField {
                name: "host".into(),
                value: "router.example".into(),
            }],
        });
        round(&NetDiagRuns {
            runs: vec![NetDiagRun {
                id: 3,
                owner: "QSECOFR".into(),
                kind: "route".into(),
                command: "TRACEROUTE RMTSYS('10.0.0.1')".into(),
                state: "done".into(),
                started: 1_793_282_620_000,
                elapsed_ms: 812,
                lines: vec![NetDiagLine {
                    id: "TCP3215".into(),
                    text: "x".into(),
                }],
                hops: vec![NetDiagHop {
                    hop: 1,
                    addr: "10.0.0.1".into(),
                    name: String::new(),
                    rtt: vec!["1.0 ms".into(), "*".into()],
                }],
                text: vec![";; ANSWER SECTION:".into()],
                facts: vec![NetDiagFact {
                    label: "Address".into(),
                    value: "10.0.0.1".into(),
                }],
            }],
        });
        round(&NetDiagNeighbours {
            lines: vec!["ETHLIN01".into()],
            neighbours: vec![NetDiagNeighbour {
                age: Some(4),
                ..NetDiagNeighbour::default()
            }],
        });
        round(&NetDiagTraceStart {
            line: "ETHLIN01".into(),
            size: "1M".into(),
            wrap: true,
        });
    }
}
