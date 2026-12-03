// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SQL file reference variables (`SQLTYPE(CLOB_FILE)`, `BLOB_FILE`,
//! `DBCLOB_FILE`): the structure the precompiler declares (`_NL` the
//! name's length, `_DL` the data's length, `_FO` the file option, `_NAME`
//! 255 characters). An input reads the file (`SQL_FILE_READ`); an output
//! writes the value to it (`SQL_FILE_CREATE`, `SQL_FILE_OVERWRITE`,
//! `SQL_FILE_APPEND`) and sets `_DL` to the bytes written. A null output
//! leaves the file alone. Problems are SQLCODE -452 (SQLSTATE 428A1)
//! with the way and a reason code as tokens.

use mi::io::stmf::{StmfError, WriteMode};
use sql::{Sqlca, Value};

use crate::value::bytes;

/// `SQL_FILE_READ`.
const READ: u32 = 2;
/// `SQL_FILE_CREATE`.
const CREATE: u32 = 8;
/// `SQL_FILE_OVERWRITE`.
const OVERWRITE: u32 = 16;
/// `SQL_FILE_APPEND`.
const APPEND: u32 = 32;

/// The longest name.
const NAME_MAX: usize = 255;

/// Why a file reference failed: SQL0452's reason, a code of its own or
/// the IBM `errno` value of the file operation (settled on pub400).
pub(crate) mod reason {
    /// The file option of an output is not valid.
    pub const OPTION: u16 = 3;
    /// The file is not found (a name length of 0 too).
    pub const NOT_FOUND: u16 = 4;
    /// `SQL_FILE_CREATE` names a file that exists.
    pub const EXISTS: u16 = 5;
    /// `EINVAL`: an input whose option is not `SQL_FILE_READ`.
    pub const EINVAL: u16 = 3021;
    /// `EBADNAME`.
    pub const EBADNAME: u16 = 3014;
    /// `EBUSY`.
    pub const EBUSY: u16 = 3029;
    /// `EACCES`.
    pub const EACCES: u16 = 3401;
    /// `ENOSPC`.
    pub const ENOSPC: u16 = 3404;
    /// `ENOTSUP`: a directory read, a job without a file system.
    pub const ENOTSUP: u16 = 3440;
    /// `EISDIR`: a directory written.
    pub const EISDIR: u16 = 3471;
}

/// Which way the value went: the first token of SQL0452.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    /// An input: the file is read.
    In = 1,
    /// An output: the file is written.
    Out = 2,
}

/// The kind word's file reference.
const FILE_REF: i64 = 3;

/// Whether an `SQLTYPE` kind (`sql::sqltype`) is a file reference.
pub(crate) fn is_file(kind: i64) -> bool {
    kind & 0xF == FILE_REF
}

fn be32(addr: u64) -> u32 {
    let b = bytes(addr, 4);
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

/// The file's name and option.
fn name_and_option(addr: u64) -> Result<(String, u32), u16> {
    let nl = usize::try_from(be32(addr)).unwrap_or(usize::MAX);
    if nl == 0 || nl > NAME_MAX {
        return Err(reason::NOT_FOUND);
    }
    let name = ccsid::from_ebcdic(bytes(addr + 12, nl));
    Ok((name, be32(addr + 8)))
}

fn reason_of(e: StmfError, way: Way) -> u16 {
    match e {
        StmfError::NotFound => reason::NOT_FOUND,
        StmfError::Exists => reason::EXISTS,
        StmfError::Denied => reason::EACCES,
        StmfError::InUse => reason::EBUSY,
        StmfError::NoSpace => reason::ENOSPC,
        StmfError::BadName => reason::EBADNAME,
        StmfError::IsDir if way == Way::Out => reason::EISDIR,
        StmfError::IsDir | StmfError::Unavailable => reason::ENOTSUP,
        StmfError::Other(n) => u16::try_from(n).unwrap_or(reason::ENOTSUP),
    }
}

/// An input: the file's data as the value (character data in the file's
/// CCSID, binary data as stored).
pub(crate) fn input(j: &mi::Job, addr: u64, kind: i64) -> Result<Value, u16> {
    let (name, fo) = name_and_option(addr)?;
    if fo != READ {
        return Err(reason::EINVAL);
    }
    let d = crate::stmf::read(j, &name).map_err(|e| reason_of(e, Way::In))?;
    Ok(match kind >> 4 {
        2 => Value::Bin(d.bytes),
        _ => Value::Str(crate::stmf::text(&d)),
    })
}

/// An output: the value into the file, `_DL` the bytes written.
pub(crate) fn output(j: &mi::Job, addr: u64, kind: i64, v: &Value) -> Result<(), u16> {
    let (name, fo) = name_and_option(addr)?;
    let mode = match fo {
        CREATE => WriteMode::Create,
        OVERWRITE => WriteMode::Replace,
        APPEND => WriteMode::Append,
        _ => return Err(reason::OPTION),
    };
    let data = match (kind >> 4, v) {
        (_, Value::Bin(b)) => b.clone(),
        (2, v) => crate::value::ebcdic(&v.as_text()),
        (k, v) => {
            // A new file is the job's CCSID, UTF-16 for double-byte data.
            let new = if k == 3 { 1200 } else { crate::stmf::JOB_CCSID };
            let at = if mode == WriteMode::Create {
                new
            } else {
                crate::stmf::target_ccsid(j, &name, new).map_err(|e| reason_of(e, Way::Out))?
            };
            crate::stmf::encode(at, &v.as_text()).ok_or(reason::ENOTSUP)?
        }
    };
    let new = if kind >> 4 == 3 {
        1200
    } else {
        crate::stmf::JOB_CCSID
    };
    crate::stmf::write(j, &name, &data, mode, new).map_err(|e| reason_of(e, Way::Out))?;
    let dl = u32::try_from(data.len()).unwrap_or(u32::MAX);
    bytes(addr + 4, 4).copy_from_slice(&dl.to_be_bytes());
    Ok(())
}

/// The SQLCA of a failed file reference: its tokens the way (2 bytes)
/// and the reason (2 bytes), as pub400 gives them.
pub(crate) fn failed(way: Way, reason: u16) -> Sqlca {
    let mut tokens = (way as u16).to_be_bytes().to_vec();
    tokens.extend_from_slice(&reason.to_be_bytes());
    Sqlca {
        sqlcode: -452,
        sqlstate: "428A1".into(),
        sqlerrmc: ccsid::from_ebcdic(&tokens),
        ..Sqlca::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mi::io::stmf::MemFiles;

    /// A file reference structure: the name, its length and the option.
    fn var(name: &str, fo: u32) -> Vec<u8> {
        let mut b = vec![0u8; 12 + NAME_MAX];
        let n = u32::try_from(name.len()).unwrap();
        b[0..4].copy_from_slice(&n.to_be_bytes());
        b[8..12].copy_from_slice(&fo.to_be_bytes());
        b[12..].fill(0x40);
        b[12..12 + name.len()].copy_from_slice(&crate::value::ebcdic(name));
        b
    }

    fn job(files: &MemFiles) -> Box<mi::Job> {
        let mut j = mi::Job::boxed(Box::new(mi::act::MemSource::default()));
        j.stmf = Some(Box::new(files.clone()));
        j
    }

    #[test]
    fn writes_reads_and_refuses() {
        let files = MemFiles::with_dirs(&["/tmp"]);
        let j = job(&files);
        let clob = 1 << 4 | FILE_REF;
        let mut v = var("/tmp/a.txt", CREATE);
        let at = v.as_mut_ptr() as u64;
        output(&j, at, clob, &Value::Str("first text".into())).unwrap();
        assert_eq!(be32(at + 4), 10);
        assert_eq!(files.get("/tmp/a.txt").unwrap().ccsid, 37);
        assert_eq!(
            output(&j, at, clob, &Value::Str("x".into())),
            Err(reason::EXISTS)
        );
        v[8..12].copy_from_slice(&APPEND.to_be_bytes());
        output(&j, at, clob, &Value::Str("first text".into())).unwrap();
        assert_eq!(files.get("/tmp/a.txt").unwrap().bytes.len(), 20);
        v[8..12].copy_from_slice(&READ.to_be_bytes());
        assert_eq!(
            input(&j, at, clob),
            Ok(Value::Str("first textfirst text".into()))
        );
        // An input reads only.
        v[8..12].copy_from_slice(&OVERWRITE.to_be_bytes());
        assert_eq!(input(&j, at, clob), Err(reason::EINVAL));
        // Double-byte data goes in UTF-16, its length in bytes.
        let mut d = var("/tmp/d.txt", OVERWRITE);
        let dat = d.as_mut_ptr() as u64;
        output(&j, dat, 3 << 4 | FILE_REF, &Value::Str("dbc".into())).unwrap();
        assert_eq!(be32(dat + 4), 6);
        assert_eq!(files.get("/tmp/d.txt").unwrap().ccsid, 1200);
        let mut m = var("/tmp/none", READ);
        assert_eq!(
            input(&j, m.as_mut_ptr() as u64, clob),
            Err(reason::NOT_FOUND)
        );
        m[0..4].copy_from_slice(&0u32.to_be_bytes());
        assert_eq!(
            input(&j, m.as_mut_ptr() as u64, clob),
            Err(reason::NOT_FOUND)
        );
        let mut x = var("/nodir/a", OVERWRITE);
        assert_eq!(
            output(&j, x.as_mut_ptr() as u64, clob, &Value::Str("a".into())),
            Err(reason::NOT_FOUND)
        );
    }
}
