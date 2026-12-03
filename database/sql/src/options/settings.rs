// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A statement's options ([`Settings`]): written by the precompiler into
//! each statement's descriptor, put in force while it runs. What the
//! engine reads deep inside an expression (date and time text, decimal
//! results) is kept for the thread in [`InForce`]; [`apply`] sets it
//! for a statement and [`standby`] sets it aside while the statement
//! gives others a turn.

use std::cell::Cell;

use dds::{DateFmt, TimeFmt};
use qdecimal::DfRounding;

/// `DECRESULT`: the maximum precision (31 or 63), the maximum scale and
/// the minimum divide scale of decimal results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecResult {
    /// Maximum precision.
    pub precision: u8,
    /// Maximum scale.
    pub scale: u8,
    /// Minimum divide scale.
    pub divide_scale: u8,
}

impl Default for DecResult {
    fn default() -> Self {
        Self {
            precision: 31,
            scale: 31,
            divide_scale: 0,
        }
    }
}

/// The options a program's statements run with. The default is the
/// engine's own (ISO dates and times, a decimal point, `(31, 31, 0)`),
/// what every interface but embedded SQL and `RUNSQLSTM` runs with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)] // one flag an option
pub struct Settings {
    /// `DATFMT` as written (`*USA`, `*JOB`); empty for ISO.
    pub datfmt: String,
    /// `DATSEP` as written (`/`, `*JOB`, `*BLANK`); empty for `*JOB`.
    pub datsep: String,
    /// `TIMFMT` as written (`*HMS`); empty for ISO.
    pub timfmt: String,
    /// `TIMSEP` as written; empty for `*JOB`.
    pub timsep: String,
    /// `DECMPT(*COMMA)`, decided at the precompile: a comma is the
    /// decimal point of numbers in the statements.
    pub comma: bool,
    /// `DFTRDBCOL`: the default schema of the static statements.
    pub dftrdbcol: Option<String>,
    /// `DYNDFTCOL(*YES)`: the dynamic statements take it too.
    pub dyndftcol: bool,
    /// `DYNUSRPRF(*OWNER)`: dynamic statements adopt the program's
    /// owner as static ones do.
    pub dynusrprf_owner: bool,
    /// `SQLPATH`: the path of the static statements, as `CURRENT PATH`
    /// spells it (`"A","B"`, `*LIBL`).
    pub path: Option<String>,
    /// `DECRESULT`.
    pub decresult: Option<DecResult>,
    /// `DECFLTRND`.
    pub decfltrnd: Option<DfRounding>,
    /// `EXTIND(*YES)`: indicator -5 stands for `DEFAULT`, -7 for a
    /// value not assigned.
    pub extind: bool,
    /// `SYSTIME(*NO)`: `CURRENT TEMPORAL SYSTEM_TIME` does not apply to
    /// the statements.
    pub systime_no: bool,
    /// At run time: the program (`LIB/NAME`) whose owner a dynamic
    /// statement does not adopt (`DYNUSRPRF(*USER)` in a program that
    /// adopts).
    pub unadopt: Option<String>,
    /// At run time: the inputs whose extended indicator is -5 (`D`,
    /// `DEFAULT`) or -7 (`U`, not assigned), by position (`D0,U3`).
    pub marks: String,
    /// At run time: the outputs that are character host variables, by
    /// position (`0,2`); a date or time bound for one is text in the
    /// formats in force.
    pub chars: String,
}

/// The job's own formats, for the `*JOB` values (`DATFMT`, `DATSEP`,
/// `TIMSEP` as the job's attributes spell them).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JobFormats {
    /// `*MDY`, `*DMY`, `*YMD`, `*JUL`.
    pub datfmt: String,
    /// The date separator.
    pub datsep: String,
    /// The time separator.
    pub timsep: String,
}

/// The job's formats as [`Settings`] reads them for `*JOB`.
#[must_use]
pub fn resolve_job(datfmt: &str, datsep: &str, timsep: &str) -> JobFormats {
    JobFormats {
        datfmt: datfmt.trim().to_ascii_uppercase(),
        datsep: datsep.to_string(),
        timsep: timsep.to_string(),
    }
}

/// A separator as a job attribute or an option spells it.
fn sep_char(s: &str) -> Option<char> {
    match s.trim().to_ascii_uppercase().as_str() {
        "*BLANK" | "B" => Some(' '),
        "" => s.chars().next(),
        _ => super::separator(s).flatten(),
    }
}

impl Settings {
    /// Whether every option is the engine's own.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The date format of character values: `None` for the engine's
    /// own (ISO); `job` answers `*JOB`.
    #[must_use]
    pub fn date_format(&self, job: Option<&JobFormats>) -> Option<(DateFmt, Option<char>)> {
        if self.datfmt.is_empty() {
            return None;
        }
        let fmt = if self.datfmt.eq_ignore_ascii_case("*JOB") {
            DateFmt::from_word(&job?.datfmt)?
        } else {
            DateFmt::from_word(&self.datfmt.to_ascii_uppercase())?
        };
        if let Some(s) = fmt.fixed_separator() {
            return Some((fmt, Some(s)));
        }
        let sep = if self.datsep.is_empty() || self.datsep.eq_ignore_ascii_case("*JOB") {
            job.and_then(|j| sep_char(&j.datsep)).or(Some('/'))
        } else {
            sep_char(&self.datsep)
        };
        Some((fmt, sep))
    }

    /// The time format of character values: `None` for ISO.
    #[must_use]
    pub fn time_format(&self, job: Option<&JobFormats>) -> Option<(TimeFmt, Option<char>)> {
        if self.timfmt.is_empty() {
            return None;
        }
        let fmt = TimeFmt::from_word(&self.timfmt.to_ascii_uppercase())?;
        if let Some(s) = fmt.fixed_separator() {
            return Some((fmt, Some(s)));
        }
        let sep = if self.timsep.is_empty() || self.timsep.eq_ignore_ascii_case("*JOB") {
            job.and_then(|j| sep_char(&j.timsep)).or(Some(':'))
        } else {
            sep_char(&self.timsep)
        };
        Some((fmt, sep))
    }

    /// The text form inside a statement descriptor: `KEY=value` items
    /// a space apart; empty for the default.
    #[must_use]
    pub fn encode(&self) -> String {
        let mut out: Vec<String> = Vec::new();
        let mut put = |k: &str, v: &str| {
            let v = if v == " " { "*BLANK" } else { v };
            out.push(format!("{k}={}", v.replace(' ', "")));
        };
        for (k, v) in [
            ("DF", &self.datfmt),
            ("DS", &self.datsep),
            ("TF", &self.timfmt),
            ("TS", &self.timsep),
        ] {
            if !v.is_empty() {
                put(k, v);
            }
        }
        if self.comma {
            put("DP", ",");
        }
        if let Some(s) = &self.dftrdbcol {
            put("DC", s);
        }
        if self.dyndftcol {
            put("DD", "Y");
        }
        if self.dynusrprf_owner {
            put("DU", "O");
        }
        if let Some(p) = &self.path {
            put("P", p);
        }
        if let Some(d) = self.decresult {
            put(
                "DR",
                &format!("{}.{}.{}", d.precision, d.scale, d.divide_scale),
            );
        }
        if let Some(r) = self.decfltrnd {
            put("FR", r.name());
        }
        if self.extind {
            put("XI", "Y");
        }
        if self.systime_no {
            put("ST", "N");
        }
        if let Some(u) = &self.unadopt {
            put("UA", u);
        }
        if !self.marks.is_empty() {
            put("XM", &self.marks);
        }
        if !self.chars.is_empty() {
            put("CO", &self.chars);
        }
        out.join(" ")
    }

    /// From [`Self::encode`]'s form; items not known are passed over.
    #[must_use]
    pub fn decode(s: &str) -> Self {
        let mut o = Self::default();
        for item in s.split(' ').filter(|i| !i.is_empty()) {
            let Some((k, v)) = item.split_once('=') else {
                continue;
            };
            match k {
                "DF" => o.datfmt = v.into(),
                "DS" => o.datsep = v.into(),
                "TF" => o.timfmt = v.into(),
                "TS" => o.timsep = v.into(),
                "DP" => o.comma = true,
                "DC" => o.dftrdbcol = Some(v.into()),
                "DD" => o.dyndftcol = true,
                "DU" => o.dynusrprf_owner = true,
                "P" => o.path = Some(v.into()),
                "DR" => o.decresult = super::decresult(v),
                "FR" => o.decfltrnd = DfRounding::parse(v),
                "XI" => o.extind = true,
                "ST" => o.systime_no = true,
                "UA" => o.unadopt = Some(v.into()),
                "XM" => o.marks = v.into(),
                "CO" => o.chars = v.into(),
                _ => {}
            }
        }
        o
    }

    /// What the engine reads while the statement runs.
    #[must_use]
    pub fn in_force(&self, job: Option<&JobFormats>) -> InForce {
        InForce {
            date: self.date_format(job),
            time: self.time_format(job),
            dec: self.decresult.unwrap_or_default(),
            systime_no: self.systime_no,
        }
    }
}

/// The options the running statement reads deep in its expressions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InForce {
    /// The date format of character values; `None` for ISO.
    pub date: Option<(DateFmt, Option<char>)>,
    /// The time format of character values; `None` for ISO.
    pub time: Option<(TimeFmt, Option<char>)>,
    /// `DECRESULT`.
    pub dec: DecResult,
    /// `SYSTIME(*NO)`.
    pub systime_no: bool,
}

thread_local! {
    static IN_FORCE: Cell<InForce> = Cell::new(InForce::default());
}

/// The options in force on this thread.
#[must_use]
pub fn current() -> InForce {
    IN_FORCE.with(Cell::get)
}

/// What was in force before [`apply`] or [`standby`]; back in force
/// when it drops.
#[must_use = "the options are in force while this lives"]
pub struct Applied(InForce);

impl Drop for Applied {
    fn drop(&mut self) {
        IN_FORCE.with(|c| c.set(self.0));
    }
}

/// Put `o` in force until the guard drops.
pub fn apply(o: InForce) -> Applied {
    Applied(IN_FORCE.with(|c| c.replace(o)))
}

/// The engine's own options in force until the guard drops: a statement
/// giving others a turn leaves none of its own behind.
pub fn standby() -> Applied {
    apply(InForce::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let s = Settings {
            datfmt: "*MDY".into(),
            datsep: " ".into(),
            timfmt: "*HMS".into(),
            timsep: "*JOB".into(),
            comma: true,
            dftrdbcol: Some("MYLIB".into()),
            dyndftcol: true,
            dynusrprf_owner: true,
            path: Some("\"A\",\"B\"".into()),
            decresult: Some(DecResult {
                precision: 63,
                scale: 31,
                divide_scale: 5,
            }),
            decfltrnd: Some(DfRounding::HalfUp),
            extind: true,
            systime_no: true,
            unadopt: Some("L/P".into()),
            marks: "D0,U3".into(),
            chars: "0,2".into(),
        };
        let mut want = s.clone();
        want.datsep = "*BLANK".into();
        assert_eq!(Settings::decode(&s.encode()), want);
        assert_eq!(Settings::default().encode(), "");
    }

    #[test]
    fn job_formats_answer_job() {
        let job = resolve_job("*DMY", ".", ",");
        let s = Settings {
            datfmt: "*JOB".into(),
            datsep: "*JOB".into(),
            timfmt: "*HMS".into(),
            ..Settings::default()
        };
        assert_eq!(s.date_format(Some(&job)), Some((DateFmt::Dmy, Some('.'))));
        assert_eq!(s.time_format(Some(&job)), Some((TimeFmt::Hms, Some(','))));
        assert_eq!(s.date_format(None), None);
        let usa = Settings {
            datfmt: "*USA".into(),
            ..Settings::default()
        };
        assert_eq!(usa.date_format(None), Some((DateFmt::Usa, Some('/'))));
    }

    #[test]
    fn guards_restore() {
        let o = InForce {
            dec: DecResult {
                precision: 63,
                scale: 31,
                divide_scale: 0,
            },
            ..InForce::default()
        };
        {
            let _g = apply(o);
            assert_eq!(current().dec.precision, 63);
            {
                let _s = standby();
                assert_eq!(current().dec.precision, 31);
            }
            assert_eq!(current().dec.precision, 63);
        }
        assert_eq!(current(), InForce::default());
    }
}
