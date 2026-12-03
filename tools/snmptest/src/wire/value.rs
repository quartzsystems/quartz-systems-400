// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A variable's value, independent of the codec's types.

use std::fmt;

use super::Oid;
use crate::Error;

/// A value in a variable binding (RFC 2578 and RFC 3416's exceptions).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// `INTEGER` / `Integer32`.
    Integer(i64),
    /// `OCTET STRING`.
    OctetString(Vec<u8>),
    /// `OBJECT IDENTIFIER`.
    Oid(Oid),
    /// `NULL` (a request's value).
    Null,
    /// `IpAddress`.
    IpAddress([u8; 4]),
    /// `Counter32`.
    Counter32(u32),
    /// `Gauge32` / `Unsigned32`.
    Gauge32(u32),
    /// `TimeTicks`.
    TimeTicks(u32),
    /// `Opaque`.
    Opaque(Vec<u8>),
    /// `Counter64`.
    Counter64(u64),
    /// `noSuchObject`.
    NoSuchObject,
    /// `noSuchInstance`.
    NoSuchInstance,
    /// `endOfMibView`.
    EndOfMibView,
}

impl Value {
    /// The type's name, as a structure record writes it.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Integer(_) => "INTEGER",
            Value::OctetString(_) => "OCTET-STRING",
            Value::Oid(_) => "OID",
            Value::Null => "NULL",
            Value::IpAddress(_) => "IpAddress",
            Value::Counter32(_) => "Counter32",
            Value::Gauge32(_) => "Gauge32",
            Value::TimeTicks(_) => "TimeTicks",
            Value::Opaque(_) => "Opaque",
            Value::Counter64(_) => "Counter64",
            Value::NoSuchObject => "noSuchObject",
            Value::NoSuchInstance => "noSuchInstance",
            Value::EndOfMibView => "endOfMibView",
        }
    }

    /// Whether this is one of the three exceptions.
    pub fn is_exception(&self) -> bool {
        matches!(
            self,
            Value::NoSuchObject | Value::NoSuchInstance | Value::EndOfMibView
        )
    }

    /// An unsigned or integer value as a number.
    pub fn as_u64(&self) -> Option<u64> {
        match *self {
            Value::Integer(i) => u64::try_from(i).ok(),
            Value::Counter32(n) | Value::Gauge32(n) | Value::TimeTicks(n) => Some(u64::from(n)),
            Value::Counter64(n) => Some(n),
            _ => None,
        }
    }

    /// The bytes of an octet string.
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Value::OctetString(b) | Value::Opaque(b) => Some(b),
            _ => None,
        }
    }

    /// Parses `TYPE VALUE` for a set: `s` (string), `x` (hex), `i`, `u`
    /// (Gauge32), `c` (Counter32), `t` (`TimeTicks`), `o` (OID), `a` (IPv4), `C`
    /// (Counter64), Net-SNMP's letters.
    pub fn parse(ty: &str, v: &str) -> Result<Value, Error> {
        let bad = || Error::Usage(format!("bad value {ty} {v}"));
        Ok(match ty {
            "s" => Value::OctetString(v.as_bytes().to_vec()),
            "x" => {
                let h: String = v.chars().filter(char::is_ascii_hexdigit).collect();
                if !h.len().is_multiple_of(2) {
                    return Err(bad());
                }
                Value::OctetString(
                    (0..h.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&h[i..i + 2], 16))
                        .collect::<Result<_, _>>()
                        .map_err(|_| bad())?,
                )
            }
            "i" => Value::Integer(v.parse().map_err(|_| bad())?),
            "u" => Value::Gauge32(v.parse().map_err(|_| bad())?),
            "c" => Value::Counter32(v.parse().map_err(|_| bad())?),
            "t" => Value::TimeTicks(v.parse().map_err(|_| bad())?),
            "C" => Value::Counter64(v.parse().map_err(|_| bad())?),
            "o" => Value::Oid(Oid::parse(v)?),
            "a" => {
                let ip: std::net::Ipv4Addr = v.parse().map_err(|_| bad())?;
                Value::IpAddress(ip.octets())
            }
            "n" => Value::Null,
            _ => return Err(bad()),
        })
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Integer(i) => write!(f, "INTEGER: {i}"),
            Value::OctetString(b) => {
                if b.iter()
                    .all(|c| (0x20..0x7f).contains(c) || *c == b'\n' || *c == b'\r')
                {
                    write!(f, "STRING: \"{}\"", String::from_utf8_lossy(b))
                } else {
                    f.write_str("Hex-STRING:")?;
                    for c in b {
                        write!(f, " {c:02X}")?;
                    }
                    Ok(())
                }
            }
            Value::Oid(o) => write!(f, "OID: {o}"),
            Value::Null => f.write_str("NULL"),
            Value::IpAddress(a) => write!(f, "IpAddress: {}.{}.{}.{}", a[0], a[1], a[2], a[3]),
            Value::Counter32(n) => write!(f, "Counter32: {n}"),
            Value::Gauge32(n) => write!(f, "Gauge32: {n}"),
            Value::TimeTicks(n) => write!(f, "Timeticks: ({n})"),
            Value::Opaque(b) => write!(f, "Opaque: {} bytes", b.len()),
            Value::Counter64(n) => write!(f, "Counter64: {n}"),
            Value::NoSuchObject => f.write_str("noSuchObject"),
            Value::NoSuchInstance => f.write_str("noSuchInstance"),
            Value::EndOfMibView => f.write_str("endOfMibView"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_set_values() {
        assert_eq!(
            Value::parse("s", "hi").unwrap(),
            Value::OctetString(b"hi".to_vec())
        );
        assert_eq!(
            Value::parse("x", "0a ff").unwrap(),
            Value::OctetString(vec![10, 255])
        );
        assert_eq!(
            Value::parse("a", "10.0.0.1").unwrap(),
            Value::IpAddress([10, 0, 0, 1])
        );
        assert!(Value::parse("i", "x").is_err());
        assert!(Value::parse("q", "1").is_err());
        assert_eq!(Value::Integer(3).to_string(), "INTEGER: 3");
        assert_eq!(
            Value::OctetString(vec![0, 1]).to_string(),
            "Hex-STRING: 00 01"
        );
    }
}
