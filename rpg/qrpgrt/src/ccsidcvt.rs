// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Character data from one CCSID into another (`docs/RPG.md`, "CCSIDs"):
//! the whole value is converted, then cut to the target's bytes (a
//! character may be cut in two, as IBM cuts it) or padded with the
//! target CCSID's blank. UCS-2 (13488) counts two bytes a character.

use codegen::abi::Env;

use crate::value::{bytes, set_var_len, var_len};

/// One side of a conversion: storage, its capacity in characters, the
/// length prefix (0 fixed, 2 or 4 varying) and the CCSID.
#[derive(Clone, Copy, Debug)]
pub struct Side {
    /// Address of the storage (the prefix of a varying field).
    pub addr: u64,
    /// Capacity in characters (bytes, or pairs for UCS-2).
    pub cap: usize,
    /// Length prefix bytes.
    pub prefix: usize,
    /// The CCSID.
    pub ccsid: u16,
}

impl Side {
    fn unit(&self) -> usize {
        if self.ccsid == 13488 { 2 } else { 1 }
    }
}

/// The CCSID the job's character data is in.
const JOB: u16 = 37;

fn real(c: u16) -> u16 {
    if c == 0 { JOB } else { c }
}

/// Convert `src` into `dst`; true when a character had no encoding in
/// the target (or the conversion is not one QS/400 has).
pub fn convert(dst: Side, src: Side) -> bool {
    let (dc, sc) = (real(dst.ccsid), real(src.ccsid));
    let su = src.unit();
    let data: Vec<u8> = if src.prefix > 0 {
        let p = bytes(src.addr, src.prefix);
        let n = var_len(p, src.prefix).min(src.cap);
        bytes(src.addr + src.prefix as u64, n * su).to_vec()
    } else {
        bytes(src.addr, src.cap * su).to_vec()
    };
    let (mut out, lossy) = match ccsid::conv::convert(sc, dc, &data) {
        Ok(o) => {
            // A character without an encoding does not come back.
            let back = ccsid::conv::convert(dc, sc, &o).unwrap_or_default();
            let lossy = back != data;
            (o, lossy)
        }
        Err(_) => (data, true),
    };
    let du = dst.unit();
    let cap = dst.cap * du;
    out.truncate(cap);
    // Whole characters only for UCS-2.
    out.truncate(out.len() / du * du);
    if dst.prefix > 0 {
        let b = bytes(dst.addr, dst.prefix + out.len());
        set_var_len(b, dst.prefix, out.len() / du);
        b[dst.prefix..].copy_from_slice(&out);
    } else {
        let blank = ccsid::conv::from_str(dc, " ").unwrap_or_else(|_| vec![0x40]);
        let b = bytes(dst.addr, cap);
        let n = out.len();
        b[..n].copy_from_slice(&out);
        let mut i = n;
        while i < cap {
            let k = blank.len().min(cap - i);
            b[i..i + k].copy_from_slice(&blank[..k]);
            i += k;
        }
    }
    lossy
}

/// `_QRNX_CCSIDCVT(dst, dcap, dpfx, dccsid, src, scap, spfx, sccsid) ->
/// i32`: 1 when a character was substituted.
pub extern "sysv64" fn ccsidcvt(
    _env: *mut Env,
    _argc: i64,
    _od: i64,
    dst: i64,
    dcap: i64,
    dpfx: i32,
    dccsid: i32,
    src: i64,
    scap: i64,
    spfx: i32,
    sccsid: i32,
) -> i32 {
    let side = |addr: i64, cap: i64, pfx: i32, c: i32| Side {
        addr: addr.cast_unsigned(),
        cap: usize::try_from(cap).unwrap_or(0),
        prefix: usize::try_from(pfx).unwrap_or(0),
        ccsid: u16::try_from(c).unwrap_or(0),
    };
    i32::from(convert(
        side(dst, dcap, dpfx, dccsid),
        side(src, scap, spfx, sccsid),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(b: &mut [u8]) -> u64 {
        b.as_mut_ptr() as u64
    }

    #[test]
    fn utf8_cut_and_padded() {
        // 'é' 'b' in CP037 into a UTF-8 char(2): é takes both bytes.
        let mut s = [0x51u8, 0x82];
        let mut d = [0u8; 2];
        let src = Side {
            addr: at(&mut s),
            cap: 2,
            prefix: 0,
            ccsid: 0,
        };
        let dst = Side {
            addr: at(&mut d),
            cap: 2,
            prefix: 0,
            ccsid: 1208,
        };
        assert!(!convert(dst, src));
        assert_eq!(d, [0xC3, 0xA9]);
        // 'a' into a UTF-8 char(3): ASCII blanks.
        let mut s = [0x81u8];
        let mut d = [0u8; 3];
        let src = Side {
            addr: at(&mut s),
            cap: 1,
            prefix: 0,
            ccsid: 0,
        };
        let dst = Side {
            addr: at(&mut d),
            cap: 3,
            prefix: 0,
            ccsid: 1208,
        };
        convert(dst, src);
        assert_eq!(d, [0x61, 0x20, 0x20]);
    }

    #[test]
    fn varying_both_ways() {
        // UTF-8 varying "xy" into CP037 varying.
        let mut s = [0u8, 2, 0x78, 0x79, 0, 0];
        let mut d = [0u8; 7];
        let src = Side {
            addr: at(&mut s),
            cap: 4,
            prefix: 2,
            ccsid: 1208,
        };
        let dst = Side {
            addr: at(&mut d),
            cap: 5,
            prefix: 2,
            ccsid: 0,
        };
        convert(dst, src);
        assert_eq!(&d[..4], &[0, 2, 0xA7, 0xA8]);
        // UCS-2 "A" into UTF-8 char(2).
        let mut s = [0u8, 0x41];
        let mut d = [0u8; 2];
        let src = Side {
            addr: at(&mut s),
            cap: 1,
            prefix: 0,
            ccsid: 13488,
        };
        let dst = Side {
            addr: at(&mut d),
            cap: 2,
            prefix: 0,
            ccsid: 1208,
        };
        convert(dst, src);
        assert_eq!(d, [0x41, 0x20]);
    }
}
