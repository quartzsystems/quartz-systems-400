// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The program status data structure and the last status: what a
//! handler records of the exception it took, and handing that
//! exception on as unhandled.
//!
//! The PSDS positions kept are [`PSDS`]; `docs/RPG.md` has the table
//! and `tools/conformance/tests/rpg_layouts.rs` compares the two.

use codegen::abi::Env;
use qdecimal::{Decimal, Rounding, Zoned};

use crate::value::bytes;

fn job(env: *mut Env) -> &'static mut mi::Job {
    mi::storage::job_of(env)
}

/// Zoned digits with the RPG positive sign.
fn zoned(n: i128, digits: u8) -> Vec<u8> {
    let z = Zoned::new(digits, 0).expect("valid");
    let mut b = z
        .encode(
            &Decimal::new(n, 0).unwrap_or_else(|_| Decimal::zero()),
            Rounding::Truncate,
        )
        .unwrap_or_else(|_| vec![0xF0; usize::from(digits)]);
    if n >= 0
        && let Some(last) = b.last_mut()
    {
        *last |= 0xF0;
    }
    b
}

/// A PSDS field: its first position (from 1) and length.
pub type Field = (usize, usize);

/// The procedure.
pub const PROC: Field = (1, 10);
/// The status.
pub const STATUS: Field = (11, 5);
/// The status before it.
pub const PREV_STATUS: Field = (16, 5);
/// The statement of the exception.
pub const STMT: Field = (21, 8);
/// The routine running.
pub const ROUTINE: Field = (29, 8);
/// The number of parameters passed.
pub const PARMS: Field = (37, 3);
/// The exception's message type (`MCH`, `CPF`, ...).
pub const EXC_TYPE: Field = (40, 3);
/// The exception's message number.
pub const EXC_NUM: Field = (43, 4);
/// The program's library.
pub const PGM_LIB: Field = (81, 10);
/// The exception's replacement data.
pub const EXC_DATA: Field = (91, 80);
/// The date the job entered the system, `*DATE`'s form.
pub const JOB_DATE: Field = (191, 8);
/// Its century: the first two digits of its year.
pub const JOB_CENTURY: Field = (199, 2);
/// The last file an operation failed on.
pub const LAST_FILE: Field = (201, 8);
/// That operation's status, operation, routine and statement.
pub const LAST_FILE_STATUS: Field = (209, 35);
/// The job name.
pub const JOB: Field = (244, 10);
/// The job's user.
pub const USER: Field = (254, 10);
/// The job number.
pub const JOB_NUM: Field = (264, 6);
/// The date the program started running, `UDATE`'s form.
pub const RUN_DATE: Field = (270, 6);
/// The system date when it started, `UDATE`'s form.
pub const SYS_DATE: Field = (276, 6);
/// The time it started, `hhmmss`.
pub const RUN_TIME: Field = (282, 6);
/// The date the module was compiled, `UDATE`'s form.
pub const COMPILE_DATE: Field = (288, 6);
/// The time it was compiled, `hhmmss`.
pub const COMPILE_TIME: Field = (294, 6);
/// The compiler's level.
pub const COMPILER_LEVEL: Field = (300, 4);
/// The source file.
pub const SRC_FILE: Field = (304, 10);
/// The source file's library.
pub const SRC_LIB: Field = (314, 10);
/// The source member.
pub const SRC_MBR: Field = (324, 10);
/// The program holding the procedure.
pub const PGM: Field = (334, 10);
/// The module holding the procedure.
pub const MODULE: Field = (344, 10);
/// The current user profile.
pub const CUR_USER: Field = (358, 10);
/// The external error code, binary: zero.
pub const EXT_ERROR: Field = (368, 4);
/// The elements `XML-INTO` or `DATA-INTO` set, binary.
pub const XML_ELEMENTS: Field = (372, 8);
/// The internal job identifier.
pub const INTERNAL_JOB: Field = (380, 16);
/// The system name.
pub const SYSTEM: Field = (396, 8);

/// Every position, by the name the table in `docs/RPG.md` gives it.
pub const PSDS: &[(&str, Field)] = &[
    ("proc", PROC),
    ("status", STATUS),
    ("prev_status", PREV_STATUS),
    ("stmt", STMT),
    ("routine", ROUTINE),
    ("parms", PARMS),
    ("exc_type", EXC_TYPE),
    ("exc_num", EXC_NUM),
    ("pgm_lib", PGM_LIB),
    ("exc_data", EXC_DATA),
    ("job_date", JOB_DATE),
    ("job_century", JOB_CENTURY),
    ("last_file", LAST_FILE),
    ("last_file_status", LAST_FILE_STATUS),
    ("job", JOB),
    ("user", USER),
    ("job_num", JOB_NUM),
    ("run_date", RUN_DATE),
    ("sys_date", SYS_DATE),
    ("run_time", RUN_TIME),
    ("compile_date", COMPILE_DATE),
    ("compile_time", COMPILE_TIME),
    ("compiler_level", COMPILER_LEVEL),
    ("src_file", SRC_FILE),
    ("src_lib", SRC_LIB),
    ("src_mbr", SRC_MBR),
    ("pgm", PGM),
    ("module", MODULE),
    ("cur_user", CUR_USER),
    ("ext_error", EXT_ERROR),
    ("xml_elements", XML_ELEMENTS),
    ("internal_job", INTERNAL_JOB),
    ("system", SYSTEM),
];

/// `mmddyy` and `hhmmss` of a time, Unix seconds.
fn udate_time(unix: i64) -> (String, String, i64) {
    let days = crate::dates::days_of(1970, 1, 1) + unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    let (y, m, d) = crate::dates::civil(days);
    (
        format!("{m:02}{d:02}{:02}", y.rem_euclid(100)),
        format!("{:02}{:02}{:02}", secs / 3600, secs / 60 % 60, secs % 60),
        y,
    )
}

/// Put bytes at a PSDS position (1-based) when the structure has room.
fn put(ds: &mut [u8], pos: usize, data: &[u8]) {
    let from = pos - 1;
    if from + data.len() <= ds.len() {
        ds[from..from + data.len()].copy_from_slice(data);
    }
}

fn ebcdic(s: &str) -> Vec<u8> {
    s.chars()
        .map(|c| ccsid::byte_of(c).unwrap_or(0x40))
        .collect()
}

/// Text at a field, blank-padded to its length.
fn put_text(ds: &mut [u8], (pos, len): Field, s: &str) {
    let mut b = ebcdic(s);
    b.resize(len, 0x40);
    put(ds, pos, &b);
}

/// `_QRNX_PSDSINIT(ds, len, name, parms)`: the fixed fields at start.
pub extern "sysv64" fn psds_init(
    env: *mut Env,
    _argc: i64,
    _od: i64,
    ds: i64,
    len: i32,
    name: i64,
    parms: i32,
) {
    let n = usize::try_from(len).unwrap_or(0);
    if n == 0 {
        return;
    }
    let ds = bytes(ds.cast_unsigned(), n);
    let name = bytes(name.cast_unsigned(), 10).to_vec();
    put(ds, PROC.0, &name);
    put(ds, STATUS.0, &zoned(0, 5));
    put(ds, PREV_STATUS.0, &zoned(0, 5));
    put(ds, PARMS.0, &zoned(i128::from(parms), 3));
    let j = job(env);
    // Where a failed file operation of this module is noted.
    j.psds
        .insert(mi::storage::statics_of(env), (ds.as_ptr() as u64, n));
    put_text(ds, JOB, &j.ident.name);
    put_text(ds, USER, &j.ident.user);
    put_text(ds, JOB_NUM, &j.ident.number);
    put_text(ds, CUR_USER, &j.ident.user);
    put(ds, EXT_ERROR.0, &[0; 4]);
    put(ds, XML_ELEMENTS.0, &[0; 8]);
    put_text(
        ds,
        INTERNAL_JOB,
        &format!("{}{}", j.ident.number, j.ident.name),
    );
    put_text(ds, SYSTEM, &j.ident.system);
    // Today: the job's and the program's dates.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    let (udate, hms, year) = udate_time(now);
    put_text(ds, JOB_DATE, &format!("{}{year:04}", &udate[..4]));
    put_text(ds, JOB_CENTURY, &format!("{:02}", year / 100));
    put_text(ds, RUN_DATE, &udate);
    put_text(ds, SYS_DATE, &udate);
    put_text(ds, RUN_TIME, &hms);
    put_text(ds, COMPILER_LEVEL, "0001");
    // The program and module of the entry running.
    let Some(f) = j.act.frames.last() else { return };
    let Some(p) = f.program.clone() else { return };
    let (lib, pgm) = p.key.split_once('/').unwrap_or(("", p.key.as_str()));
    put_text(ds, PGM_LIB, lib);
    put_text(ds, PGM, pgm);
    if let Some((mi, _)) = p.proc_of(f.code)
        && let Some(m) = p.object.modules.get(mi as usize)
    {
        put_text(ds, MODULE, &m.module.name);
        let c = &m.module.create;
        put_text(ds, SRC_FILE, &c.src_file);
        put_text(ds, SRC_LIB, &c.src_lib);
        put_text(ds, SRC_MBR, &c.src_mbr);
        let (cdate, ctime, _) = udate_time(i64::try_from(m.module.created).unwrap_or(0));
        put_text(ds, COMPILE_DATE, &cdate);
        put_text(ds, COMPILE_TIME, &ctime);
    }
}

/// `_QRNX_USER(dst: char(10))`: the job's user profile, for `*USER`.
pub extern "sysv64" fn user(env: *mut Env, _argc: i64, _od: i64, dst: i64) {
    let name = format!("{:<10}", job(env).ident.user);
    bytes(dst.cast_unsigned(), 10).copy_from_slice(&ebcdic(&name[..10]));
}

/// `_QRNX_PSDSERR(ds, len, status)`: the exception the last handler
/// took into the PSDS and the last status.
pub extern "sysv64" fn psds_err(
    env: *mut Env,
    _argc: i64,
    _od: i64,
    ds: i64,
    len: i32,
    status: i64,
) {
    let j = job(env);
    let Some(e) = j.handled.last().cloned() else {
        return;
    };
    let st = i128::from(e.status);
    bytes(status.cast_unsigned(), 5).copy_from_slice(&zoned(st, 5));
    let n = usize::try_from(len).unwrap_or(0);
    if n == 0 {
        return;
    }
    let ds = bytes(ds.cast_unsigned(), n);
    // A file error leaves the program status as it was.
    if !e.is_file_error() {
        if n >= 15 {
            let old = ds[10..15].to_vec();
            put(ds, PREV_STATUS.0, &old);
        }
        put(ds, STATUS.0, &zoned(st, 5));
    }
    put_text(ds, STMT, &format!("{:08}", j.abi.cur_stmt));
    let id: Vec<char> = e.msgid.chars().collect();
    let ty: String = id.iter().take(3).collect();
    let num: String = id.iter().skip(3).take(4).collect();
    put_text(ds, EXC_TYPE, &ty);
    put_text(ds, EXC_NUM, &num);
    // A message without replacement data shows its text (pub400, SML006).
    let mut data = if e.data.iter().all(|&b| b == 0 || b == 0x40) {
        let (text, _, _) = j.describe_message(&e.msgid, &e.msgf, "*LIBL", &e.data);
        ccsid::to_ebcdic(&text).unwrap_or_default()
    } else {
        e.data.clone()
    };
    data.resize(EXC_DATA.1, 0x40);
    put(ds, EXC_DATA.0, &data);
}

/// `_QRNX_RERAISE()`: the exception the last handler took, sent again
/// as an escape to the running entry, where no handler waits for it.
pub extern "sysv64" fn reraise(env: *mut Env, _argc: i64, _od: i64) {
    let j = job(env);
    let Some(e) = j.handled.last().cloned() else {
        return;
    };
    let _ = j.send_message(
        &e.msgid,
        &e.msgf,
        "*LIBL",
        e.data,
        qir::MsgType::Escape,
        mi::QueueRef::Same,
    );
}

/// `_QRNX_FILEERR(status, file)`: a file operation's error that neither
/// `(E)` nor an error indicator takes, sent as the escape `RNXnnnn` of
/// its status to the running entry; the file name is its data's `&7`.
pub extern "sysv64" fn file_err(env: *mut Env, _argc: i64, _od: i64, status: i32, file: i64) {
    let j = job(env);
    let mut data = vec![0x40; 47];
    data.extend([0, 0]);
    data.extend_from_slice(bytes(file.cast_unsigned(), 10));
    let id = format!("RNX{:04}", status.clamp(0, 9999));
    let _ = j.send_message(
        &id,
        "QRNXMSG",
        "*LIBL",
        data,
        qir::MsgType::Escape,
        mi::QueueRef::Same,
    );
}
