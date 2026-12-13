// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A call program request outside the limits is refused with the
//! primary's return code and never reaches the job.

mod common;

use common::TraceAuth;
use hostserver::rmtcmd::{CallResult, Commands, JobMessage, RmtCmd};
use hostserver::{Handler, NoExits};
use hostsvr::frame::{Frame, Param};
use hostsvr::rmtcmd::{MAX_TOTAL_LENGTH, ProgramParameter, id, rc, usage};

/// A job that counts its calls.
#[derive(Default)]
struct Job {
    calls: usize,
}

impl Commands for Job {
    fn run(&mut self, _command: &str) -> (bool, Vec<JobMessage>) {
        (true, Vec::new())
    }
    fn call(&mut self, _program: &str, _library: &str, parms: &mut [Vec<u8>]) -> CallResult {
        self.calls += 1;
        for p in parms.iter_mut() {
            if let Some(b) = p.first_mut() {
                *b = 1;
            }
        }
        CallResult::Ran(Vec::new())
    }
}

fn call(count: u16, params: Vec<Param>) -> Vec<u8> {
    let mut t = hostserver::text::ebcdic("QWCRSVAL  QSYS      ");
    t.push(0x03);
    t.extend(count.to_be_bytes());
    let mut f = Frame::new(0xE008, id::CALL_PROGRAM, t, params);
    f.fix_lengths();
    f.encode()
}

fn p(length: u32, u: u16, data: &[u8]) -> Param {
    ProgramParameter {
        length,
        usage: u,
        data: data.to_vec(),
    }
    .to_param()
}

/// The reply's ID and return code, and how many calls the job saw.
fn send(frame: &[u8]) -> (u16, u16, usize) {
    let mut s = RmtCmd::new(TraceAuth::default(), Job::default(), NoExits);
    s.session.user = Some("QSECOFR".into());
    let o = s.handle(frame);
    let r = Frame::decode(&o.replies[0]).unwrap();
    let code = u16::from_be_bytes([r.template[0], r.template[1]]);
    (r.header.req_rep_id, code, s.job.calls)
}

#[test]
fn a_good_call_runs() {
    let (id, code, calls) = send(&call(
        2,
        vec![
            p(400, usage::OUTPUT, &[]),
            p(4, usage::INPUT, &[0, 0, 1, 0x90]),
        ],
    ));
    assert_eq!((id, code, calls), (id::CALL_PROGRAM_REPLY, rc::OK, 1));
}

#[test]
fn refusals_carry_the_primarys_codes() {
    let max = u32::try_from(MAX_TOTAL_LENGTH).unwrap();
    let cases: Vec<(&str, Vec<u8>, u16)> = vec![
        (
            "36 parameters",
            call(36, (0..36).map(|_| p(4, usage::OUTPUT, &[])).collect()),
            rc::PARAMETER_LIMIT,
        ),
        (
            "35 outputs of 4 GiB",
            call(
                35,
                (0..35).map(|_| p(u32::MAX, usage::OUTPUT, &[])).collect(),
            ),
            rc::PARAMETER_LIMIT,
        ),
        (
            "one past the total",
            call(1, vec![p(max + 1, usage::OUTPUT, &[])]),
            rc::PARAMETER_LIMIT,
        ),
        (
            "count disagrees",
            call(5, vec![p(4, usage::OUTPUT, &[])]),
            rc::PARAMETER_COUNT,
        ),
        (
            "garbled parameter",
            call(
                1,
                vec![Param::new(hostsvr::cp::rmtcmd::PARAMETER, vec![0, 0])],
            ),
            rc::PARAMETER_NOT_VALID,
        ),
        (
            "unknown usage",
            call(1, vec![p(4, 7, &[])]),
            rc::PARAMETER_NOT_VALID,
        ),
        (
            "RLE past its length",
            call(1, vec![p(4, usage::INPUT_RLE, &[0x1B, 1, 1, 0xFF, 0xFF])]),
            rc::PARAMETER_NOT_VALID,
        ),
    ];
    for (name, frame, want) in cases {
        let (id, code, calls) = send(&frame);
        assert_eq!(id, id::CALL_PROGRAM_FAILED, "{name}");
        assert_eq!(code, want, "{name}");
        assert_eq!(calls, 0, "{name}");
    }
}

#[test]
fn the_total_fits_a_reply_frame() {
    assert!(usize::try_from(MAX_TOTAL_LENGTH).unwrap() < hostserver::io::MAX_FRAME - 4096);
}
