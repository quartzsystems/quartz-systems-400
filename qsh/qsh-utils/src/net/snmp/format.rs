// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Bindings as Net-SNMP prints them: `OID = TYPE: value`, the OID in
//! numbers (QS/400 has no MIB modules to name it from), and the `-O`
//! letters that change that: `n` (numbers, as always), `q` and `Q`
//! (no type; `q` without the `=`), `v` (the value alone), `t` (time
//! ticks as a number).

use snmp::Oid;
use snmp::value::{Value, VarBind};

/// The `-O` options.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Out {
    /// `q`: no `=` and no type.
    pub quick: bool,
    /// `Q`: no type, the `=` kept.
    pub quick_eq: bool,
    /// `v`: the value alone.
    pub value_only: bool,
    /// `t`: time ticks as a number.
    pub raw_ticks: bool,
}

impl Out {
    /// From the `-O` letters given.
    ///
    /// # Errors
    /// The message for a letter not supported.
    pub fn from_letters(s: &str) -> Result<Self, String> {
        let mut o = Self::default();
        for c in s.chars() {
            match c {
                'n' => {}
                'q' => o.quick = true,
                'Q' => o.quick_eq = true,
                'v' => o.value_only = true,
                't' => o.raw_ticks = true,
                c => {
                    return Err(format!(
                        "The output option -O{c} is not supported; n, q, Q, v and t are."
                    ));
                }
            }
        }
        Ok(o)
    }

    /// One binding's line, newline included.
    #[must_use]
    pub fn line(&self, vb: &VarBind) -> String {
        let typed = !(self.quick || self.quick_eq);
        let v = value(
            &vb.value,
            typed,
            self.raw_ticks,
            self.quick || self.quick_eq,
        );
        if self.value_only {
            return format!("{v}\n");
        }
        let sep = if self.quick { " " } else { " = " };
        format!("{}{sep}{v}\n", oid(&vb.oid))
    }
}

/// An OID with its leading dot.
#[must_use]
pub fn oid(o: &Oid) -> String {
    format!(".{o}")
}

fn printable(b: &[u8]) -> bool {
    b.iter()
        .all(|&c| (0x20..0x7f).contains(&c) || matches!(c, b'\t' | b'\r' | b'\n'))
}

fn quoted(b: &[u8]) -> String {
    let mut s = String::from("\"");
    for &c in b {
        if c == b'"' || c == b'\\' {
            s.push('\\');
        }
        s.push(char::from(c));
    }
    s.push('"');
    s
}

/// Bytes as Net-SNMP's hex: two digits and a space each, sixteen to a
/// line.
#[must_use]
pub fn hex_bytes(b: &[u8]) -> String {
    let mut s = String::new();
    for (i, c) in b.iter().enumerate() {
        if i > 0 && i % 16 == 0 {
            s.push('\n');
        }
        s.push_str(&format!("{c:02X} "));
    }
    s
}

/// Time ticks as `D day(s), H:MM:SS.cc` (or `D:H:MM:SS.cc` quick).
#[must_use]
pub fn ticks(t: u32, quick: bool) -> String {
    let cs = t % 100;
    let secs = t / 100;
    let (d, h, m, s) = (secs / 86_400, secs / 3600 % 24, secs / 60 % 60, secs % 60);
    if quick {
        return format!("{d}:{h}:{m:02}:{s:02}.{cs:02}");
    }
    match d {
        0 => format!("{h}:{m:02}:{s:02}.{cs:02}"),
        1 => format!("1 day, {h}:{m:02}:{s:02}.{cs:02}"),
        d => format!("{d} days, {h}:{m:02}:{s:02}.{cs:02}"),
    }
}

fn value(v: &Value, typed: bool, raw_ticks: bool, quick: bool) -> String {
    let (ty, text) = match v {
        Value::Integer(i) => ("INTEGER", i.to_string()),
        Value::OctetString(b) if printable(b) => ("STRING", quoted(b)),
        Value::OctetString(b) => ("Hex-STRING", hex_bytes(b)),
        Value::Null => return "NULL".into(),
        Value::ObjectId(o) => ("OID", oid(o)),
        Value::IpAddress(a) => ("IpAddress", std::net::Ipv4Addr::from(*a).to_string()),
        Value::Counter32(n) => ("Counter32", n.to_string()),
        Value::Gauge32(n) => ("Gauge32", n.to_string()),
        Value::TimeTicks(t) if raw_ticks => ("Timeticks", t.to_string()),
        Value::TimeTicks(t) if quick => ("Timeticks", ticks(*t, true)),
        Value::TimeTicks(t) => ("Timeticks", format!("({t}) {}", ticks(*t, false))),
        Value::Opaque(b) => ("OPAQUE", hex_bytes(b)),
        Value::Counter64(n) => ("Counter64", n.to_string()),
        Value::NoSuchObject => {
            return "No Such Object available on this agent at this OID".into();
        }
        Value::NoSuchInstance => {
            return "No Such Instance currently exists at this OID".into();
        }
        Value::EndOfMibView => {
            return "No more variables left in this MIB View (It is past the end of the MIB tree)"
                .into();
        }
    };
    if typed { format!("{ty}: {text}") } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vb(v: Value) -> VarBind {
        VarBind::new("1.3.6.1.2.1.1.1.0".parse().unwrap(), v)
    }

    #[test]
    fn lines() {
        let o = Out::default();
        assert_eq!(
            o.line(&vb(Value::text("a \"b\""))),
            ".1.3.6.1.2.1.1.1.0 = STRING: \"a \\\"b\\\"\"\n"
        );
        assert_eq!(
            o.line(&vb(Value::OctetString(vec![0, 0xab]))),
            ".1.3.6.1.2.1.1.1.0 = Hex-STRING: 00 AB \n"
        );
        assert_eq!(
            o.line(&vb(Value::TimeTicks(9_000_123))),
            ".1.3.6.1.2.1.1.1.0 = Timeticks: (9000123) 1 day, 1:00:01.23\n"
        );
        let q = Out::from_letters("q").unwrap();
        assert_eq!(q.line(&vb(Value::Integer(-3))), ".1.3.6.1.2.1.1.1.0 -3\n");
        assert_eq!(
            q.line(&vb(Value::TimeTicks(9_000_123))),
            ".1.3.6.1.2.1.1.1.0 1:1:00:01.23\n"
        );
        let qq = Out::from_letters("Q").unwrap();
        assert_eq!(qq.line(&vb(Value::Gauge32(7))), ".1.3.6.1.2.1.1.1.0 = 7\n");
        let v = Out::from_letters("nv").unwrap();
        assert_eq!(
            v.line(&vb(Value::IpAddress([10, 0, 0, 1]))),
            "IpAddress: 10.0.0.1\n"
        );
        let t = Out::from_letters("t").unwrap();
        assert_eq!(
            t.line(&vb(Value::TimeTicks(5))),
            ".1.3.6.1.2.1.1.1.0 = Timeticks: 5\n"
        );
        assert!(Out::from_letters("f").is_err());
        assert_eq!(hex_bytes(&[1; 17]).matches('\n').count(), 1);
    }
}
