// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `/QIBM/UserData/OS400/SNMP/msgtrap.conf` (docs/SNMP.md §6.3): the
//! operator messages sent as `qs400MessageTrap`. One message ID a line
//! (`CPF0907`), or a generic one ending in `*` (`CPI09*`); `#` starts a
//! comment; case does not matter.

/// Where the file is.
pub const PATH: &str = "/QIBM/UserData/OS400/SNMP/msgtrap.conf";

/// The IDs the file names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MsgTraps {
    exact: Vec<String>,
    generic: Vec<String>,
}

/// A line the file could not use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadLine {
    /// Its number, from 1.
    pub line: usize,
    /// What it held.
    pub text: String,
}

fn is_id_part(s: &str) -> bool {
    s.len() <= 7 && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl MsgTraps {
    /// No message.
    pub const EMPTY: Self = Self {
        exact: Vec::new(),
        generic: Vec::new(),
    };

    /// Read the file's text; the lines that are not IDs are given back.
    #[must_use]
    pub fn parse(text: &str) -> (Self, Vec<BadLine>) {
        let mut out = Self::default();
        let mut bad = Vec::new();
        for (i, raw) in text.lines().enumerate() {
            let s = raw.split('#').next().unwrap_or("").trim();
            if s.is_empty() {
                continue;
            }
            let up = s.to_ascii_uppercase();
            match up.strip_suffix('*') {
                Some(stem) if !stem.is_empty() && is_id_part(stem) && stem.len() < 7 => {
                    out.generic.push(stem.to_string());
                }
                None if up.len() == 7 && is_id_part(&up) => out.exact.push(up),
                _ => bad.push(BadLine {
                    line: i + 1,
                    text: raw.to_string(),
                }),
            }
        }
        (out, bad)
    }

    /// Whether message `id` is sent as a trap.
    #[must_use]
    pub fn matches(&self, id: &str) -> bool {
        let id = id.trim().to_ascii_uppercase();
        self.exact.contains(&id) || self.generic.iter().any(|g| id.starts_with(g.as_str()))
    }

    /// Whether it names no message.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.exact.is_empty() && self.generic.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_generic_ids() {
        let (t, bad) = MsgTraps::parse(
            "# operator messages\ncpf0907\n  CPI09*  # every one\n\nTOOLONGID\n*\nCPF 123\n",
        );
        assert!(t.matches("CPF0907"));
        assert!(t.matches("cpi0953"));
        assert!(!t.matches("CPF0908"));
        assert_eq!(
            bad.iter().map(|b| b.line).collect::<Vec<_>>(),
            vec![5, 6, 7]
        );
        assert!(MsgTraps::parse("").0.is_empty());
    }
}
