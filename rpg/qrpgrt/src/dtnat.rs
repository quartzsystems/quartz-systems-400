// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The bound procedures for dates, times and timestamps. Every operand
//! is an address, its descriptor word and its format word (`dates`).
//! A failure signals `RNX0112`, `RNX0113` or `RNX0114` (status 112,
//! 113, 114) to the caller.

use codegen::abi::Env;

use crate::dates::{self, Class, Dt, DtErr, Fmt};
use crate::value::{Desc, Kind};

fn signal(env: *mut Env, e: DtErr) {
    let _ = mi::storage::job_of(env).send_message(
        e.msgid(),
        "QRNXMSG",
        "QSYS",
        Vec::new(),
        qir::MsgType::Escape,
        mi::msg::QueueRef::Same,
    );
}

/// The class of an operand: its own for date storage, its format's for
/// characters and numbers.
fn class(d: &Desc, f: Fmt) -> Class {
    match d.kind {
        Kind::Date => Class::Date,
        Kind::Time => Class::Time,
        Kind::Timestamp => Class::Stamp,
        _ => dates::class_of(f),
    }
}

/// A format word, `*JOBRUN` as the job's format and separators.
fn fmt_of(env: *mut Env, word: i64) -> Fmt {
    let f = Fmt::of(word);
    if word & dates::JOBRUN == 0 {
        return f;
    }
    let j = mi::storage::job_of(env).formats;
    dates::jobrun(f, j.datfmt, j.datsep, j.timsep)
}

fn read(env: *mut Env, addr: i64, desc: i64, fmt: i64) -> Result<(Dt, Class), DtErr> {
    let d = Desc::of(desc);
    let f = fmt_of(env, fmt);
    // Characters in the job's format have the job's separators only
    // (pub400: TEST *JOBRUN of 26/03/08 in a *YMD- job is an error).
    if fmt & dates::JOBRUN != 0
        && d.kind == Kind::Char
        && let Some(s) = f.sep
    {
        let n = usize::try_from(d.len).unwrap_or(0);
        let text = crate::value::bytes(addr.cast_unsigned(), n);
        let sep = ccsid::to_ebcdic(&char::from(s).to_string()).unwrap_or_default();
        let digit = |b: u8| (0xF0..=0xF9).contains(&b);
        if text
            .iter()
            .any(|&b| !digit(b) && b != 0x40 && sep.first() != Some(&b))
        {
            return Err(DtErr::Invalid);
        }
    }
    Ok((dates::read(addr.cast_unsigned(), &d, f)?, class(&d, f)))
}

/// Both operands in one class: a date against a timestamp is midnight.
fn pair(a: (Dt, Class), b: (Dt, Class)) -> (Dt, Dt) {
    if a.1 == b.1 {
        return (a.0, b.0);
    }
    (
        dates::recast(a.0, a.1, Class::Stamp),
        dates::recast(b.0, b.1, Class::Stamp),
    )
}

/// `_QRNX_DTCVT(dst, dd, df, src, sd, sf)`: assignment and conversion.
pub extern "sysv64" fn cvt(
    env: *mut Env,
    _argc: i64,
    _od: i64,
    dst: i64,
    dd: i64,
    df: i64,
    src: i64,
    sd: i64,
    sf: i64,
) {
    let r = read(env, src, sd, sf).and_then(|(v, from)| {
        let d = Desc::of(dd);
        let f = fmt_of(env, df);
        let v = dates::recast(v, from, class(&d, f));
        dates::write(dst.cast_unsigned(), &d, f, v)
    });
    if let Err(e) = r {
        signal(env, e);
    }
}

/// `_QRNX_DTCMP(a, ad, af, b, bd, bf) -> -1|0|1`.
pub extern "sysv64" fn cmp(
    env: *mut Env,
    _argc: i64,
    _od: i64,
    a: i64,
    ad: i64,
    af: i64,
    b: i64,
    bd: i64,
    bf: i64,
) -> i32 {
    match read(env, a, ad, af).and_then(|x| Ok((x, read(env, b, bd, bf)?))) {
        Ok((x, y)) => {
            let (x, y) = pair(x, y);
            match x.cmp(&y) {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
            }
        }
        Err(e) => {
            signal(env, e);
            0
        }
    }
}

/// `_QRNX_DTADD(dst, dd, df, src, sd, sf, n, unit)`: `src + n` units.
pub extern "sysv64" fn add(
    env: *mut Env,
    _argc: i64,
    _od: i64,
    dst: i64,
    dd: i64,
    df: i64,
    src: i64,
    sd: i64,
    sf: i64,
    n: i64,
    unit: i32,
) {
    let r = read(env, src, sd, sf).and_then(|(v, c)| {
        let v = dates::add(v, c, n, unit)?;
        let d = Desc::of(dd);
        let f = fmt_of(env, df);
        dates::write(
            dst.cast_unsigned(),
            &d,
            f,
            dates::recast(v, c, class(&d, f)),
        )
    });
    if let Err(e) = r {
        signal(env, e);
    }
}

/// `_QRNX_DTDIFF(a, ad, af, b, bd, bf, unit) -> i64`: `%DIFF`.
pub extern "sysv64" fn diff(
    env: *mut Env,
    _argc: i64,
    _od: i64,
    a: i64,
    ad: i64,
    af: i64,
    b: i64,
    bd: i64,
    bf: i64,
    unit: i32,
) -> i64 {
    let r = read(env, a, ad, af)
        .and_then(|x| Ok((x, read(env, b, bd, bf)?)))
        .and_then(|(x, y)| {
            let (x, y) = pair(x, y);
            dates::diff(x, y, unit)
        });
    r.unwrap_or_else(|e| {
        signal(env, e);
        0
    })
}

/// `_QRNX_DTSUB(src, sd, sf, unit) -> i64`: `%SUBDT`, `EXTRCT`.
pub extern "sysv64" fn sub(
    env: *mut Env,
    _argc: i64,
    _od: i64,
    src: i64,
    sd: i64,
    sf: i64,
    unit: i32,
) -> i64 {
    read(env, src, sd, sf)
        .and_then(|(v, _)| dates::part(v, unit))
        .unwrap_or_else(|e| {
            signal(env, e);
            0
        })
}

/// `_QRNX_DTTEST(src, sd, sf) -> 1|0`: whether the operand holds a
/// valid value (`TEST`).
pub extern "sysv64" fn test(
    env: *mut Env,
    _argc: i64,
    _od: i64,
    src: i64,
    sd: i64,
    sf: i64,
) -> i32 {
    i32::from(read(env, src, sd, sf).is_ok())
}

/// `_QRNX_DTUNIQ(dst, dd)`: `%TIMESTAMP(*UNIQUE)`, the current
/// microsecond and a count in the last six of its twelve digits, so no
/// two calls of the process give the same value.
pub extern "sysv64" fn unique(env: *mut Env, _argc: i64, _od: i64, dst: i64, dd: i64) {
    use std::sync::atomic::{AtomicI64, Ordering};
    static COUNT: AtomicI64 = AtomicI64::new(0);
    let d = Desc::of(dd);
    let mut v = dates::now();
    v.pico += COUNT.fetch_add(1, Ordering::Relaxed).rem_euclid(1_000_000);
    let f = Fmt {
        code: dates::code::STAMP,
        sep: None,
        frac: 12,
    };
    if let Err(e) = dates::write(dst.cast_unsigned(), &d, f, v) {
        signal(env, e);
    }
}

/// `_QRNX_DTNOW(dst, dd, df)`: the current date, time or timestamp.
pub extern "sysv64" fn now(env: *mut Env, _argc: i64, _od: i64, dst: i64, dd: i64, df: i64) {
    let d = Desc::of(dd);
    let f = fmt_of(env, df);
    let v = dates::recast(dates::now(), Class::Stamp, class(&d, f));
    if let Err(e) = dates::write(dst.cast_unsigned(), &d, f, v) {
        signal(env, e);
    }
}
