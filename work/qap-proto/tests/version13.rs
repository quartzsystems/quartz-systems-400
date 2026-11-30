// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Version 13 (draft): `SqlFailure` by the connection's version.

use ipc::encode;
use qap_proto::VERSION;
use qap_proto::ops::sql::{SqlFailure, SqlPosition};
use qap_proto::ops::sqlfail::POSITION_SINCE;

fn failure() -> SqlFailure {
    SqlFailure {
        sqlstate: "42601".into(),
        sqlcode: -104,
        row: None,
        position: Some(SqlPosition { line: 3, column: 7 }),
    }
}

#[test]
fn version_12_gets_version_4s_three_fields() {
    const { assert!(VERSION >= 13) };
    assert_eq!(POSITION_SINCE, 13);
    let f = failure();
    let old = f.encode_for(12);
    // sqlstate, sqlcode, row: nothing after.
    let mut three = encode(&"42601".to_string());
    three.extend(encode(&-104i32));
    three.extend(encode(&None::<u32>));
    assert_eq!(old, three);
    assert_eq!(f.encode_for(4), three);
    let back = SqlFailure::decode_for(&old, 12).unwrap();
    assert_eq!(back.position, None);
    assert_eq!((back.sqlstate.as_str(), back.sqlcode), ("42601", -104));
    // A version 13 body is not version 12's form, nor the reverse.
    assert!(SqlFailure::decode_for(&f.encode_for(13), 12).is_err());
    assert!(SqlFailure::decode_for(&old, 13).is_err());
}

#[test]
fn version_13_gets_the_position() {
    let f = failure();
    let b = f.encode_for(13);
    let mut want = f.encode_for(12);
    want.extend(encode(&Some(SqlPosition { line: 3, column: 7 })));
    assert_eq!(b, want);
    assert_eq!(SqlFailure::decode_for(&b, 13).unwrap(), f);
    assert_eq!(SqlFailure::decode_for(&b, VERSION).unwrap(), f);
    let none = SqlFailure {
        row: Some(2),
        position: None,
        ..f
    };
    assert_eq!(
        SqlFailure::decode_for(&none.encode_for(13), 13).unwrap(),
        none
    );
}
