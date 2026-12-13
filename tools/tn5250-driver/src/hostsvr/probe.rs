// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `rmtcmd-probe`: malformed program calls sent straight to the remote
//! command server (8475), each on its own connection, and what the
//! server answers. `JTOpen` will not send these, so the frames are built
//! here. The output names no user and carries no credential.

use std::fmt::Write as _;
use std::io::Write as _;
use std::net::TcpStream;
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use hostsvr::common::{attributes, id as common_id};
use hostsvr::cp::signon as ccp;
use hostsvr::crypt::{self, Level, Seeds};
use hostsvr::frame::{Frame, Param};
use hostsvr::rmtcmd::{ProgramParameter, id, usage};

use crate::env::Credentials;

/// The remote command server's ID.
const SERVER: u16 = 0xE008;

/// One malformed (or control) call.
struct Case {
    name: &'static str,
    /// The parameter count the template states.
    count: u16,
    /// The `0x1103` parameters, as raw bytes.
    params: Vec<Vec<u8>>,
}

fn parm(length: u32, usage: u16, data: &[u8]) -> Vec<u8> {
    ProgramParameter {
        length,
        usage,
        data: data.to_vec(),
    }
    .to_param()
    .data
}

/// `QWCRSVAL`'s five parameters asking for `QSECURITY`.
fn qwcrsval(receiver: u32) -> Vec<Vec<u8>> {
    let name = ccsid::to_ebcdic("QSECURITY ").unwrap_or_default();
    vec![
        parm(receiver, usage::OUTPUT, &[]),
        parm(4, usage::INPUT, &400u32.to_be_bytes()),
        parm(4, usage::INPUT, &1u32.to_be_bytes()),
        parm(10, usage::INPUT, &name),
        parm(16, usage::INOUT, &16u32.to_be_bytes()),
    ]
}

fn cases() -> Vec<Case> {
    let mut out = vec![Case {
        name: "control: QWCRSVAL, 5 parameters",
        count: 5,
        params: qwcrsval(400),
    }];
    let mut p = qwcrsval(400);
    p.extend((0..30).map(|_| parm(4, usage::OUTPUT, &[])));
    out.push(Case {
        name: "35 parameters",
        count: 35,
        params: p,
    });
    let mut p = qwcrsval(400);
    p.extend((0..31).map(|_| parm(4, usage::OUTPUT, &[])));
    out.push(Case {
        name: "36 parameters",
        count: 36,
        params: p,
    });
    let mut p = qwcrsval(400);
    p.extend((0..95).map(|_| parm(4, usage::OUTPUT, &[])));
    out.push(Case {
        name: "100 parameters",
        count: 100,
        params: p,
    });
    for (name, len) in [
        ("output length 1 MiB", 1 << 20),
        ("output length 4 MiB", 4 << 20),
        ("output length 8 MiB", 8 << 20),
        ("output length 12 MiB", 12 << 20),
        ("output length 15 MiB", 15 << 20),
        ("output length 16 MiB - 1", (16 << 20) - 1),
    ] {
        out.push(Case {
            name,
            count: 5,
            params: qwcrsval(len),
        });
    }
    out.push(Case {
        name: "output length 16 MiB",
        count: 5,
        params: qwcrsval(16 << 20),
    });
    out.push(Case {
        name: "output length 16 MiB + 1",
        count: 5,
        params: qwcrsval((16 << 20) + 1),
    });
    out.push(Case {
        name: "output length 0xFFFFFFFF",
        count: 5,
        params: qwcrsval(u32::MAX),
    });
    out.extend(garbled());
    out
}

/// Parameters that do not decode, or disagree with their lengths.
fn garbled() -> Vec<Case> {
    let mut out = Vec::new();
    let mut p = qwcrsval(400);
    p[2] = parm(4, usage::INPUT, &[0, 0, 0, 1, 0, 0, 0, 0]);
    out.push(Case {
        name: "input data longer than its length",
        count: 5,
        params: p,
    });
    let mut p = qwcrsval(400);
    p[2] = vec![0, 0, 0];
    out.push(Case {
        name: "parameter of 3 bytes",
        count: 5,
        params: p,
    });
    out.push(Case {
        name: "count 5, 2 parameters sent",
        count: 5,
        params: qwcrsval(400).into_iter().take(2).collect(),
    });
    let mut p = qwcrsval(400);
    p[2] = parm(4, 7, &1u32.to_be_bytes());
    out.push(Case {
        name: "usage 7",
        count: 5,
        params: p,
    });
    for u in [1u16, 2, 3, 31, 32, 33] {
        let mut p = qwcrsval(400);
        // The error code parameter, input-output.
        p[4] = parm(16, u, &16u32.to_be_bytes());
        out.push(Case {
            name: [
                "usage 1", "usage 2", "usage 3", "usage 31", "usage 32", "usage 33",
            ][[1, 2, 3, 31, 32, 33]
                .iter()
                .position(|x| *x == u)
                .unwrap_or(0)],
            count: 5,
            params: p,
        });
    }
    let mut p = qwcrsval(400);
    p[3] = parm(10, usage::INPUT_RLE, &[0x1B, 0x40, 0x40]);
    out.push(Case {
        name: "RLE record cut short",
        count: 5,
        params: p,
    });
    let mut p = qwcrsval(400);
    p.extend((0..4).map(|_| parm(1, usage::OUTPUT, &[])));
    p.push(parm(16_771_968 - 434 - 4, usage::OUTPUT, &[]));
    out.push(Case {
        name: "lengths summing to 16771968 over 10 parameters",
        count: 10,
        params: p,
    });
    let mut p = qwcrsval(400);
    p.push(parm(16_771_969 - 434, usage::OUTPUT, &[]));
    out.push(Case {
        name: "lengths summing to 16771969 over 6 parameters",
        count: 6,
        params: p,
    });
    let mut p = qwcrsval(400);
    // A record that repeats a pair 0xFFFF times: 131070 bytes into 4.
    p[3] = parm(10, usage::INPUT_RLE, &[0x1B, 0x40, 0x40, 0xFF, 0xFF]);
    out.push(Case {
        name: "RLE input expanding past its length",
        count: 5,
        params: p,
    });
    out
}

/// Run every case against `creds` and return the report.
pub fn run(creds: &Credentials) -> Result<String> {
    let mut report = String::from("# rmtcmd-probe: malformed program calls (QSYS/QWCRSVAL)\n");
    for case in cases() {
        let line = match one(creds, &case) {
            Ok(s) => s,
            Err(e) => format!("error: {e:#}"),
        };
        let _ = writeln!(report, "{}: {line}", case.name);
        std::thread::sleep(Duration::from_secs(2));
    }
    Ok(report)
}

fn connect(creds: &Credentials) -> Result<TcpStream> {
    let mut last = None;
    for level in [Level::Des, Level::Sha1] {
        let mut s = TcpStream::connect((creds.host.as_str(), 8475)).context("connect 8475")?;
        s.set_read_timeout(Some(Duration::from_secs(60)))?;
        let client = [1, 2, 3, 4, 5, 6, 7, 8];
        let mut f = Frame::new(SERVER, common_id::SEED_EXCHANGE, client.to_vec(), vec![]);
        f.header.header_id = u16::from(attributes::SEED_EXCHANGE) << 8;
        let r = exchange(&mut s, &f)?;
        let server: [u8; 8] = r
            .template
            .get(4..12)
            .and_then(|b| b.try_into().ok())
            .context("seed reply")?;
        let seeds = Seeds { client, server };
        let sub = crypt::substitute(level, &creds.user, &creds.password, &seeds)?;
        let user = ccsid::to_ebcdic(&format!("{:<10}", creds.user)).unwrap_or_default();
        let mut f = Frame::new(
            SERVER,
            common_id::START_SERVER,
            vec![level.auth_scheme(), 1],
            vec![
                Param::new(ccp::PASSWORD, sub),
                Param::new(ccp::USER_ID, user),
            ],
        );
        f.header.header_id = u16::from(attributes::START_SERVER) << 8;
        let r = exchange(&mut s, &f)?;
        let rc = r.template.get(0..4).map_or(u32::MAX, |b| {
            u32::from_be_bytes(b.try_into().unwrap_or([0xFF; 4]))
        });
        if rc == 0 {
            let mut t = 13488u32.to_be_bytes().to_vec();
            t.extend(ccsid::to_ebcdic("2924").unwrap_or_default());
            t.extend(1u32.to_be_bytes());
            t.extend(10u16.to_be_bytes());
            exchange(
                &mut s,
                &Frame::new(SERVER, id::EXCHANGE_ATTRIBUTES, t, vec![]),
            )?;
            return Ok(s);
        }
        last = Some(rc);
    }
    bail!("start server refused: rc {:08X}", last.unwrap_or(0))
}

fn exchange(s: &mut TcpStream, f: &Frame) -> Result<Frame> {
    let mut f = f.clone();
    f.fix_lengths();
    s.write_all(&f.encode())?;
    let b = hostserver_read(s)?.context("the server closed the connection")?;
    Ok(Frame::decode(&b)?)
}

fn hostserver_read(s: &mut TcpStream) -> Result<Option<Vec<u8>>> {
    use std::io::Read as _;
    let mut len = [0u8; 4];
    match s.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let n = u32::from_be_bytes(len) as usize;
    if !(20..=64 << 20).contains(&n) {
        bail!("frame length {n}");
    }
    let mut b = len.to_vec();
    b.resize(n, 0);
    s.read_exact(&mut b[4..])?;
    Ok(Some(b))
}

fn one(creds: &Credentials, case: &Case) -> Result<String> {
    let mut s = connect(creds)?;
    let mut t = ccsid::to_ebcdic("QWCRSVAL  QSYS      ").unwrap_or_default();
    t.push(0x03);
    t.extend(case.count.to_be_bytes());
    let params = case
        .params
        .iter()
        .map(|d| Param::new(hostsvr::cp::rmtcmd::PARAMETER, d.clone()))
        .collect();
    let f = Frame::new(SERVER, id::CALL_PROGRAM, t, params);
    let r = match exchange(&mut s, &f) {
        Ok(r) => r,
        Err(e) => return Ok(format!("no reply ({e:#})")),
    };
    let rc = r
        .template
        .get(0..2)
        .map_or(0xFFFF, |b| u16::from_be_bytes([b[0], b[1]]));
    let mut line = format!("reply {:04X} rc {rc:04X}", r.header.req_rep_id);
    let mut ids = Vec::new();
    for p in &r.params {
        if p.cp == hostsvr::cp::rmtcmd::MESSAGE_EXTENDED
            && let Ok(m) = hostsvr::message::HostMessage::decode(&p.data)
        {
            ids.push(ccsid::from_ebcdic(&m.id));
        } else if p.cp == hostsvr::cp::rmtcmd::PARAMETER {
            ids.push("parameter".into());
        } else {
            ids.push(format!("cp {:04X}", p.cp));
        }
    }
    if !ids.is_empty() {
        let _ = write!(line, " [{}]", ids.join(", "));
    }
    Ok(line)
}
