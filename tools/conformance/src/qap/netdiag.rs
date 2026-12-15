// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Step 230's QAP half: the `NetDiag` service (version 15) through the
//! real connection jobs. As `QAPTEST` (no `*SERVICE`): a ping of the
//! loopback address followed to its end, the listeners with `*QAP`'s
//! port, the traces refused. As `QSECOFR`: the traces listed.

use std::time::{Duration, Instant};

use qap_proto::ops::netdiag::{
    NetDiagConnFilter, NetDiagConnections, NetDiagField, NetDiagRef, NetDiagRun, NetDiagStart,
    NetDiagTraces,
};
use qap_proto::{Op, Status};

use super::client::{Conn, brief, msgid};

fn field(name: &str, value: &str) -> NetDiagField {
    NetDiagField {
        name: name.into(),
        value: value.into(),
    }
}

/// Run the step on `a` (`QAPTEST`) and `sec` (`QSECOFR`), both signed on.
pub fn run(a: &mut Conn, sec: &mut Conn) -> Result<String, String> {
    let start = NetDiagStart {
        kind: "ping".into(),
        fields: vec![
            field("host", "127.0.0.1"),
            field("packets", "2"),
            field("wait", "2"),
        ],
    };
    let r: NetDiagRun = a.ok(Op::StartDiagnostic, &start)?;
    let id = r.id;
    let end = Instant::now() + Duration::from_secs(60);
    let done = loop {
        let r: NetDiagRun = a.ok(Op::GetDiagnostic, &NetDiagRef { id })?;
        if r.state != "running" {
            break r;
        }
        if Instant::now() > end {
            return Err(format!("ping {id} still running: {r:?}"));
        }
        std::thread::sleep(Duration::from_secs(1));
    };
    if done.state != "done" || done.owner != "QAPTEST" {
        return Err(format!("ping {id}: {done:?}"));
    }
    let port = qap_proto::DEFAULT_PORT.to_string();
    let cnn: NetDiagConnections = a.ok(
        Op::ListConnections,
        &NetDiagConnFilter {
            port: qap_proto::DEFAULT_PORT,
            remote: String::new(),
            state: "listen".into(),
        },
    )?;
    if !cnn.connections.iter().any(|c| c.local_port == port) {
        return Err(format!("no listener on {port}: {:?}", cnn.connections));
    }
    let no = a.call(Op::ListTraces, &())?;
    if no.status != Status::NotAuthorized {
        return Err(format!("ListTraces as QAPTEST: {}", brief(&no)));
    }
    let refused = msgid(&no).to_string();
    let t: NetDiagTraces = sec.ok(Op::ListTraces, &())?;
    Ok(format!(
        "QAP NetDiag: a ping run {id} done as QAPTEST, the listener on {port}, ListTraces refused ({refused}) and as QSECOFR {} lines",
        t.lines.len()
    ))
}
