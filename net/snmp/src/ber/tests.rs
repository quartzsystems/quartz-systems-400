// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

use super::smi::{read_value, read_varbinds, write_value, write_varbinds};
use super::*;
use crate::oid::Oid;
use crate::value::{Value, VarBind};

fn enc(v: &Value) -> Vec<u8> {
    let mut w = Writer::new();
    write_value(&mut w, v);
    w.into_bytes()
}

fn dec(b: &[u8]) -> Result<Value, BerError> {
    let mut r = Reader::new(b);
    let v = read_value(&mut r)?;
    r.finish()?;
    Ok(v)
}

#[test]
fn integers_are_minimal() {
    for (v, b) in [
        (0, &[2, 1, 0][..]),
        (127, &[2, 1, 0x7f]),
        (128, &[2, 2, 0, 0x80]),
        (-1, &[2, 1, 0xff]),
        (-128, &[2, 1, 0x80]),
        (-129, &[2, 2, 0xff, 0x7f]),
        (i32::MAX, &[2, 4, 0x7f, 0xff, 0xff, 0xff]),
        (i32::MIN, &[2, 4, 0x80, 0, 0, 0]),
    ] {
        assert_eq!(enc(&Value::Integer(v)), b, "{v}");
        assert_eq!(dec(b), Ok(Value::Integer(v)));
    }
    assert_eq!(dec(&[2, 2, 0, 1]), Err(BerError::NonMinimal));
    assert_eq!(dec(&[2, 2, 0xff, 0x80]), Err(BerError::NonMinimal));
    assert_eq!(dec(&[2, 0]), Err(BerError::NonMinimal));
    assert_eq!(dec(&[2, 5, 1, 0, 0, 0, 0]), Err(BerError::Range));
    assert_eq!(dec(&[2, 5, 0, 0x80, 0, 0, 0]), Err(BerError::Range));
}

#[test]
fn unsigned_types_fit_their_width() {
    let c = Value::Counter32(u32::MAX);
    assert_eq!(enc(&c), [0x41, 5, 0, 0xff, 0xff, 0xff, 0xff]);
    assert_eq!(dec(&enc(&c)), Ok(c));
    assert_eq!(dec(&[0x41, 1, 0xff]), Err(BerError::Range));
    assert_eq!(dec(&[0x42, 5, 1, 0, 0, 0, 0]), Err(BerError::Range));
    let c = Value::Counter64(u64::MAX);
    assert_eq!(enc(&c).len(), 11);
    assert_eq!(dec(&enc(&c)), Ok(c));
    assert_eq!(
        dec(&[0x46, 9, 1, 0, 0, 0, 0, 0, 0, 0, 0]),
        Err(BerError::Range)
    );
    for v in [
        Value::Gauge32(0),
        Value::TimeTicks(123_456),
        Value::Counter64(0x80),
    ] {
        assert_eq!(dec(&enc(&v)), Ok(v));
    }
}

#[test]
fn every_value_round_trips() {
    for v in [
        Value::text("QS/400"),
        Value::OctetString(vec![0; 300]),
        Value::Null,
        Value::ObjectId("1.3.6.1.4.1.32473.400".parse().unwrap()),
        Value::ObjectId("2.999.4294967295".parse().unwrap()),
        Value::ObjectId("0.0".parse().unwrap()),
        Value::IpAddress([10, 0, 0, 1]),
        Value::Opaque(vec![0x9f, 0x78, 4, 0x3f, 0x80, 0, 0]),
        Value::NoSuchObject,
        Value::NoSuchInstance,
        Value::EndOfMibView,
    ] {
        assert_eq!(dec(&enc(&v)), Ok(v.clone()), "{v:?}");
    }
}

#[test]
fn oids_encode_as_x690_says() {
    let o: Oid = "1.3.6.1.2.1.1.1.0".parse().unwrap();
    assert_eq!(enc(&Value::ObjectId(o)), [6, 8, 0x2b, 6, 1, 2, 1, 1, 1, 0]);
    let o: Oid = "1.3.6.1.4.1.32473".parse().unwrap();
    assert_eq!(
        enc(&Value::ObjectId(o)),
        [6, 8, 0x2b, 6, 1, 4, 1, 0x81, 0xfd, 0x59]
    );
    // A leading 0x80 pads a sub-identifier.
    assert_eq!(dec(&[6, 3, 0x2b, 0x80, 1]), Err(BerError::NonMinimal));
    // The last byte continues.
    assert_eq!(dec(&[6, 2, 0x2b, 0x81]), Err(BerError::Oid));
    // Above 2^32-1.
    assert_eq!(
        dec(&[6, 6, 0x2b, 0x90, 0x80, 0x80, 0x80, 0]),
        Err(BerError::Oid)
    );
    assert_eq!(dec(&[6, 0]), Err(BerError::Oid));
    let mut long = vec![6, 0x81, 129, 0x2b];
    long.extend(std::iter::repeat_n(1, 128));
    assert_eq!(dec(&long), Err(BerError::Oid));
}

#[test]
fn lengths() {
    // Long form, minimal when written, any width up to four when read.
    let v = Value::OctetString(vec![7; 200]);
    let b = enc(&v);
    assert_eq!(&b[..3], &[4, 0x81, 200]);
    let mut wide = vec![4, 0x82, 0, 200];
    wide.extend(vec![7; 200]);
    assert_eq!(dec(&wide), Ok(v));
    assert_eq!(dec(&[4, 0x80, 0, 0]), Err(BerError::Indefinite));
    assert_eq!(dec(&[4, 0x85, 0, 0, 0, 0, 1, 0]), Err(BerError::LengthForm));
    assert_eq!(dec(&[4, 5, 1]), Err(BerError::Truncated));
    assert_eq!(
        dec(&[4, 0x84, 0xff, 0xff, 0xff, 0xff]),
        Err(BerError::Truncated)
    );
    assert_eq!(dec(&[0x1f, 1, 0]), Err(BerError::HighTag));
    assert_eq!(dec(&[5, 1, 0]), Err(BerError::Length));
    assert_eq!(dec(&[0x40, 3, 1, 2, 3]), Err(BerError::Length));
    assert_eq!(dec(&[0x47, 0]), Err(BerError::UnknownValue(0x47)));
    assert_eq!(dec(&[5, 0, 0]), Err(BerError::Trailing));
}

#[test]
fn nesting_is_bounded() {
    let mut b = vec![5, 0];
    for _ in 0..=MAX_DEPTH {
        let mut o = vec![0x30, u8::try_from(b.len()).unwrap()];
        o.extend(b);
        b = o;
    }
    let mut r = Reader::new(&b);
    let mut err = None;
    for _ in 0..=MAX_DEPTH {
        match r.sequence(tag::SEQUENCE) {
            Ok(inner) => r = inner,
            Err(e) => {
                err = Some(e);
                break;
            }
        }
    }
    assert_eq!(err, Some(BerError::Depth));
}

#[test]
fn varbinds_round_trip_with_offsets() {
    let vbs = vec![
        VarBind::null("1.3.6.1.2.1.1.5.0".parse().unwrap()),
        VarBind::new("1.3.6.1.2.1.1.3.0".parse().unwrap(), Value::TimeTicks(42)),
    ];
    let mut w = Writer::new();
    w.octets(tag::OCTET_STRING, b"pad");
    write_varbinds(&mut w, &vbs);
    let b = w.into_bytes();
    let mut r = Reader::new(&b);
    let (_, off) = r.expect(tag::OCTET_STRING).unwrap();
    assert_eq!(off, 2);
    assert_eq!(r.offset(), 5);
    assert_eq!(read_varbinds(&mut r).unwrap(), vbs);
    r.finish().unwrap();
}
