// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Column types on the wire and the values in them: the SQL type
//! (even, one more when null-capable), the bytes a value takes in a
//! row, scale and precision as the data format carries them, the CCSID.

use qdecimal::{Decimal, Float, Integer, Packed, Rounding, Zoned};
use sql::value::{Timestamp, Value};

use crate::text;

/// SQL types.
#[allow(missing_docs)]
pub mod sqltype {
    pub const DATE: u16 = 384;
    pub const TIME: u16 = 388;
    pub const TIMESTAMP: u16 = 392;
    pub const VARCHAR: u16 = 448;
    pub const CHAR: u16 = 452;
    pub const LONGVARCHAR: u16 = 456;
    pub const VARGRAPHIC: u16 = 464;
    pub const GRAPHIC: u16 = 468;
    pub const LONGVARGRAPHIC: u16 = 472;
    pub const FLOAT: u16 = 480;
    pub const DECIMAL: u16 = 484;
    pub const NUMERIC: u16 = 488;
    pub const BIGINT: u16 = 492;
    pub const INTEGER: u16 = 496;
    pub const SMALLINT: u16 = 500;
    pub const VARBINARY: u16 = 908;
    pub const BINARY: u16 = 912;
    pub const BLOB: u16 = 404;
    pub const CLOB: u16 = 408;
    pub const DBCLOB: u16 = 412;
    pub const BLOB_LOCATOR: u16 = 960;
    pub const CLOB_LOCATOR: u16 = 964;
    pub const DBCLOB_LOCATOR: u16 = 968;
}

/// A column or parameter marker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColType {
    /// The even SQL type.
    pub base: u16,
    /// Null-capable.
    pub null: bool,
    /// Bytes in a row.
    pub len: u32,
    /// The format's first number: scale, or characters for text.
    pub scale: u16,
    /// The format's second number: precision of numbers.
    pub precision: u16,
    /// CCSID (0 for numbers).
    pub ccsid: u16,
    /// The name.
    pub name: String,
    /// Whether it comes from a table's column (the format's join byte).
    pub column: bool,
    /// A `CALL`'s marker: its parameter's mode, 1 `IN`, 2 `OUT`, 3
    /// `INOUT`; 0 for anything else.
    pub mode: u8,
    /// A LOB's largest size (characters for a `DBCLOB`), the format's
    /// LOB size; 0 for other types.
    pub lob_max: u32,
    /// A marker's locator: the handle the client writes the value to.
    pub locator: u32,
}

impl ColType {
    /// From a `DESCRIBE` entry: SQLTYPE, SQLLEN (precision * 256 +
    /// scale for decimals) and the name.
    pub fn from_describe(sqltype: i64, sqllen: i64, name: &str) -> Self {
        let t = u16::try_from(sqltype.max(0)).unwrap_or(sqltype::VARCHAR);
        let base = t & !1;
        let null = t & 1 == 1;
        let n = u32::try_from(sqllen.max(0)).unwrap_or(0);
        let (len, scale, precision, ccsid) = match base {
            sqltype::VARCHAR | sqltype::LONGVARCHAR => (n + 2, n, 0, 37),
            sqltype::CHAR => (n, n, 0, 37),
            sqltype::VARGRAPHIC => (2 * n + 2, n, 0, 13488),
            sqltype::GRAPHIC => (2 * n, n, 0, 13488),
            sqltype::DECIMAL => (n / 256 / 2 + 1, n % 256, n / 256, 0),
            sqltype::NUMERIC => (n / 256, n % 256, n / 256, 0),
            sqltype::BIGINT => (8, 0, 19, 0),
            sqltype::INTEGER => (4, 0, 9, 0),
            sqltype::SMALLINT => (2, 0, 4, 0),
            sqltype::FLOAT => (n, 0, if n == 4 { 24 } else { 53 }, 0),
            sqltype::DATE => (n.max(8), n.max(8), 0, 37),
            sqltype::TIME => (8, 8, 0, 37),
            sqltype::TIMESTAMP => (26, 26, 0, 37),
            sqltype::VARBINARY => (n + 2, n, 0, 65535),
            // A handle; the text in CCSID 1200 (JDBC's NCLOB).
            sqltype::DBCLOB_LOCATOR => (4, 0, 9, 1200),
            _ => (n, n, 0, 65535),
        };
        Self {
            base,
            null,
            len,
            scale: u16::try_from(scale).unwrap_or(u16::MAX),
            precision: u16::try_from(precision).unwrap_or(u16::MAX),
            ccsid: u16::try_from(ccsid).unwrap_or(37),
            name: name.trim_end().to_string(),
            column: false,
            mode: 0,
            // The catalog's `DBCLOB` as the primary describes it.
            lob_max: if base == sqltype::DBCLOB_LOCATOR {
                0x0020_0000
            } else {
                0
            },
            locator: 0,
        }
    }

    /// A LOB column or marker of SQLTYPE `sqltype` (404, 408 or 412,
    /// odd when null-capable), `sqllen` long (characters for a
    /// `DBCLOB`), in `ccsid`: a locator when it can hold more bytes
    /// than the client's LOB threshold, else the value in the row (its
    /// length in 4 bytes, then room for the largest).
    pub fn lob(sqltype: i64, sqllen: i64, ccsid: u16, name: &str, threshold: u32) -> Self {
        let t = u16::try_from(sqltype.max(0)).unwrap_or(sqltype::CLOB);
        let (base, null) = (t & !1, t & 1 == 1);
        let max = u32::try_from(sqllen.max(0)).unwrap_or(u32::MAX);
        let unit = if base == sqltype::DBCLOB { 2 } else { 1 };
        let bytes = u64::from(max) * unit;
        let ccsid = match base {
            sqltype::BLOB => 65535,
            sqltype::DBCLOB if ccsid == 0 => 1200,
            _ if ccsid == 0 => 37,
            _ => ccsid,
        };
        let (base, len) = if bytes > u64::from(threshold) {
            (base + (sqltype::BLOB_LOCATOR - sqltype::BLOB), 4)
        } else {
            (base, 4 + u32::try_from(bytes).unwrap_or(u32::MAX - 4))
        };
        Self {
            base,
            null,
            len,
            scale: 0,
            precision: 0,
            ccsid,
            name: name.trim_end().to_string(),
            column: false,
            mode: 0,
            lob_max: max,
            locator: 0,
        }
    }

    /// Whether the column or marker is a LOB locator.
    pub fn is_locator(&self) -> bool {
        matches!(
            self.base,
            sqltype::BLOB_LOCATOR | sqltype::CLOB_LOCATOR | sqltype::DBCLOB_LOCATOR
        )
    }

    /// Bytes a LOB character takes: 2 for a `DBCLOB`, else 1.
    pub fn lob_unit(&self) -> usize {
        match self.base {
            sqltype::DBCLOB | sqltype::DBCLOB_LOCATOR => 2,
            _ => 1,
        }
    }

    /// A VARCHAR of `n` bytes.
    pub fn varchar(name: &str, n: u32, null: bool) -> Self {
        Self::from_describe(
            i64::from(sqltype::VARCHAR) + i64::from(null),
            i64::from(n),
            name,
        )
    }

    /// An INTEGER.
    pub fn integer(name: &str, null: bool) -> Self {
        Self::from_describe(i64::from(sqltype::INTEGER) + i64::from(null), 4, name)
    }

    /// A SMALLINT.
    pub fn smallint(name: &str, null: bool) -> Self {
        Self::from_describe(i64::from(sqltype::SMALLINT) + i64::from(null), 2, name)
    }

    /// The format's parameter type byte: 0xF1 output, 0xF2 input and
    /// output, else 0xF0 input.
    pub fn direction(&self) -> u8 {
        match self.mode {
            2 => 0xF1,
            3 => 0xF2,
            _ => 0xF0,
        }
    }

    /// Whether a `CALL` gives the marker back.
    pub fn is_output(&self) -> bool {
        matches!(self.mode, 2 | 3)
    }

    /// The SQL type with its null bit.
    pub fn sqltype(&self) -> u16 {
        self.base + u16::from(self.null)
    }

    /// Whether the type holds UTF-16 text.
    fn graphic(&self) -> bool {
        matches!(self.ccsid, 1200 | 13488 | 61952)
    }

    /// The precision and scale of a decimal type.
    fn digits(&self) -> (u8, u8) {
        let p = match self.base {
            sqltype::DECIMAL | sqltype::NUMERIC => self.precision,
            _ => 31,
        };
        (
            u8::try_from(p.min(63)).unwrap_or(31),
            u8::try_from(self.scale.min(63)).unwrap_or(0),
        )
    }
}

/// A date in the job's format (`*MDY`, `/`), as an 8-byte field holds it.
fn date_text(d: db::record::datetime::Date, width: u32) -> String {
    if width >= 10 {
        format!("{:04}-{:02}-{:02}", d.year, d.month, d.day)
    } else {
        format!("{:02}/{:02}/{:02}", d.month, d.day, d.year % 100)
    }
}

fn text_of(v: &Value, c: &ColType) -> String {
    match v {
        Value::Date(d) => date_text(*d, c.len),
        Value::Time(t) => format!("{:02}.{:02}.{:02}", t.hour, t.minute, t.second),
        Value::Timestamp(t) => t.render_field(),
        other => other.as_text(),
    }
}

/// The value a null field's bytes hold: empty text or zero.
pub fn empty(c: &ColType) -> Value {
    match c.base {
        sqltype::DECIMAL
        | sqltype::NUMERIC
        | sqltype::BIGINT
        | sqltype::INTEGER
        | sqltype::SMALLINT
        | sqltype::FLOAT => Value::int(0),
        sqltype::DATE | sqltype::TIME | sqltype::TIMESTAMP => Value::Null,
        _ => Value::Str(String::new()),
    }
}

/// `v` as the bytes of a field of type `c` (exactly `c.len` bytes).
pub fn encode(v: &Value, c: &ColType) -> Vec<u8> {
    let n = c.len as usize;
    let mut out = match c.base {
        // Binary data as it is, after its length when it varies.
        sqltype::VARBINARY => {
            let b = bytes_of(v);
            let b = &b[..b.len().min(n.saturating_sub(2))];
            let mut out = crate::reply::len16(b.len()).to_be_bytes().to_vec();
            out.extend_from_slice(b);
            out
        }
        sqltype::BINARY => bytes_of(v),
        sqltype::BLOB_LOCATOR | sqltype::CLOB_LOCATOR | sqltype::DBCLOB_LOCATOR => {
            u32::try_from(v.as_i64().unwrap_or(0))
                .unwrap_or(0)
                .to_be_bytes()
                .to_vec()
        }
        // A LOB in the row: its length in characters, then its bytes.
        sqltype::BLOB | sqltype::CLOB | sqltype::DBCLOB => {
            let mut b = lob_bytes(v, c);
            let unit = c.lob_unit();
            let keep = b.len().min(n.saturating_sub(4)) / unit * unit;
            b.truncate(keep);
            let mut out = crate::reply::len32(b.len() / unit).to_be_bytes().to_vec();
            out.extend(b);
            out
        }
        sqltype::VARCHAR | sqltype::LONGVARCHAR | sqltype::VARGRAPHIC => {
            let mut b = if c.graphic() {
                text::utf16(&text_of(v, c))
            } else {
                text::ebcdic(&text_of(v, c))
            };
            b.truncate(n.saturating_sub(2));
            let mut out = crate::reply::len16(if c.graphic() { b.len() / 2 } else { b.len() })
                .to_be_bytes()
                .to_vec();
            out.extend(b);
            let pad = if c.graphic() {
                [0x00, 0x20]
            } else {
                [0x40, 0x40]
            };
            while out.len() < n {
                out.push(pad[out.len() % 2]);
            }
            out
        }
        sqltype::CHAR | sqltype::DATE | sqltype::TIME | sqltype::TIMESTAMP | sqltype::GRAPHIC => {
            if c.graphic() {
                let mut b = text::utf16(&text_of(v, c));
                while b.len() < n {
                    b.extend([0x00, 0x20]);
                }
                b
            } else {
                text::ebcdic_fixed(&text_of(v, c), n)
            }
        }
        // A float as it is, past a decimal's digits too.
        sqltype::FLOAT => {
            let x = v.as_f64().unwrap_or(0.0);
            if c.len == 4 {
                Float::SINGLE
            } else {
                Float::DOUBLE
            }
            .encode_f64(x)
            .unwrap_or_default()
        }
        sqltype::DECIMAL
        | sqltype::NUMERIC
        | sqltype::BIGINT
        | sqltype::INTEGER
        | sqltype::SMALLINT => {
            let d = v.as_decimal().unwrap_or_else(|_| Decimal::zero());
            number(&d, c)
        }
        _ => text::ebcdic_fixed(&text_of(v, c), n),
    };
    out.resize(n, 0);
    out
}

#[allow(clippy::many_single_char_names)]
fn number(d: &Decimal, c: &ColType) -> Vec<u8> {
    let (p, s) = c.digits();
    let r = match c.base {
        // Positive packed values carry the preferred sign F.
        sqltype::DECIMAL => Packed::new(p, s)
            .and_then(|k| k.encode(d, Rounding::Truncate))
            .map(|mut b| {
                if let Some(last) = b.last_mut()
                    && *last & 0x0F == 0x0C
                {
                    *last |= 0x0F;
                }
                b
            }),
        sqltype::NUMERIC => Zoned::new(p, s).and_then(|k| k.encode(d, Rounding::Truncate)),
        sqltype::BIGINT => Integer::new(8, true).and_then(|k| k.encode(d)),
        sqltype::INTEGER => Integer::new(4, true).and_then(|k| k.encode(d)),
        sqltype::SMALLINT => Integer::new(2, true).and_then(|k| k.encode(d)),
        _ => if c.len == 4 {
            Float::SINGLE
        } else {
            Float::DOUBLE
        }
        .encode(d),
    };
    r.unwrap_or_default()
}

/// The value of a field of type `c` in `b`.
#[allow(clippy::many_single_char_names)]
pub fn decode(b: &[u8], c: &ColType) -> Value {
    match c.base {
        sqltype::VARCHAR | sqltype::LONGVARCHAR | sqltype::VARGRAPHIC => {
            let n = usize::from(crate::reply::be16(b, 0));
            if c.graphic() {
                Value::Str(text::from_utf16(crate::reply::slice(b, 2, 2 * n)))
            } else {
                Value::Str(text::decode(
                    u32::from(c.ccsid),
                    crate::reply::slice(b, 2, n),
                ))
            }
        }
        sqltype::CHAR | sqltype::GRAPHIC => {
            if c.graphic() {
                Value::Str(text::from_utf16(b))
            } else {
                Value::Str(text::decode(u32::from(c.ccsid), b))
            }
        }
        sqltype::DATE => {
            let t = text::decode(u32::from(c.ccsid), b);
            sql::value::parse_date(t.trim())
                .or_else(|| mdy(t.trim()))
                .map_or(Value::Null, Value::Date)
        }
        sqltype::TIME => {
            let t = text::decode(u32::from(c.ccsid), b).replace('.', ":");
            sql::value::parse_time(t.trim()).map_or(Value::Null, Value::Time)
        }
        sqltype::TIMESTAMP => {
            let t = text::decode(u32::from(c.ccsid), b);
            let t = t.trim();
            // `yyyy-mm-dd-hh.mm.ss.ffffff` or with a blank and colons.
            let fixed: String = t
                .char_indices()
                .map(|(i, ch)| match (i, ch) {
                    (10, '-') => ' ',
                    (13 | 16, '.') => ':',
                    _ => ch,
                })
                .collect();
            Timestamp::parse(&fixed).map_or(Value::Null, Value::Timestamp)
        }
        #[allow(clippy::cast_possible_truncation)] // a single's bytes
        sqltype::FLOAT => match if b.len() == 4 {
            Float::SINGLE
        } else {
            Float::DOUBLE
        }
        .decode_f64(b)
        {
            Ok(x) if b.len() == 4 => Value::Real(x as f32),
            Ok(x) => Value::Double(x),
            Err(_) => Value::Null,
        },
        sqltype::DECIMAL
        | sqltype::NUMERIC
        | sqltype::BIGINT
        | sqltype::INTEGER
        | sqltype::SMALLINT => {
            let (p, s) = c.digits();
            let r = match c.base {
                sqltype::DECIMAL => Packed::new(p, s).and_then(|k| k.decode(b)),
                sqltype::NUMERIC => Zoned::new(p, s).and_then(|k| k.decode(b)),
                sqltype::BIGINT => Integer::new(8, true).and_then(|k| k.decode(b)),
                sqltype::INTEGER => Integer::new(4, true).and_then(|k| k.decode(b)),
                sqltype::SMALLINT => Integer::new(2, true).and_then(|k| k.decode(b)),
                _ => if b.len() == 4 {
                    Float::SINGLE
                } else {
                    Float::DOUBLE
                }
                .decode(b),
            };
            r.map_or(Value::Null, Value::Num)
        }
        sqltype::VARBINARY => {
            Value::Bin(crate::reply::slice(b, 2, usize::from(crate::reply::be16(b, 0))).to_vec())
        }
        sqltype::BINARY => Value::Bin(b.to_vec()),
        sqltype::BLOB_LOCATOR | sqltype::CLOB_LOCATOR | sqltype::DBCLOB_LOCATOR => {
            Value::int(i64::from(crate::reply::be32(b, 0)))
        }
        sqltype::BLOB | sqltype::CLOB | sqltype::DBCLOB => {
            let n = crate::reply::be32(b, 0) as usize * c.lob_unit();
            lob_value(crate::reply::slice(b, 4, n), c)
        }
        _ => Value::Str(text::decode(u32::from(c.ccsid), b)),
    }
}

/// A LOB value's bytes as a column of type `c` holds them: a `BLOB`'s
/// as they are, text in the column's CCSID.
pub fn lob_bytes(v: &Value, c: &ColType) -> Vec<u8> {
    match (c.base, v) {
        (sqltype::BLOB | sqltype::BLOB_LOCATOR, v) => bytes_of(v),
        (_, Value::Bin(b)) => b.clone(),
        (_, v) => text::encode(u32::from(c.ccsid), &v.as_text()),
    }
}

/// The value of a LOB's bytes (the inverse of [`lob_bytes`]).
pub fn lob_value(b: &[u8], c: &ColType) -> Value {
    match c.base {
        sqltype::BLOB | sqltype::BLOB_LOCATOR => Value::Bin(b.to_vec()),
        _ => Value::Str(text::decode(u32::from(c.ccsid), b)),
    }
}

/// A binary value's bytes; text as its EBCDIC bytes.
fn bytes_of(v: &Value) -> Vec<u8> {
    match v {
        Value::Bin(b) => b.clone(),
        Value::Null => Vec::new(),
        other => text::ebcdic(&other.as_text()),
    }
}

#[allow(clippy::many_single_char_names)]
fn mdy(t: &str) -> Option<db::record::datetime::Date> {
    let p: Vec<&str> = t.split(['/', '-', '.']).collect();
    if p.len() != 3 {
        return None;
    }
    let (m, d, y) = (
        p[0].parse::<u8>().ok()?,
        p[1].parse::<u8>().ok()?,
        p[2].parse::<u16>().ok()?,
    );
    let year = if y < 40 {
        2000 + y
    } else if y < 100 {
        1900 + y
    } else {
        y
    };
    Some(db::record::datetime::Date {
        year,
        month: m,
        day: d,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::many_single_char_names)]
    fn round_trips() {
        let c = ColType::varchar("N", 20, true);
        assert_eq!(c.len, 22);
        let b = encode(&Value::Str("ROW 1".into()), &c);
        assert_eq!(b.len(), 22);
        assert_eq!(decode(&b, &c), Value::Str("ROW 1".into()));
        let i = ColType::integer("I", false);
        assert_eq!(encode(&Value::int(9), &i), vec![0, 0, 0, 9]);
        let d = ColType::from_describe(485, 9 * 256 + 2, "AMT");
        assert_eq!((d.len, d.scale, d.precision), (5, 2, 9));
        let v = Value::Num(Decimal::parse("1000.01").unwrap());
        assert_eq!(decode(&encode(&v, &d), &d), v);
        let vb = ColType::from_describe(909, 8, "TOKEN");
        assert_eq!(vb.len, 10);
        let b = encode(&Value::Bin(vec![1, 2, 3]), &vb);
        assert_eq!(b, vec![0, 3, 1, 2, 3, 0, 0, 0, 0, 0]);
        assert_eq!(decode(&b, &vb), Value::Bin(vec![1, 2, 3]));
    }
}
