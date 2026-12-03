// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The CCSID of character data: the `CCSID` keyword of a definition,
//! the control specification's `CCSID(*CHAR:...)` and `/SET
//! CCSID(*CHAR:...)`. A QS/400 job runs under CCSID 37, so the job's
//! CCSID (`*JOBRUN`, `*JOBRUNMIX`) and 37 are the default, 0 here;
//! `*HEX` (65535) is never converted; any other CCSID converts its data
//! on assignment (`docs/RPG.md`, "CCSIDs").

use ccsid::conv::{Codec, Form};

/// Binary data, never converted.
pub const HEX: u16 = 65535;
/// UTF-8.
pub const UTF8: u16 = 1208;
/// UCS-2, the IR's UCS-2 data (UTF-16 big-endian).
pub const UCS2: u16 = 13488;

/// Whether data in `c` converts when it meets the job's: not the
/// default and not `*HEX`.
#[must_use]
pub fn converts(c: u16) -> bool {
    c != 0 && c != HEX
}

/// The CCSID character data takes from a parameter (`*UTF8`, `*HEX`,
/// `*JOBRUN`, `*JOBRUNMIX` or a number); `None` when it is not one QS/400
/// holds character data in (UTF-16, double-byte only, unknown).
#[must_use]
pub fn char_ccsid(word: Option<&str>, num: Option<i64>) -> Option<u16> {
    match (word, num) {
        (Some("*UTF8"), _) => Some(UTF8),
        (Some("*HEX"), _) => Some(HEX),
        (Some("*JOBRUN" | "*JOBRUNMIX"), _) => Some(0),
        (_, Some(n)) => {
            let n = u16::try_from(n).ok()?;
            if n == 37 {
                return Some(0);
            }
            match Codec::of(n) {
                Ok(None) => Some(HEX),
                Ok(Some(c))
                    if matches!(c.form, Form::Sbcs { .. } | Form::Mixed { .. } | Form::Utf8) =>
                {
                    Some(n)
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Whether a parameter names a CCSID UCS-2 data may have (`*UTF16`,
/// 1200, 13488, 61952): all are the IR's UCS-2 storage.
#[must_use]
pub fn ucs2_ok(word: Option<&str>, num: Option<i64>) -> bool {
    matches!(word, Some("*UTF16")) || matches!(num, Some(1200 | 13488 | 61952))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_ccsids() {
        assert_eq!(char_ccsid(Some("*UTF8"), None), Some(UTF8));
        assert_eq!(char_ccsid(Some("*JOBRUN"), None), Some(0));
        assert_eq!(char_ccsid(None, Some(37)), Some(0));
        assert_eq!(char_ccsid(None, Some(819)), Some(819));
        assert_eq!(char_ccsid(None, Some(273)), Some(273));
        assert_eq!(char_ccsid(None, Some(65535)), Some(HEX));
        assert_eq!(char_ccsid(None, Some(1200)), None);
        assert_eq!(char_ccsid(None, Some(12345)), None);
        assert_eq!(char_ccsid(Some("*UTF16"), None), None);
        assert!(ucs2_ok(Some("*UTF16"), None) && ucs2_ok(None, Some(1200)));
        assert!(!converts(0) && !converts(HEX) && converts(UTF8));
    }
}
