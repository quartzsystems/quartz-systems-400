// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The program call parameter limits, as the primary answers them
//! (`tools/conformance/hostsvr/limits/rmtcmd-oracle.txt`).

use hostsvr::cp::rmtcmd::PARAMETER;
use hostsvr::frame::Param;
use hostsvr::rmtcmd::{
    MAX_PARAMETERS, MAX_TOTAL_LENGTH, ProgramParameter, call_parameters, parameters, rc, usage,
};

fn p(length: u32, u: u16, data: &[u8]) -> Param {
    ProgramParameter {
        length,
        usage: u,
        data: data.to_vec(),
    }
    .to_param()
}

fn template(count: u16) -> Vec<u8> {
    let mut t = vec![0x40; 20];
    t.push(0x03);
    t.extend(count.to_be_bytes());
    t
}

fn rc_of(r: Result<Vec<ProgramParameter>, hostsvr::rmtcmd::Refusal>) -> u16 {
    r.map_or_else(|e| e.rc, |_| 0)
}

#[test]
fn count_limit() {
    let ok: Vec<Param> = (0..MAX_PARAMETERS)
        .map(|_| p(4, usage::OUTPUT, &[]))
        .collect();
    assert_eq!(parameters(&ok).unwrap().len(), 35);
    let over: Vec<Param> = (0..=MAX_PARAMETERS)
        .map(|_| p(4, usage::OUTPUT, &[]))
        .collect();
    assert_eq!(rc_of(parameters(&over)), rc::PARAMETER_LIMIT);
    assert_eq!(
        rc_of(call_parameters(&template(36), &over)),
        rc::PARAMETER_LIMIT
    );
}

#[test]
fn template_count_must_match() {
    let two = vec![p(4, usage::INPUT, &[1]), p(4, usage::OUTPUT, &[])];
    assert_eq!(
        rc_of(call_parameters(&template(5), &two)),
        rc::PARAMETER_COUNT
    );
    assert_eq!(
        rc_of(call_parameters(&template(2)[..21], &two)),
        rc::PARAMETER_COUNT
    );
    assert_eq!(call_parameters(&template(2), &two).unwrap().len(), 2);
}

#[test]
fn length_limits() {
    let max = u32::try_from(MAX_TOTAL_LENGTH).unwrap();
    assert!(parameters(&[p(max, usage::OUTPUT, &[])]).is_ok());
    for len in [max + 1, 16 << 20, u32::MAX] {
        assert_eq!(
            rc_of(parameters(&[p(len, usage::OUTPUT, &[])])),
            rc::PARAMETER_LIMIT
        );
    }
    // The sum counts, not each length alone.
    let half = max / 2;
    assert!(
        parameters(&[
            p(half, usage::OUTPUT, &[]),
            p(max - half, usage::INOUT, &[])
        ])
        .is_ok()
    );
    assert_eq!(
        rc_of(parameters(&[
            p(half, usage::OUTPUT, &[]),
            p(max - half + 1, usage::INOUT, &[])
        ])),
        rc::PARAMETER_LIMIT
    );
    // Many 4 GiB outputs in a small request.
    let many: Vec<Param> = (0..35).map(|_| p(u32::MAX, usage::OUTPUT, &[])).collect();
    assert_eq!(rc_of(parameters(&many)), rc::PARAMETER_LIMIT);
}

#[test]
fn garbled_parameters() {
    let short = Param::new(PARAMETER, vec![0, 0, 0]);
    assert_eq!(rc_of(parameters(&[short])), rc::PARAMETER_NOT_VALID);
    for u in [0, 4, 7, 14, 31, 32, 0xFE] {
        assert_eq!(
            rc_of(parameters(&[p(4, u, &[])])),
            rc::PARAMETER_NOT_VALID,
            "{u}"
        );
    }
    for u in [1, 2, 3, 11, 12, 13, 21, 22, 23, 33, 0xFF] {
        assert!(parameters(&[p(4, u, &[])]).is_ok(), "{u}");
    }
}

#[test]
fn rle_bounded_by_length() {
    // 131070 bytes from five.
    let bomb = p(10, usage::INPUT_RLE, &[0x1B, 0x40, 0x40, 0xFF, 0xFF]);
    assert_eq!(rc_of(parameters(&[bomb])), rc::PARAMETER_NOT_VALID);
    let cut = p(10, usage::INPUT_RLE, &[0x1B, 0x40, 0x40]);
    assert_eq!(rc_of(parameters(&[cut])), rc::PARAMETER_NOT_VALID);
    let fits = p(10, usage::INPUT_RLE, &[0x1B, 0x40, 0x40, 0, 5]);
    let v = parameters(&[fits]).unwrap();
    assert_eq!(v[0].value().unwrap(), vec![0x40; 10]);
}

#[test]
fn plain_input_cut_or_padded_to_its_length() {
    // The primary runs the call; the program sees the declared length.
    let long = parameters(&[p(4, usage::INPUT, &[0, 0, 0, 1, 9, 9, 9, 9])]).unwrap();
    assert_eq!(long[0].value().unwrap(), vec![0, 0, 0, 1]);
    let short = parameters(&[p(4, usage::INPUT, &[7])]).unwrap();
    assert_eq!(short[0].value().unwrap(), vec![7, 0, 0, 0]);
}
