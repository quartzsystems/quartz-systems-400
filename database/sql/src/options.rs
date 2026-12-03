// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The SQL options a precompile (`SET OPTION`, `CRTSQLRPGI`) or a run
//! (`RUNSQL`, `RUNSQLSTM`) takes: the values each allows and those
//! QS/400 does not honour, refused with `SQL0084` rather than ignored.
//! Settled on pub400 (`tools/conformance/rpg/b11sql/SQL061`, `SQL062`).
//!
//! The options a statement runs with are its [`Settings`]: carried in
//! each embedded statement's descriptor, put in force for the
//! statement's run ([`apply`]) and read where they matter (date and
//! time text, decimal results, the default schema, the path).

mod settings;

pub use settings::{
    Applied, DecResult, InForce, JobFormats, Settings, apply, current, resolve_job, standby,
};

/// The special values an option takes (without the `*`); empty when it
/// takes any value.
fn values(name: &str) -> &'static [&'static str] {
    match name {
        "NAMING" => &["SYS", "SQL"],
        "COMMIT" => &["NONE", "NC", "CHG", "UR", "CS", "ALL", "RS", "RR"],
        "DECMPT" => &["PERIOD", "COMMA", "SYSVAL", "JOB"],
        "DATFMT" => &[
            "JOB", "USA", "ISO", "EUR", "JIS", "MDY", "DMY", "YMD", "JUL",
        ],
        "TIMFMT" => &["HMS", "USA", "ISO", "EUR", "JIS"],
        "RDBCNNMTH" => &["DUW", "RUW"],
        "ALWBLK" => &["NONE", "READ", "ALLREAD"],
        "DLYPRP" | "OPTLOB" | "DYNDFTCOL" | "EXTIND" | "SQLCA" | "CNULRQD" | "CNULIGN"
        | "SYSTIME" => &["YES", "NO"],
        "ALWCPYDTA" => &["NO", "YES", "OPTIMIZE"],
        "CLOSQLCSR" => &["ENDACTGRP", "ENDMOD"],
        "USRPRF" => &["NAMING", "OWNER", "USER"],
        "DYNUSRPRF" => &["USER", "OWNER"],
        "SQLCURRULE" => &["DB2", "STD"],
        "MONITOR" => &["USER", "SYSTEM"],
        "DECFLTRND" => &[
            "HALFEVEN", "HALFUP", "DOWN", "CEILING", "FLOOR", "HALFDOWN", "UP",
        ],
        "CONACC" => &["DFT", "CURCMT", "WAIT"],
        "SAAFLAG" => &["FLAG", "NOFLAG"],
        "FLAGSTD" => &["NONE", "ANS"],
        "RPGPPOPT" => &["NONE", "LVL1", "LVL2"],
        _ => &[],
    }
}

/// What an option's value is.
#[derive(Debug, PartialEq, Eq)]
pub enum Check {
    /// A value QS/400 runs as given.
    Ok,
    /// Not one of the option's values: `SQL0104` at the value.
    Invalid,
    /// A value QS/400 does not honour: `SQL0084` with what it is.
    Unsupported(String),
}

/// A separator option's value (`'/'`, `/`, `*BLANK`, `*JOB`): `Some`
/// the character it stands for (`None` for `*JOB`); `None` when it is
/// no separator.
#[must_use]
pub fn separator(value: &str) -> Option<Option<char>> {
    let v = value.trim();
    match v.to_ascii_uppercase().as_str() {
        "*JOB" => return Some(None),
        "*BLANK" | "' '" => return Some(Some(' ')),
        _ => {}
    }
    let inner = v
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .unwrap_or(v);
    let mut cs = inner.chars();
    match (cs.next(), cs.next()) {
        (Some(c), None) => Some(Some(c)),
        _ => None,
    }
}

/// `DECRESULT` as written (`(31, 31, 0)`, `(63)`, `(63 31)`): maximum
/// precision, maximum scale, minimum divide scale.
#[must_use]
pub fn decresult(value: &str) -> Option<DecResult> {
    let nums: Vec<u8> = value
        .split(|c: char| !c.is_ascii_digit())
        .filter(|x| !x.is_empty())
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let mp = *nums.first().unwrap_or(&31);
    let ms = *nums.get(1).unwrap_or(&mp.min(31));
    let mds = *nums.get(2).unwrap_or(&0);
    // IBM's ranges: 31 or 63; scale 0 to the precision; divide scale 0
    // (none) or 1 to the scale, at most 9.
    (nums.len() <= 3 && matches!(mp, 31 | 63) && ms <= mp && mds <= ms.min(9)).then_some(
        DecResult {
            precision: mp,
            scale: ms,
            divide_scale: mds,
        },
    )
}

/// `DECFLTRND`'s value as a rounding mode; `None` for `*HALFEVEN`, the
/// engine's own, and for a word that is none.
#[must_use]
pub fn rounding(word: &str) -> Option<qdecimal::DfRounding> {
    let name = match word
        .trim()
        .trim_start_matches('*')
        .to_ascii_uppercase()
        .as_str()
    {
        "HALFUP" => "ROUND_HALF_UP",
        "HALFDOWN" => "ROUND_HALF_DOWN",
        "DOWN" => "ROUND_DOWN",
        "UP" => "ROUND_UP",
        "CEILING" => "ROUND_CEILING",
        "FLOOR" => "ROUND_FLOOR",
        _ => return None,
    };
    qdecimal::DfRounding::parse(name)
}

/// Check `value` (as written: `*ISO`, `'-'`, `(31, 31, 0)`) of `name`.
#[must_use]
#[allow(clippy::match_same_arms)] // each option's values beside its refusal
pub fn check(name: &str, value: &str) -> Check {
    let v = value.trim();
    let special = v.strip_prefix('*');
    let allowed = values(name);
    if !allowed.is_empty() && special.is_some_and(|s| !allowed.contains(&s)) {
        return Check::Invalid;
    }
    let refuse = |why: &str| Check::Unsupported(format!("{name}({v}): {why}"));
    match (name, special.unwrap_or(v)) {
        // Separators: one character, or *JOB, or *BLANK.
        ("DATSEP" | "TIMSEP", _) if separator(v).is_none() => Check::Invalid,
        ("DATSEP" | "TIMSEP", _) => Check::Ok,
        ("DECRESULT", _) if decresult(v).is_none() => Check::Invalid,
        // A sort sequence other than the hexadecimal one.
        ("SRTSEQ", "JOB" | "HEX" | "JOBRUN") => Check::Ok,
        ("SRTSEQ", _) => refuse("SQL compares by hexadecimal value"),
        // Rows other jobs have changed and not committed are waited for;
        // their last committed images are not kept to be read instead.
        ("CONACC", "DFT" | "WAIT") => Check::Ok,
        ("CONACC", _) => refuse("rows locked by others are waited for"),
        ("SQLCURRULE", "DB2") => Check::Ok,
        ("SQLCURRULE", _) => refuse("only DB2 rules are kept"),
        ("SQLCA", "YES") => Check::Ok,
        ("SQLCA", _) => refuse("the SQLCA is always kept"),
        ("COMPILEOPT", c)
            if c.trim_matches('\'')
                .trim_start_matches('*')
                .eq_ignore_ascii_case("NONE") =>
        {
            Check::Ok
        }
        ("COMPILEOPT", _) => refuse("no options are passed to the compiler"),
        ("EVENTF", "NO") => Check::Ok,
        ("EVENTF", _) => refuse("no event file is written"),
        // BLOCKED(rel): the job's connections follow the distributed unit
        // of work rules; a program does not carry its own.
        ("RDBCNNMTH", "DUW") => Check::Ok,
        ("RDBCNNMTH", _) => refuse("connections follow the distributed unit of work rules"),
        ("SAAFLAG", "NOFLAG") | ("FLAGSTD", "NONE") => Check::Ok,
        ("SAAFLAG" | "FLAGSTD", _) => refuse("the listing flags no statements"),
        // Every other value is honoured: the date and time formats,
        // DECMPT, USRPRF, DYNUSRPRF, DFTRDBCOL, DYNDFTCOL, SQLPATH,
        // DECRESULT, DECFLTRND, EXTIND; RPGPPOPT's levels (the compiler
        // reads /COPY, /INCLUDE and the conditions before the
        // statements); hints and options without an effect here.
        _ => Check::Ok,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_checked() {
        assert_eq!(check("DATFMT", "*XYZ"), Check::Invalid);
        assert_eq!(check("DATFMT", "*USA"), Check::Ok);
        assert_eq!(check("DATSEP", "'/'"), Check::Ok);
        assert_eq!(check("DATSEP", "*BLANK"), Check::Ok);
        assert_eq!(check("DATSEP", "'//'"), Check::Invalid);
        assert_eq!(check("DECRESULT", "(63, 31, 6)"), Check::Ok);
        assert_eq!(check("DECRESULT", "(40)"), Check::Invalid);
        assert_eq!(check("DECMPT", "*COMMA"), Check::Ok);
        assert_eq!(check("USRPRF", "*OWNER"), Check::Ok);
        assert!(matches!(check("CONACC", "*CURCMT"), Check::Unsupported(_)));
        assert!(matches!(check("SQLCURRULE", "*STD"), Check::Unsupported(_)));
    }

    #[test]
    fn decresult_defaults() {
        let d = decresult("(63)").unwrap();
        assert_eq!((d.precision, d.scale, d.divide_scale), (63, 31, 0));
        let d = decresult("(31 31 4)").unwrap();
        assert_eq!(d.divide_scale, 4);
        assert!(decresult("(31, 32)").is_none());
    }
}
