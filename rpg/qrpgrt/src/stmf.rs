// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Stream files as the operations use them: a document `doc=file` names
//! read as text in its CCSID, text written in a file's CCSID, through
//! the job's [`mi::io::stmf::StreamFiles`].

use mi::io::stmf::{StmfData, StmfError, WriteMode};

/// The job's CCSID as the runtime holds text in it.
pub(crate) const JOB_CCSID: u16 = 37;

/// A file's whole data.
pub(crate) fn read(j: &mi::Job, path: &str) -> Result<StmfData, StmfError> {
    j.stmf.as_ref().ok_or(StmfError::Unavailable)?.read(path)
}

/// Write bytes; a new file takes `ccsid`.
pub(crate) fn write(
    j: &mi::Job,
    path: &str,
    data: &[u8],
    mode: WriteMode,
    ccsid: u16,
) -> Result<(), StmfError> {
    j.stmf
        .as_ref()
        .ok_or(StmfError::Unavailable)?
        .write(path, data, mode, ccsid)
}

/// The CCSID text written to `path` goes in: the existing file's, or
/// `new` for a file the write creates.
pub(crate) fn target_ccsid(j: &mi::Job, path: &str, new: u16) -> Result<u16, StmfError> {
    let f = j.stmf.as_ref().ok_or(StmfError::Unavailable)?;
    Ok(f.ccsid(path)?.unwrap_or(new))
}

/// Text in a file's bytes: by its CCSID, a byte order mark dropped.
#[must_use]
pub fn text(d: &StmfData) -> String {
    let b = d.bytes.as_slice();
    match d.ccsid {
        0 | 65535 => ccsid::from_ebcdic(b),
        1208 => {
            let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b);
            String::from_utf8_lossy(b).into_owned()
        }
        1200 | 13488 | 17584 => {
            let (b, le) = match b {
                [0xFF, 0xFE, rest @ ..] => (rest, true),
                [0xFE, 0xFF, rest @ ..] => (rest, false),
                _ => (b, false),
            };
            let units: Vec<u16> = b
                .chunks(2)
                .map(|c| {
                    let pair = [c[0], c.get(1).copied().unwrap_or(0)];
                    if le {
                        u16::from_le_bytes(pair)
                    } else {
                        u16::from_be_bytes(pair)
                    }
                })
                .collect();
            String::from_utf16_lossy(&units)
        }
        c => ccsid::conv::to_string(c, b).unwrap_or_else(|_| ccsid::from_ebcdic(b)),
    }
}

/// Text in a CCSID; `None` when the CCSID has no conversion.
#[must_use]
pub fn encode(ccsid: u16, s: &str) -> Option<Vec<u8>> {
    match ccsid {
        0 | 37 | 65535 => Some(crate::value::ebcdic(s)),
        1208 => Some(s.as_bytes().to_vec()),
        1200 | 13488 | 17584 => Some(s.encode_utf16().flat_map(u16::to_be_bytes).collect()),
        c => ccsid::conv::from_str(c, s).ok(),
    }
}

/// Text as the job's CCSID holds it: characters it lacks become its
/// substitution character.
#[must_use]
pub fn through_job(s: &str) -> String {
    s.chars()
        .map(|c| {
            if ccsid::is_representable(c) {
                c
            } else {
                ccsid::char_of(0x3F)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(bytes: &[u8], ccsid: u16) -> StmfData {
        StmfData {
            bytes: bytes.to_vec(),
            ccsid,
        }
    }

    #[test]
    fn reads_text_by_its_ccsid() {
        assert_eq!(text(&data(&[0x81, 0x82], 37)), "ab");
        assert_eq!(text(&data(b"\xEF\xBB\xBFab", 1208)), "ab");
        assert_eq!(text(&data(&[0, 0x61, 0, 0x62], 1200)), "ab");
        assert_eq!(text(&data(&[0xFF, 0xFE, 0x61, 0], 1200)), "a");
        assert_eq!(text(&data(b"ab", 819)), "ab");
    }

    #[test]
    fn writes_text_in_a_ccsid() {
        assert_eq!(encode(37, "ab").unwrap(), vec![0x81, 0x82]);
        assert_eq!(encode(1208, "\u{e9}").unwrap(), vec![0xC3, 0xA9]);
        assert_eq!(encode(1200, "a").unwrap(), vec![0, 0x61]);
        assert_eq!(encode(1252, "a").unwrap(), b"a");
        assert_eq!(through_job("a\u{4e00}"), "a\u{1a}");
    }
}
