// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `OID TYPE VALUE` triples, as `snmpset` and `snmptrap` take them, with
//! Net-SNMP's type letters: `i` integer, `u` unsigned (`Gauge32`), `c`
//! `Counter32`, `C` `Counter64`, `t` time ticks, `a` IP address, `o`
//! OID, `s` string, `x` hex string, `d` decimal string, `n` null. The
//! letters that need a MIB (`=`, `b` bits) or Net-SNMP's opaque types
//! (`U`, `I`, `F`, `D`) are refused.

use std::net::Ipv4Addr;

use snmp::value::{Value, VarBind};

/// One value of a type letter.
///
/// # Errors
/// The message for a value that does not fit the type, or a type
/// refused or unknown.
pub fn value(ty: &str, text: &str) -> Result<Value, String> {
    let bad = |what: &str| format!("{text}: not a valid {what}.");
    Ok(match ty {
        "i" => Value::Integer(text.parse().map_err(|_| bad("integer"))?),
        "u" => Value::Gauge32(text.parse().map_err(|_| bad("unsigned value"))?),
        "c" => Value::Counter32(text.parse().map_err(|_| bad("counter"))?),
        "C" => Value::Counter64(text.parse().map_err(|_| bad("64-bit counter"))?),
        "t" => Value::TimeTicks(text.parse().map_err(|_| bad("time ticks value"))?),
        "a" => Value::IpAddress(
            text.parse::<Ipv4Addr>()
                .map_err(|_| bad("IPv4 address"))?
                .octets(),
        ),
        "o" => Value::ObjectId(super::oid(text)?),
        "s" => Value::OctetString(text.as_bytes().to_vec()),
        "x" => Value::OctetString(super::hex(text)?),
        "d" => Value::OctetString(
            text.split(|c: char| c == '.' || c.is_ascii_whitespace())
                .filter(|p| !p.is_empty())
                .map(|p| p.parse::<u8>().map_err(|_| bad("decimal string")))
                .collect::<Result<_, _>>()?,
        ),
        "n" => Value::Null,
        "=" | "b" => {
            return Err(format!(
                "The type {ty} needs a MIB module; QS/400 has none. Give the type's letter."
            ));
        }
        "U" | "I" | "F" | "D" => {
            return Err(format!("The opaque type {ty} is not supported."));
        }
        _ => {
            return Err(format!(
                "{ty}: not a type; give i, u, c, C, t, a, o, s, x, d or n."
            ));
        }
    })
}

/// The bindings of `OID TYPE VALUE` triples.
///
/// # Errors
/// The message for an incomplete triple or a bad OID or value.
pub fn triples(ops: &[String]) -> Result<Vec<VarBind>, String> {
    if !ops.len().is_multiple_of(3) {
        return Err("Each object needs a type and a value: OID TYPE VALUE.".into());
    }
    ops.chunks(3)
        .map(|t| Ok(VarBind::new(super::oid(&t[0])?, value(&t[1], &t[2])?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types() {
        assert_eq!(value("i", "-4").unwrap(), Value::Integer(-4));
        assert_eq!(
            value("a", "10.1.2.3").unwrap(),
            Value::IpAddress([10, 1, 2, 3])
        );
        assert_eq!(
            value("x", "0a 0B").unwrap(),
            Value::OctetString(vec![10, 11])
        );
        assert_eq!(
            value("d", "1.2.255").unwrap(),
            Value::OctetString(vec![1, 2, 255])
        );
        assert_eq!(
            value("C", "5000000000").unwrap(),
            Value::Counter64(5_000_000_000)
        );
        assert!(value("i", "x").is_err());
        assert!(value("b", "1").unwrap_err().contains("MIB"));
        assert!(value("q", "1").is_err());
        let v: Vec<String> = ["1.3.6.1.2.1.1.6.0", "s", "here"]
            .map(String::from)
            .to_vec();
        assert_eq!(triples(&v).unwrap()[0].value, Value::text("here"));
        assert!(triples(&v[..2]).is_err());
    }
}
