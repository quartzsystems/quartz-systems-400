// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The runtime behind `dbopen`, `dbio`, `dbclose`, `dspio`/`prtio`,
//! `dtaara`, `dtaq` and `rslvsp`: files are opened per activation and
//! module, the information data structure is kept current after every
//! operation, and data objects go through the job's data source. A
//! printer file opens a spooled file through the job's spool sink and
//! runs its line printer here.

#![allow(
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::single_match_else
)]

use codegen::Cond;
use codegen::abi::Env;
use qdecimal::{Decimal, Packed, Rounding, Zoned};
use qir::Type;

use super::core::raise_on;
use super::mem::{bytes, env as env_of, job, ty};
use crate::io::display::DisplayInput;
use crate::io::spool::PrinterState;
use crate::io::{
    DataAreaKind, DataAreaValue, FileInfo, IoFail, IoOp, IoRequest, IoResult, KeyRef, OpenSpec,
};
use crate::job::{FileKey, FileState, Job};
use crate::msg::QueueRef;
use crate::space::{FatPtr, PtrKind};

/// RPG status for an operation on a file that is not open.
const CLOSED: i32 = 1211;
/// RPG status for an unsupported device operation.
const NO_DEVICE: i32 = 1299;

/// The running entry's file declaration and the key of its state.
fn file_of(env: *mut Env, file: i64) -> Option<(FileKey, qir::FileRef)> {
    with_file(env, file, |key, fr| (key, fr.clone()))
}

/// The running entry's file key alone, without copying the declaration.
fn file_key_of(env: *mut Env, file: i64) -> Option<FileKey> {
    with_file(env, file, |key, _| key)
}

/// The running entry's file (or, for a file parameter, the caller's), given to `f`.
fn with_file<T>(
    env: *mut Env,
    file: i64,
    f: impl FnOnce(FileKey, &qir::FileRef) -> T,
) -> Option<T> {
    let j = job(env);
    let statics = env_of(env).statics as u64;
    let fr = j.act.frames.last()?;
    let p = fr.program.as_ref()?;
    let (mi, _) = p.proc_of(fr.code)?;
    let decl = p.object.modules[mi as usize]
        .module
        .ir
        .files
        .get(usize::try_from(file).ok()?)?;
    let key = FileKey {
        statics,
        module: mi,
        file: u32::try_from(file).ok()?,
    };
    // A file parameter is the caller's file.
    if let Some((_, _, h)) = j.file_binds.iter().rev().find(|(_, k, _)| *k == key) {
        let (k, d) = j.file_handles.get(*h)?;
        return Some(f(*k, d));
    }
    Some(f(key, decl))
}

/// `file_ref(env, file) -> handle`.
pub extern "sysv64" fn file_ref(env: *mut Env, file: i64) -> i32 {
    let Some((key, fr)) = file_of(env, file) else {
        raise_on(job(env), Cond::Mch3601);
        return -1;
    };
    let j = job(env);
    let i = match j.file_handles.iter().position(|(k, _)| *k == key) {
        Some(i) => i,
        None => {
            j.file_handles.push((key, fr));
            j.file_handles.len() - 1
        }
    };
    i32::try_from(i).unwrap_or(-1)
}

/// `file_bind(env, file, handle)`.
pub extern "sysv64" fn file_bind(env: *mut Env, file: i64, handle: i64) {
    let j = job(env);
    let h = usize::try_from(handle)
        .ok()
        .filter(|h| *h < j.file_handles.len());
    let statics = env_of(env).statics as u64;
    let module = j.act.frames.last().and_then(|f| {
        f.program
            .as_ref()
            .and_then(|p| p.proc_of(f.code))
            .map(|(m, _)| m)
    });
    let (Some(h), Some(module), Ok(file)) = (h, module, u32::try_from(file)) else {
        raise_on(j, Cond::Mch3601);
        return;
    };
    let depth = j.depth;
    j.file_binds.push((
        depth,
        FileKey {
            statics,
            module,
            file,
        },
        h,
    ));
}

/// Send an I/O failure as an escape to the running entry.
fn escape(j: &mut Job, f: &IoFail) {
    let _ = j.send_message(
        &f.msgid,
        "QCPFMSG",
        "QSYS",
        f.data.clone(),
        qir::MsgType::Escape,
        QueueRef::Same,
    );
}

/// Zoned digits of a status.
fn zoned5(status: u16) -> [u8; 5] {
    let s = format!("{status:05}");
    let mut out = [0xF0; 5];
    for (o, c) in out.iter_mut().zip(s.bytes()) {
        *o = 0xF0 | (c - b'0');
    }
    out
}

fn put(buf: &mut [u8], off: usize, data: &[u8]) {
    if off + data.len() <= buf.len() {
        buf[off..off + data.len()].copy_from_slice(data);
    }
}

fn put_text(buf: &mut [u8], off: usize, n: usize, s: &str) {
    let mut b = ccsid::to_ebcdic(s).unwrap_or_default();
    b.resize(n, 0x40);
    put(buf, off, &b);
}

/// Keep the information data structure current (`crate::io::infds`).
fn write_infds(
    addr: u64,
    len: usize,
    info: &FileInfo,
    r: &IoResult,
    open: bool,
    opcode: &str,
    stmt: u32,
) {
    use crate::io::infds as at;
    if addr == 0 || len == 0 {
        return;
    }
    let buf = bytes(addr.cast_signed(), len);
    let text = |buf: &mut [u8], (off, n): (usize, usize), s: &str| put_text(buf, off, n, s);
    text(buf, at::FILE, &info.file);
    text(buf, at::OPEN, if open { "1" } else { "0" });
    text(buf, at::EOF, if r.eof { "1" } else { "0" });
    put(buf, at::STATUS.0, &zoned5(r.status));
    text(buf, at::OPCODE, opcode);
    text(buf, at::ROUTINE, "*INIT");
    text(buf, at::STMT, &format!("{stmt:08}"));
    let format = if r.format.is_empty() {
        &info.format
    } else {
        &r.format
    };
    text(buf, at::RECORD, format);
    text(buf, at::MSGID, r.msgid.as_deref().unwrap_or(""));
    text(buf, at::ODP_FILE, &info.file);
    text(buf, at::ODP_LIB, &info.lib);
    put(
        buf,
        at::RECLEN.0,
        &u16::try_from(info.rec_len)
            .unwrap_or(u16::MAX)
            .to_be_bytes(),
    );
    let member = if r.member.is_empty() {
        &info.member
    } else {
        &r.member
    };
    text(buf, at::MEMBER, member);
    if !info.access.is_empty() {
        db_open_feedback(buf, info);
    }
    // The I/O feedback is the operations' own: an open or a close
    // leaves it.
    if matches!(opcode, "OPEN" | "CLOSE" | "OPEN F" | "CLOSEF") {
        return;
    }
    put(
        buf,
        at::RRN.0,
        &u32::try_from(r.rrn).unwrap_or(u32::MAX).to_be_bytes(),
    );
    put(buf, at::KEY.0, &r.key);
}

/// A database file's open feedback.
fn db_open_feedback(buf: &mut [u8], info: &FileInfo) {
    use crate::io::infds as at;
    let be16 = |n: u16| n.to_be_bytes();
    put(
        buf,
        at::ODP_TYPE.0,
        &ccsid::to_ebcdic("DB").unwrap_or_default(),
    );
    put(buf, at::SPOOL_FILE.0, &[0; 10]);
    put(buf, at::SPOOL_NUM.0, &[0; 2]);
    put(buf, at::KEYLEN.0, &be16(info.key_len));
    put(buf, at::FILE_TYPE.0, &be16(21));
    put(
        buf,
        at::RECORDS.0,
        &u32::try_from(info.records)
            .unwrap_or(u32::MAX)
            .to_be_bytes(),
    );
    put_text(buf, at::ACCESS.0, at::ACCESS.1, &info.access);
    put_text(
        buf,
        at::DUPKEY.0,
        1,
        if info.access == "KU" { "U" } else { "D" },
    );
    put_text(buf, at::SOURCE.0, 1, if info.source { "Y" } else { "N" });
    put(buf, at::BLOCKED.0, &be16(1));
    put(buf, at::OPEN_COUNT.0, &be16(1));
    put(buf, at::BASED_MBRS.0, &be16(1));
    put(buf, at::NUM_DEVS.0, &be16(1));
    put_text(buf, at::DEV_NAME.0, at::DEV_NAME.1, "DATABASE");
}

/// A database operation's I/O and database feedback.
fn db_io_feedback(addr: u64, len: usize, info: &FileInfo, r: &IoResult, c: crate::job::IoCounts) {
    use crate::io::infds as at;
    if addr == 0 || len == 0 || info.access.is_empty() {
        return;
    }
    let buf = bytes(addr.cast_signed(), len);
    let be16 = |n: u16| n.to_be_bytes();
    let be32 = |n: u32| n.to_be_bytes();
    put(buf, at::IO_OFFSET.0, &be16(144));
    put(buf, at::WRITES.0, &be32(c.writes));
    put(buf, at::READS.0, &be32(c.reads));
    put(buf, at::WRITE_READS.0, &be32(0));
    put(buf, at::OTHERS.0, &be32(c.others));
    put(buf, at::CUR_OP.0, &[c.op]);
    let format = if r.format.is_empty() {
        &info.format
    } else {
        &r.format
    };
    put_text(buf, at::IO_FORMAT.0, at::IO_FORMAT.1, format);
    put(buf, at::IO_LEN.0, &be32(info.rec_len));
    put(buf, at::DB_SIZE.0, &be32(38));
    put(buf, at::LOCKED.0, &be16(c.locked));
    put(buf, at::NUM_KEYS.0, &be16(info.key_fields));
    put(buf, at::DB_KEYLEN.0, &be16(info.key_len));
    put(buf, at::MBR_NUM.0, &be16(1));
}

/// The file feedback's operation: five letters and `F` (by file) or
/// `R` (by record format).
fn opcode6(name: &str, by_format: bool) -> String {
    let five: String = name.chars().take(5).collect();
    format!("{five:<5}{}", if by_format { 'R' } else { 'F' })
}

/// Count a database operation for the INFDS.
fn count(c: &mut crate::job::IoCounts, op: IoOp, r: &IoResult, nolock: bool) {
    let failed = r.status >= 1000;
    c.op = match op {
        IoOp::Read => 0x01,
        IoOp::ReadP => 0x02,
        IoOp::Chain | IoOp::SetLL | IoOp::SetGT => 0x03,
        IoOp::Write => 0x05,
        IoOp::Update => 0x07,
        IoOp::Delete => 0x08,
        IoOp::ReadE => 0x0D,
        IoOp::ReadPE => 0x0E,
        IoOp::Unlock | IoOp::Feod => c.op,
    };
    if failed {
        return;
    }
    match op {
        IoOp::Read | IoOp::ReadP | IoOp::ReadE | IoOp::ReadPE => c.reads += 1,
        IoOp::Chain if r.found => c.reads += 1,
        IoOp::Write => c.writes += 1,
        IoOp::Update | IoOp::Delete => c.others += 1,
        _ => {}
    }
    // A record read for update stays locked until the next operation.
    let read = matches!(
        op,
        IoOp::Read | IoOp::ReadP | IoOp::ReadE | IoOp::ReadPE | IoOp::Chain
    );
    c.locked = u16::from(read && c.update && !nolock && r.record.is_some() && !r.eof);
}

/// The running entry's activation group.
fn actgrp(j: &Job) -> String {
    j.act
        .frames
        .last()
        .and_then(|f| j.act.groups().find(|g| g.id == f.ag))
        .map_or_else(|| "*DFTACTGRP".into(), |g| g.name.clone())
}

/// Open a printer file: a spooled file through the job's sink.
fn open_printer(j: &mut Job, key: FileKey, fr: &qir::FileRef, infds: u64, infds_len: usize) -> i32 {
    let info = FileInfo {
        file: fr.file.clone(),
        lib: fr.lib.clone(),
        ..FileInfo::default()
    };
    let ag = actgrp(j);
    let opened = match j.spool.as_mut() {
        Some(s) => s.open(&fr.file, &fr.lib, &ag),
        None => Err(IoFail::new(1299, "CPF4101", &[&fr.file, &fr.lib])),
    };
    match opened {
        Ok(mut o) => {
            // The program's page length and overflow line, if it gives them.
            if fr.form.0 != 0 {
                o.prtf.page_len = fr.form.0;
                o.prtf.ovrflw = o.prtf.ovrflw.min(fr.form.0);
            }
            if fr.form.1 != 0 {
                o.prtf.ovrflw = fr.form.1;
            }
            write_infds(
                infds,
                infds_len,
                &info,
                &IoResult::default(),
                true,
                "OPEN",
                j.abi.cur_stmt,
            );
            j.files.insert(
                key,
                FileState {
                    handle: o.id,
                    infds,
                    infds_len,
                    info,
                    printer: Some(Box::new(PrinterState::new(o))),
                    display: false,
                    fb: 0,
                    counts: crate::job::IoCounts::default(),
                },
            );
            0
        }
        Err(f) => {
            let r = IoResult {
                status: f.status,
                msgid: Some(f.msgid.clone()),
                ..IoResult::default()
            };
            write_infds(infds, infds_len, &info, &r, false, "OPEN", j.abi.cur_stmt);
            escape(j, &f);
            i32::from(f.status)
        }
    }
}

/// Open a file through its Open Access handler.
fn open_handler(
    j: &mut Job,
    key: FileKey,
    fr: &qir::FileRef,
    oa: crate::io::oa::OaFile,
    infds: u64,
    infds_len: usize,
) -> i32 {
    let opened = oa.borrow_mut().open(j, fr);
    match opened {
        Ok(info) => {
            write_infds(
                infds,
                infds_len,
                &info,
                &IoResult::default(),
                true,
                "OPEN",
                j.abi.cur_stmt,
            );
            j.files.insert(
                key,
                FileState {
                    handle: 0,
                    infds,
                    infds_len,
                    info,
                    printer: None,
                    display: false,
                    fb: 0,
                    counts: crate::job::IoCounts::default(),
                },
            );
            j.oa_files.insert(key, oa);
            0
        }
        Err(f) => {
            let info = FileInfo {
                file: fr.file.clone(),
                lib: fr.lib.clone(),
                ..FileInfo::default()
            };
            let r = IoResult {
                status: f.status,
                msgid: Some(f.msgid.clone()),
                ..IoResult::default()
            };
            write_infds(infds, infds_len, &info, &r, false, "OPEN", j.abi.cur_stmt);
            i32::from(f.status)
        }
    }
}

/// A device operation of a handler file: its status (with the overflow
/// as 1 for a printer), the record read copied back.
fn handler_dev(
    j: &mut Job,
    oa: &crate::io::oa::OaFile,
    req: &crate::io::oa::DevRequest,
    rec: i64,
    rec_len: usize,
) -> i32 {
    let r = oa.borrow_mut().dev(j, req);
    if let Some(input) = &r.input
        && rec != 0
    {
        let dst = bytes(rec, rec_len);
        let n = input.len().min(rec_len);
        dst[..n].copy_from_slice(&input[..n]);
    }
    if r.status != 0 {
        return i32::from(r.status);
    }
    i32::from(r.overflow)
}

/// Open a display file through the job's display source.
fn open_display(
    j: &mut Job,
    key: FileKey,
    fr: &qir::FileRef,
    infds: u64,
    infds_len: usize,
    rpg: bool,
) -> i32 {
    let mut info = FileInfo {
        file: fr.file.clone(),
        lib: fr.lib.clone(),
        ..FileInfo::default()
    };
    let ag = actgrp(j);
    let opened = match j.display.as_mut() {
        Some(d) => d.open(&fr.file, &fr.lib, &ag),
        // A job without a display (a batch job): the open fails.
        None => Err(IoFail::new(1217, "CPF4101", &[&fr.file, &fr.lib])),
    };
    let no_display = j.display.is_none();
    match opened {
        Ok(o) => {
            info.lib = o.lib;
            write_infds(
                infds,
                infds_len,
                &info,
                &IoResult::default(),
                true,
                "OPEN",
                j.abi.cur_stmt,
            );
            j.files.insert(
                key,
                FileState {
                    handle: o.handle,
                    infds,
                    infds_len,
                    info,
                    printer: None,
                    display: true,
                    fb: 0,
                    counts: crate::job::IoCounts::default(),
                },
            );
            0
        }
        Err(f) => {
            let r = IoResult {
                status: f.status,
                msgid: Some(f.msgid.clone()),
                ..IoResult::default()
            };
            write_infds(infds, infds_len, &info, &r, false, "OPEN", j.abi.cur_stmt);
            // An RPG module keeps a batch job's failure as the status.
            if !(rpg && no_display) {
                escape(j, &f);
            }
            i32::from(f.status)
        }
    }
}

/// `db_open(env, file, infds, infds_desc) -> status`.
#[allow(clippy::too_many_lines)]
pub extern "sysv64" fn db_open(env: *mut Env, file: i64, infds: i64, infds_desc: i64) -> i32 {
    let Some((key, fr)) = file_of(env, file) else {
        raise_on(job(env), Cond::Mch3601);
        return CLOSED;
    };
    let j = job(env);
    let infds_len = if infds == 0 {
        0
    } else {
        usize::try_from(ty(infds_desc).size()).unwrap_or(0)
    };
    if let Some(oa) = j.oa_next.take() {
        return open_handler(j, key, &fr, oa, infds.cast_unsigned(), infds_len);
    }
    if fr.dev == qir::FileDev::Printer {
        return open_printer(j, key, &fr, infds.cast_unsigned(), infds_len);
    }
    if fr.dev == qir::FileDev::Display {
        let rpg = module_lang(env) == qir::Lang::Rpgle;
        let j = job(env);
        return open_display(j, key, &fr, infds.cast_unsigned(), infds_len, rpg);
    }
    let spec = OpenSpec {
        triggers: true,
        file: fr.file.clone(),
        lib: fr.lib.clone(),
        usage: fr.usage,
        keyed: fr.keyed,
        lvlchk: fr.lvlchk.then(|| {
            fr.formats
                .iter()
                .filter_map(|f| f.level.clone().map(|l| (f.name.clone(), l)))
                .collect()
        }),
        member: None,
        actgrp: actgrp(j),
        commit: std::mem::take(&mut j.commit_next),
    };
    // Under debug (a program named by STRDBG) with UPDPROD(*NO), a
    // production file is not changed.
    if j.debug
        .as_ref()
        .is_some_and(|d| !d.updprod && !d.programs.is_empty())
        && spec.usage != qir::FileUsage::Input
        && !spec.lib.eq_ignore_ascii_case("QTEMP")
    {
        let f = IoFail::new(1299, "CPD9D0B", &[&fr.file, &fr.lib]);
        escape(j, &f);
        return i32::from(f.status);
    }
    let Some(io) = j.io.as_mut() else {
        let f = IoFail::new(1299, "CPF4101", &[&fr.file, &fr.lib]);
        escape(j, &f);
        return i32::from(f.status);
    };
    match io.open(&spec) {
        Ok((handle, info)) => {
            let r = IoResult::default();
            write_infds(
                infds.cast_unsigned(),
                infds_len,
                &info,
                &r,
                true,
                "OPEN F",
                j.abi.cur_stmt,
            );
            j.files.insert(
                key,
                FileState {
                    handle,
                    infds: infds.cast_unsigned(),
                    infds_len,
                    info,
                    printer: None,
                    display: false,
                    fb: 0,
                    counts: crate::job::IoCounts {
                        update: matches!(fr.usage, qir::FileUsage::Update | qir::FileUsage::All),
                        ..crate::job::IoCounts::default()
                    },
                },
            );
            0
        }
        Err(f) => {
            let info = FileInfo {
                file: fr.file.clone(),
                lib: fr.lib.clone(),
                ..FileInfo::default()
            };
            let r = IoResult {
                status: f.status,
                msgid: Some(f.msgid.clone()),
                ..IoResult::default()
            };
            write_infds(
                infds.cast_unsigned(),
                infds_len,
                &info,
                &r,
                false,
                "OPEN",
                j.abi.cur_stmt,
            );
            note_psds(env, &fr.file, i32::from(f.status), "OPEN F");
            // RPG takes the status (01216, 01217); CL the escape.
            if module_lang(env) != qir::Lang::Rpgle {
                escape(job(env), &f);
            }
            i32::from(f.status)
        }
    }
}

/// `db_close(env, file) -> status`.
pub extern "sysv64" fn db_close(env: *mut Env, file: i64) -> i32 {
    let Some((key, _)) = file_of(env, file) else {
        return CLOSED;
    };
    let j = job(env);
    let Some(mut state) = j.files.remove(&key) else {
        return CLOSED;
    };
    let oa = j.oa_files.remove(&key);
    let r = if let Some(oa) = oa {
        oa.borrow_mut().close(j)
    } else if let Some(p) = state.printer.as_mut() {
        let closed = j.spool.as_mut().map(|s| p.close(s.as_mut()));
        match closed {
            Some(Err(f)) => IoResult {
                status: f.status,
                msgid: Some(f.msgid),
                ..IoResult::default()
            },
            _ => IoResult::default(),
        }
    } else if state.display {
        match j.display.as_mut().map(|d| d.close(state.handle)) {
            Some(Err(f)) => IoResult {
                status: f.status,
                msgid: Some(f.msgid),
                ..IoResult::default()
            },
            _ => IoResult::default(),
        }
    } else {
        j.io.as_mut()
            .map(|io| io.close(state.handle))
            .unwrap_or_default()
    };
    write_infds(
        state.infds,
        state.infds_len,
        &state.info,
        &r,
        false,
        if state.info.access.is_empty() {
            "CLOSE"
        } else {
            "CLOSEF"
        },
        j.abi.cur_stmt,
    );
    i32::from(r.status)
}

/// `db_io(env, file, op, rec, rec_desc, key, key_desc, rrn, fmt,
/// nolock) -> status`.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_lines)]
pub extern "sysv64" fn db_io(
    env: *mut Env,
    file: i64,
    op: i64,
    rec: i64,
    rec_desc: i64,
    key: i64,
    key_desc: i64,
    rrn: i64,
    fmt: i64,
    nolock: i64,
    nulls: i64,
    nulls_desc: i64,
) -> i32 {
    let Some(fkey) = file_key_of(env, file) else {
        return CLOSED;
    };
    if op == codegen::rt::DB_FEEDBACK {
        return job(env).files.get(&fkey).map_or(0, |s| s.fb | 8);
    }
    let Some(op) = IoOp::from_code(op) else {
        raise_on(job(env), Cond::Mch3601);
        return CLOSED;
    };
    let j = job(env);
    let Some(state) = j.files.get(&fkey) else {
        if let Some((_, fr)) = file_of(env, file) {
            note_psds(env, &fr.file, CLOSED, &opcode6(op.name(), fmt != 0));
        }
        return CLOSED;
    };
    let (handle, infds, infds_len, info) = (
        state.handle,
        state.infds,
        state.infds_len,
        // Copied only when an INFDS shows it.
        (state.infds != 0 && state.infds_len != 0).then(|| state.info.clone()),
    );
    let rec_len = if rec == 0 {
        0
    } else {
        usize::try_from(ty(rec_desc).size()).unwrap_or(0)
    };
    let record: Option<Vec<u8>> = (rec != 0 && (op == IoOp::Write || op == IoOp::Update))
        .then(|| bytes(rec, rec_len).to_vec());
    let key_bytes: Vec<u8> = if key == 0 {
        Vec::new()
    } else {
        let n = usize::try_from(ty(key_desc).size()).unwrap_or(0);
        bytes(key, n).to_vec()
    };
    let keyref = if key != 0 {
        KeyRef::Fields(&key_bytes)
    } else if rrn > 0 {
        KeyRef::Rrn(rrn.cast_unsigned())
    } else {
        match rrn {
            -1 => KeyRef::Start,
            -2 => KeyRef::End,
            -3 => KeyRef::LoVal,
            -4 => KeyRef::HiVal,
            _ => KeyRef::None,
        }
    };
    let format = (fmt != 0).then(|| ccsid::decode_trimmed(bytes(fmt, 10)));
    let nulls_len = if nulls == 0 {
        0
    } else {
        usize::try_from(ty(nulls_desc).size()).unwrap_or(0)
    };
    let null_map: Option<Vec<u8>> = (nulls != 0 && (op == IoOp::Write || op == IoOp::Update))
        .then(|| bytes(nulls, nulls_len).to_vec());
    let req = IoRequest {
        op,
        record: record.as_deref(),
        key: keyref,
        format: format.as_deref(),
        nolock: nolock != 0,
        nulls: null_map.as_deref(),
        resume: None,
    };
    let r = if let Some(oa) = j.oa_files.get(&fkey).cloned() {
        oa.borrow_mut().io(j, &req)
    } else {
        if j.io.is_none() {
            return CLOSED;
        }
        // Trigger programs run here, in the job.
        crate::io::trigger::run(j, &req, &mut |j, rq| match j.io.as_mut() {
            Some(io) => io.io(handle, rq),
            None => crate::io::IoResult {
                status: db::odp::status::CLOSED,
                ..crate::io::IoResult::default()
            },
        })
    };
    if let Some(data) = &r.record
        && rec != 0
    {
        let buf = bytes(rec, rec_len);
        let n = rec_len.min(data.len());
        buf[..n].copy_from_slice(&data[..n]);
        if n < rec_len {
            buf[n..].fill(0x40);
        }
        // The record's null map, a field not given none.
        if nulls != 0 {
            let out = bytes(nulls, nulls_len);
            out.fill(0xF0);
            if let Some(m) = &r.nulls {
                let k = m.len().min(nulls_len);
                out[..k].copy_from_slice(&m[..k]);
            }
        }
    }
    let counts = j.files.get_mut(&fkey).map(|st| {
        st.fb = i32::from(r.eof) | i32::from(r.found) << 1 | i32::from(r.equal) << 2;
        count(&mut st.counts, op, &r, nolock != 0);
        st.counts
    });
    if let Some(info) = &info {
        let name = if info.access.is_empty() {
            op.name().to_string()
        } else {
            opcode6(op.name(), format.is_some())
        };
        write_infds(infds, infds_len, info, &r, true, &name, j.abi.cur_stmt);
        if let Some(c) = counts {
            db_io_feedback(infds, infds_len, info, &r, c);
        }
    }
    if r.status >= 1000
        && let Some(st) = job(env).files.get(&fkey)
    {
        let f = st.info.file.clone();
        note_psds(
            env,
            &f,
            i32::from(r.status),
            &opcode6(op.name(), format.is_some()),
        );
    }
    i32::from(r.status)
}

/// `dev_io(env, file, op, fmt, rec, rec_desc) -> status`. A printer
/// file's `WRITE` prints the record: 0, or 1 when the carriage reached
/// the overflow line. A display file's `WRITE` (op 0), `READ` (1) and
/// `EXFMT` (2) go to the job's display source; a read copies the input
/// buffer back over the record and leaves the attention identifier,
/// cursor and subfile record number in the information data structure.
/// A display file that is not open yet opens with its first operation,
/// as CL's do.
pub extern "sysv64" fn dev_io(
    env: *mut Env,
    file: i64,
    op: i64,
    fmt: i64,
    rec: i64,
    rec_desc: i64,
) -> i32 {
    let Some((key, fr)) = file_of(env, file) else {
        return CLOSED;
    };
    let j = job(env);
    if !j.files.contains_key(&key) && fr.dev == qir::FileDev::Display {
        let st = open_display(j, key, &fr, 0, 0, false);
        if st != 0 {
            return st;
        }
    }
    let format = if fmt == 0 {
        String::new()
    } else {
        ccsid::decode_trimmed(bytes(fmt, 10))
    };
    let rec_len = if rec == 0 {
        0
    } else {
        usize::try_from(ty(rec_desc).size()).unwrap_or(0)
    };
    let record = if rec == 0 {
        Vec::new()
    } else {
        bytes(rec, rec_len).to_vec()
    };
    if let Some(oa) = j.oa_files.get(&key).cloned() {
        let req = crate::io::oa::DevRequest {
            op: if fr.dev == qir::FileDev::Display {
                op
            } else {
                0
            },
            format,
            record,
            control: None,
        };
        return handler_dev(j, &oa, &req, rec, rec_len);
    }
    let Some(state) = j.files.get_mut(&key) else {
        return CLOSED;
    };
    if state.display {
        return display_io(j, key, op, &format, rec, rec_len, &record);
    }
    let Some(p) = state.printer.as_mut() else {
        return NO_DEVICE;
    };
    let Some(sink) = j.spool.as_mut() else {
        return NO_DEVICE;
    };
    match p.write(sink.as_mut(), &format, &record) {
        Ok(over) => i32::from(over),
        Err(f) => {
            escape(j, &f);
            i32::from(f.status)
        }
    }
}

/// `prt_ctl(env, file, fmt, rec, rec_desc, ctl) -> status`: one line of
/// a printer file with the program's carriage control, `ctl` packing
/// space before, space after, skip before and skip after in 16 bits
/// each from the top. 0, or 1 when the carriage reached the overflow
/// line.
pub extern "sysv64" fn prt_ctl(
    env: *mut Env,
    file: i64,
    _fmt: i64,
    rec: i64,
    rec_desc: i64,
    ctl: i64,
) -> i32 {
    let Some((key, _)) = file_of(env, file) else {
        return CLOSED;
    };
    let j = job(env);
    let rec_len = if rec == 0 {
        0
    } else {
        usize::try_from(ty(rec_desc).size()).unwrap_or(0)
    };
    let record = if rec == 0 {
        Vec::new()
    } else {
        bytes(rec, rec_len).to_vec()
    };
    let word = ctl.cast_unsigned();
    let part = |shift: u32| u16::try_from((word >> shift) & 0xFFFF).unwrap_or(0);
    if let Some(oa) = j.oa_files.get(&key).cloned() {
        let req = crate::io::oa::DevRequest {
            op: 0,
            format: String::new(),
            record,
            control: Some([part(48), part(32), part(16), part(0)]),
        };
        return handler_dev(j, &oa, &req, 0, 0);
    }
    let control = spool::printer::Control {
        space_before: part(48),
        space_after: part(32),
        skip_before: part(16),
        skip_after: part(0),
    };
    let Some(state) = j.files.get_mut(&key) else {
        return CLOSED;
    };
    let Some(p) = state.printer.as_mut() else {
        return NO_DEVICE;
    };
    let Some(sink) = j.spool.as_mut() else {
        return NO_DEVICE;
    };
    match p.write_ctl(sink.as_mut(), &record, control) {
        Ok(over) => i32::from(over),
        Err(f) => {
            escape(j, &f);
            i32::from(f.status)
        }
    }
}

/// A display file operation: the write, the read, or both.
fn display_io(
    j: &mut Job,
    key: FileKey,
    op: i64,
    format: &str,
    rec: i64,
    rec_len: usize,
    record: &[u8],
) -> i32 {
    let Some(state) = j.files.get(&key) else {
        return CLOSED;
    };
    let handle = state.handle;
    let (infds, infds_len, info) = (state.infds, state.infds_len, state.info.clone());
    let Some(d) = j.display.as_mut() else {
        return NO_DEVICE;
    };
    let r = match op {
        1 => d.write(handle, format, record, &[]).map(|()| None),
        2 => d.read(handle, format).map(Some),
        _ => d.exfmt(handle, format, record, &[]).map(Some),
    };
    match r {
        Ok(input) => {
            let mut fb = IoResult::default();
            let shown = input.clone();
            if let Some(input) = input {
                if rec != 0 {
                    let dst = bytes(rec, rec_len);
                    let n = input.record.len().min(rec_len);
                    dst[..n].copy_from_slice(&input.record[..n]);
                }
                fb.format = input.format;
                fb.rrn = u64::from(input.sfl_rrn);
                fb.key = vec![
                    input.aid,
                    u8::try_from(input.cursor.0).unwrap_or(0),
                    u8::try_from(input.cursor.1).unwrap_or(0),
                ];
            }
            write_infds(infds, infds_len, &info, &fb, false, "DSPIO", j.abi.cur_stmt);
            // The display's feedback too: the AID at 369, the cursor at
            // 370-371, as `dsp_io` writes it.
            if let Some(i) = &shown {
                write_dsp_infds(infds, infds_len, i);
            }
            0
        }
        Err(f) if f.status == IoFail::REQUEST_ENDED => {
            j.cancel_request(&f.msgid, "QCPFMSG", f.data);
            0
        }
        Err(f) => {
            escape(j, &f);
            i32::from(f.status)
        }
    }
}

/// The display-specific part of the information data structure: the
/// attention identifier at 368, the cursor row and column at 369, the
/// data length at 371, the subfile record number at 375, the lowest
/// one displayed at 377, the subfile's record count at 379 and the
/// major and minor return code at 400.
fn write_dsp_infds(addr: u64, len: usize, input: &DisplayInput) {
    if addr == 0 || len == 0 {
        return;
    }
    let buf = bytes(addr.cast_signed(), len);
    put(buf, 368, &[input.aid]);
    put(
        buf,
        369,
        &[
            u8::try_from(input.cursor.0).unwrap_or(0),
            u8::try_from(input.cursor.1).unwrap_or(0),
        ],
    );
    put(
        buf,
        371,
        &u32::try_from(input.record.len()).unwrap_or(0).to_be_bytes(),
    );
    let half = |n: u32| u16::try_from(n).unwrap_or(u16::MAX).to_be_bytes();
    put(buf, 375, &half(input.sfl_rrn));
    put(buf, 377, &half(input.sfl_top));
    put(buf, 379, &half(input.sfl_count));
    put_text(buf, 400, 4, "0000");
}

/// `dsp_io(env, file, op, fmt, rec, rec_desc, rrn, inds, inds_desc) ->
/// status`: a display file's `WRITE` (1; at `rrn` for a subfile
/// record), `READ` (2; an empty format reads the last one written),
/// `EXFMT` (3), subfile `CHAIN` (4), `UPDATE` (5) and `READC` (6). A
/// read copies the input buffer over the record and the response
/// indicators into the separate indicator area; the feedback keeps the
/// attention identifier and the subfile record number for `dbfb`, and
/// the information data structure its display part. `CHAIN` that finds
/// nothing clears the found bit, `READC` at the end sets end of file.
#[allow(clippy::too_many_arguments)]
pub extern "sysv64" fn dsp_io(
    env: *mut Env,
    file: i64,
    op: i64,
    fmt: i64,
    rec: i64,
    rec_desc: i64,
    rrn: i64,
    inds: i64,
    inds_desc: i64,
) -> i32 {
    let Some((key, fr)) = file_of(env, file) else {
        return CLOSED;
    };
    let j = job(env);
    // RPG keeps an I/O failure as a status; CL's is an escape.
    let rpg = module_lang(env) == qir::Lang::Rpgle;
    if !j.files.contains_key(&key) && fr.dev == qir::FileDev::Display && !rpg {
        // A CL program's file opens with its first operation.
        let st = open_display(j, key, &fr, 0, 0, false);
        if st != 0 {
            return st;
        }
    }
    let format = if fmt == 0 {
        String::new()
    } else {
        ccsid::decode_trimmed(bytes(fmt, 10))
    };
    let size = |p: i64, d: i64| {
        if p == 0 {
            0
        } else {
            usize::try_from(ty(d).size()).unwrap_or(0)
        }
    };
    let rec_len = size(rec, rec_desc);
    let inds_len = size(inds, inds_desc);
    let record = if rec == 0 {
        Vec::new()
    } else {
        bytes(rec, rec_len).to_vec()
    };
    let area = if inds == 0 {
        Vec::new()
    } else {
        bytes(inds, inds_len).to_vec()
    };
    if let Some(oa) = j.oa_files.get(&key).cloned() {
        // The display operations' codes, past 10 (`DevRequest::op`).
        let req = crate::io::oa::DevRequest {
            op: op + 10,
            format,
            record,
            control: None,
        };
        let _ = area;
        return handler_dev(j, &oa, &req, rec, rec_len);
    }
    let Some(state) = j.files.get(&key) else {
        return CLOSED;
    };
    if !state.display {
        return NO_DEVICE;
    }
    let (handle, infds, infds_len, info) = (
        state.handle,
        state.infds,
        state.infds_len,
        state.info.clone(),
    );
    let Some(d) = j.display.as_mut() else {
        return NO_DEVICE;
    };
    let n = u32::try_from(rrn).unwrap_or(0);
    // read that found nothing.
    let read = |o: Option<DisplayInput>| o.map_or(Got::None, Got::Record);
    let r: Result<Got, IoFail> = match op {
        1 if n > 0 => d
            .sfl_write(handle, &format, n, &record, &area)
            .map(|()| Got::Output),
        1 => d
            .write(handle, &format, &record, &area)
            .map(|()| Got::Output),
        2 => d.read(handle, &format).map(Got::Record),
        3 => d.exfmt(handle, &format, &record, &area).map(Got::Record),
        4 => d.sfl_chain(handle, &format, n).map(read),
        5 => d
            .sfl_update(handle, &format, &record, &area)
            .map(|()| Got::Output),
        _ => d.sfl_readc(handle, &format).map(read),
    };
    let opname = match op {
        1 => "WRITE",
        2 => "READ",
        3 => "EXFMT",
        4 => "CHAIN",
        5 => "UPDATE",
        _ => "READC",
    };
    let at = DspAt {
        key,
        op,
        opname,
        rec,
        rec_len,
        inds,
        inds_len,
        infds,
        infds_len,
        rpg,
    };
    dsp_result(j, &at, &info, format, r)
}

/// What a display operation brought back.
enum Got {
    /// An output: nothing.
    Output,
    /// A record read.
    Record(DisplayInput),
    /// No subfile record: not found (`CHAIN`) or the end (`READC`).
    None,
}

/// Where a display operation's results go.
struct DspAt {
    key: FileKey,
    op: i64,
    opname: &'static str,
    rec: i64,
    rec_len: usize,
    inds: i64,
    inds_len: usize,
    infds: u64,
    infds_len: usize,
    rpg: bool,
}

/// A display operation's result into the record, the indicator area,
/// the feedback and the information data structure: its status.
fn dsp_result(
    j: &mut Job,
    at: &DspAt,
    info: &FileInfo,
    format: String,
    r: Result<Got, IoFail>,
) -> i32 {
    let DspAt {
        key,
        op,
        opname,
        rec,
        rec_len,
        inds,
        inds_len,
        infds,
        infds_len,
        rpg,
    } = *at;
    match r {
        Ok(got) => {
            let mut fb = IoResult {
                format: format.clone(),
                ..IoResult::default()
            };
            let mut bits = 0;
            let mut input = None;
            match got {
                Got::Record(i) => {
                    if rec != 0 {
                        let dst = bytes(rec, rec_len);
                        let m = i.record.len().min(rec_len);
                        dst[..m].copy_from_slice(&i.record[..m]);
                    }
                    if inds != 0 && !i.indicators.is_empty() {
                        let dst = bytes(inds, inds_len);
                        let m = i.indicators.len().min(inds_len);
                        dst[..m].copy_from_slice(&i.indicators[..m]);
                    }
                    fb.format.clone_from(&i.format);
                    bits = 2;
                    input = Some(i);
                }
                Got::None if op == 4 => {}
                Got::None => {
                    fb.eof = true;
                    fb.status = 11;
                    bits = 1;
                }
                Got::Output => {}
            }
            write_infds(infds, infds_len, info, &fb, true, opname, j.abi.cur_stmt);
            let mut word = bits;
            if let Some(i) = &input {
                write_dsp_infds(infds, infds_len, i);
                word |=
                    i32::from(i.aid) << 8 | i32::try_from(i.sfl_rrn.min(0x7FFF)).unwrap_or(0) << 16;
            } else if let Some(st) = j.files.get(&key) {
                // An output keeps the last input's identifier and number.
                word |= st.fb & !0xFF;
            }
            if let Some(st) = j.files.get_mut(&key) {
                st.fb = word;
            }
            i32::from(fb.status)
        }
        Err(f) if f.status == IoFail::REQUEST_ENDED => {
            j.cancel_request(&f.msgid, "QCPFMSG", f.data);
            0
        }
        Err(f) => {
            let fb = IoResult {
                status: f.status,
                msgid: Some(f.msgid.clone()),
                format,
                ..IoResult::default()
            };
            write_infds(infds, infds_len, info, &fb, true, opname, j.abi.cur_stmt);
            if !rpg {
                escape(j, &f);
            }
            i32::from(f.status)
        }
    }
}

/// The language of the running entry's module.
fn module_lang(env: *mut Env) -> qir::Lang {
    let j = job(env);
    j.act
        .frames
        .last()
        .and_then(|f| {
            let p = f.program.as_ref()?;
            let (mi, _) = p.proc_of(f.code)?;
            Some(p.object.modules[mi as usize].module.ir.lang)
        })
        .unwrap_or_default()
}

/// The value of a numeric place as a decimal.
fn read_decimal(addr: i64, t: &Type) -> Option<Decimal> {
    match t {
        Type::Packed(s) => Packed::new(s.digits, s.scale)
            .ok()?
            .decode(bytes(addr, usize::from(s.digits) / 2 + 1))
            .ok(),
        Type::Zoned(s) => Zoned::new(s.digits, s.scale)
            .ok()?
            .decode(bytes(addr, usize::from(s.digits)))
            .ok(),
        _ => None,
    }
}

fn write_decimal(addr: i64, t: &Type, d: &Decimal) {
    match t {
        Type::Packed(s) => {
            if let Ok(p) = Packed::new(s.digits, s.scale) {
                let _ = d.rescale(s.scale, Rounding::Truncate).and_then(|d| {
                    p.encode_into(
                        &d,
                        Rounding::Truncate,
                        bytes(addr, usize::from(s.digits) / 2 + 1),
                    )
                });
            }
        }
        Type::Zoned(s) => {
            if let Ok(z) = Zoned::new(s.digits, s.scale) {
                let _ = d.rescale(s.scale, Rounding::Truncate).and_then(|d| {
                    z.encode_into(&d, Rounding::Truncate, bytes(addr, usize::from(s.digits)))
                });
            }
        }
        _ => {}
    }
}

/// `dtaara(env, op, name, lib, data, data_desc)`: 1 lock, 2 read, 3
/// write, 4 unlock; a character area copies, a decimal one converts
/// to and from the place's numeric type.
pub extern "sysv64" fn dtaara(
    env: *mut Env,
    op: i64,
    name: i64,
    lib: i64,
    data: i64,
    data_desc: i64,
) {
    let j = job(env);
    let n = ccsid::decode_trimmed(bytes(name, 10));
    let l = ccsid::decode_trimmed(bytes(lib, 10));
    let Some(src) = j.data.as_mut() else {
        escape(j, &IoFail::new(1299, "CPF1015", &[&n, &l]));
        return;
    };
    let r: Result<(), IoFail> = match op {
        1 => src.dtaara_lock(&n, &l),
        4 => src.dtaara_unlock(&n, &l),
        2 => src.dtaara_read(&n, &l).map(|v| {
            if data == 0 {
                return;
            }
            let t = ty(data_desc);
            match (v.kind, &t) {
                (DataAreaKind::Dec, Type::Packed(_) | Type::Zoned(_)) => {
                    let digits = u8::try_from(v.len).unwrap_or(15);
                    let scale = u8::try_from(v.decimals).unwrap_or(0);
                    if let Some(d) = Packed::new(digits, scale)
                        .ok()
                        .and_then(|p| p.decode(&v.value).ok())
                    {
                        write_decimal(data, &t, &d);
                    }
                }
                _ => {
                    let len = usize::try_from(t.size()).unwrap_or(0);
                    let buf = bytes(data, len);
                    let m = len.min(v.value.len());
                    buf[..m].copy_from_slice(&v.value[..m]);
                    if m < len {
                        buf[m..].fill(0x40);
                    }
                }
            }
        }),
        3 => {
            let t = ty(data_desc);
            let current = src.dtaara_read(&n, &l);
            match current {
                Ok(mut v) => {
                    match (v.kind, &t) {
                        (DataAreaKind::Dec, Type::Packed(_) | Type::Zoned(_)) => {
                            let digits = u8::try_from(v.len).unwrap_or(15);
                            let scale = u8::try_from(v.decimals).unwrap_or(0);
                            if let (Some(d), Ok(p)) =
                                (read_decimal(data, &t), Packed::new(digits, scale))
                            {
                                v.value = d
                                    .rescale(scale, Rounding::Truncate)
                                    .and_then(|d| p.encode(&d, Rounding::Truncate))
                                    .unwrap_or(v.value);
                            }
                        }
                        _ => {
                            let len = usize::try_from(t.size()).unwrap_or(0);
                            v.value = bytes(data, len).to_vec();
                        }
                    }
                    src.dtaara_write(&n, &l, &DataAreaValue { ..v })
                }
                Err(e) => Err(e),
            }
        }
        _ => Ok(()),
    };
    if let Err(f) = r {
        escape(j, &f);
    }
}

/// `dtaq_snd(env, name, lib, data, len)`.
pub extern "sysv64" fn dtaq_snd(env: *mut Env, name: i64, lib: i64, data: i64, len: i64) {
    let j = job(env);
    let n = ccsid::decode_trimmed(bytes(name, 10));
    let l = ccsid::decode_trimmed(bytes(lib, 10));
    let entry = bytes(data, usize::try_from(len).unwrap_or(0)).to_vec();
    let r = match j.data.as_mut() {
        Some(src) => src.dtaq_send(&n, &l, &entry),
        None => Err(IoFail::new(1299, "CPF9801", &[&n, &l])),
    };
    if let Err(f) = r {
        escape(j, &f);
    }
}

/// `dtaq_rcv(env, name, lib, data, cap, wait) -> len`.
pub extern "sysv64" fn dtaq_rcv(
    env: *mut Env,
    name: i64,
    lib: i64,
    data: i64,
    cap: i64,
    wait: i64,
) -> i32 {
    let j = job(env);
    let n = ccsid::decode_trimmed(bytes(name, 10));
    let l = ccsid::decode_trimmed(bytes(lib, 10));
    let r = match j.data.as_mut() {
        Some(src) => src.dtaq_receive(&n, &l, wait),
        None => Err(IoFail::new(1299, "CPF9801", &[&n, &l])),
    };
    match r {
        Ok(Some(e)) => {
            let room = usize::try_from(cap).unwrap_or(0);
            let m = room.min(e.len());
            bytes(data, room)[..m].copy_from_slice(&e[..m]);
            i32::try_from(m).unwrap_or(i32::MAX)
        }
        Ok(None) => 0,
        Err(f) => {
            escape(j, &f);
            0
        }
    }
}

/// `rslvsp(env, out, type, name, lib)`: a system pointer to the
/// object, `MCH3401` when there is none.
pub extern "sysv64" fn rslvsp(env: *mut Env, out: i64, obj_type: i64, name: i64, lib: i64) {
    let j = job(env);
    let t = ccsid::decode_trimmed(bytes(obj_type, 10));
    let n = ccsid::decode_trimmed(bytes(name, 10));
    let l = ccsid::decode_trimmed(bytes(lib, 10));
    match j.act.source.resolve(&n, &l, &t) {
        Some(id) => {
            let p = FatPtr {
                kind: PtrKind::System as u8,
                flags: 0,
                generation: 0,
                space: 0,
                offset: id,
            };
            bytes(out, 16).copy_from_slice(&p.to_bytes());
        }
        None => {
            bytes(out, 16).copy_from_slice(&FatPtr::null().to_bytes());
            raise_on(j, Cond::Mch3401);
        }
    }
}

/// Note a failed file operation in the running module's PSDS.
fn note_psds(env: *mut Env, file: &str, status: i32, opcode: &str) {
    if status < 1000 {
        return;
    }
    let j = job(env);
    let statics = env_of(env).statics as u64;
    if let Some(&(addr, len)) = j.psds.get(&statics) {
        let stmt = j.abi.cur_stmt;
        crate::io::psds::note(
            bytes(addr.cast_signed(), len),
            file,
            u16::try_from(status).unwrap_or(9999),
            opcode,
            stmt,
        );
    }
}
