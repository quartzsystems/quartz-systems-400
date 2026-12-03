// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

use super::*;
use crate::pdu::{Pdu, PduType, TrapV1};
use crate::value::VarBind;

fn sys_descr() -> VarBind {
    VarBind::null("1.3.6.1.2.1.1.1.0".parse().unwrap())
}

#[test]
fn v2c_get_matches_the_wire() {
    let m = Message::Community(CommunityMessage {
        version: Version::V2c,
        community: b"public".to_vec(),
        pdu: Pdu::new(PduType::Get, 1, vec![sys_descr()]).into(),
    });
    let b = m.encode();
    let mut want = vec![0x30, 0x26, 2, 1, 1, 4, 6];
    want.extend_from_slice(b"public");
    want.extend_from_slice(&[
        0xa0, 0x19, 2, 1, 1, 2, 1, 0, 2, 1, 0, 0x30, 0x0e, 0x30, 0x0c, 6, 8, 0x2b, 6, 1, 2, 1, 1,
        1, 0, 5, 0,
    ]);
    assert_eq!(b, want);
    assert_eq!(Message::decode(&b).unwrap(), m);
}

#[test]
fn pdus_must_fit_the_version() {
    let bulk = CommunityMessage {
        version: Version::V1,
        community: b"c".to_vec(),
        pdu: Pdu::get_bulk(1, 0, 10, vec![sys_descr()]).into(),
    };
    assert_eq!(Message::decode(&bulk.encode()), Err(MsgError::NotInVersion));
    let trap = CommunityMessage {
        version: Version::V2c,
        community: b"c".to_vec(),
        pdu: TrapV1 {
            enterprise: "1.3.6.1.4.1.32473".parse().unwrap(),
            agent_addr: [127, 0, 0, 1],
            generic: 0,
            specific: 0,
            time_stamp: 0,
            varbinds: vec![],
        }
        .into(),
    };
    assert_eq!(Message::decode(&trap.encode()), Err(MsgError::NotInVersion));
    let c64 = CommunityMessage {
        version: Version::V1,
        community: b"c".to_vec(),
        pdu: Pdu::response(
            1,
            crate::pdu::ErrorStatus::NoError,
            0,
            vec![VarBind::new(
                "1.3.6.1.2.1.31.1.1.1.6.1".parse().unwrap(),
                crate::value::Value::Counter64(1),
            )],
        )
        .into(),
    };
    assert_eq!(Message::decode(&c64.encode()), Err(MsgError::NotInVersion));
}

#[test]
fn versions() {
    let mut b = CommunityMessage {
        version: Version::V1,
        community: vec![],
        pdu: Pdu::new(PduType::Get, 1, vec![]).into(),
    }
    .encode();
    b[4] = 2;
    assert_eq!(Message::decode(&b), Err(MsgError::BadVersion(2)));
    assert_eq!(MsgError::BadVersion(2).counter(), MpdCounter::InBadVersions);
    assert!(matches!(Message::decode(&[0x30, 1]), Err(MsgError::Ber(_))));
}

/// A discovery request as RFC 3414 §4 describes it: no user, no engine,
/// an empty Get.
const DISCOVERY: [u8; 64] = [
    0x30, 0x3e, 0x02, 0x01, 0x03, 0x30, 0x11, 0x02, 0x04, 0x12, 0x34, 0x56, 0x78, 0x02, 0x03, 0x00,
    0xff, 0xe3, 0x04, 0x01, 0x04, 0x02, 0x01, 0x03, 0x04, 0x10, 0x30, 0x0e, 0x04, 0x00, 0x02, 0x01,
    0x00, 0x02, 0x01, 0x00, 0x04, 0x00, 0x04, 0x00, 0x04, 0x00, 0x30, 0x14, 0x04, 0x00, 0x04, 0x00,
    0xa0, 0x0e, 0x02, 0x04, 0x01, 0x02, 0x03, 0x04, 0x02, 0x01, 0x00, 0x02, 0x01, 0x00, 0x30, 0x00,
];

#[test]
fn v3_discovery_reads_and_writes_back() {
    let (m, off) = V3Message::decode_with_offset(&DISCOVERY).unwrap();
    assert_eq!(m.header.msg_id, 0x1234_5678);
    assert_eq!(m.header.max_size, 65_507);
    assert_eq!(
        m.header.flags,
        MsgFlags {
            auth: false,
            privacy: false,
            reportable: true
        }
    );
    assert_eq!(m.header.security_model, USM_MODEL);
    assert_eq!(off, 26);
    assert_eq!(m.security_parameters.len(), 16);
    let ScopedPduData::Plain(s) = &m.data else {
        panic!()
    };
    assert!(s.context_engine_id.is_empty());
    assert_eq!(s.pdu.request_id, 0x0102_0304);
    assert_eq!(m.encode(), DISCOVERY);
}

#[test]
fn v3_header_rules() {
    let (m, _) = V3Message::decode_with_offset(&DISCOVERY).unwrap();
    let with = |f: &dyn Fn(&mut V3Message)| {
        let mut x = m.clone();
        f(&mut x);
        V3Message::decode(&x.encode())
    };
    assert_eq!(
        with(&|x| x.header.flags = MsgFlags {
            auth: false,
            privacy: true,
            reportable: true
        }),
        Err(MsgError::Invalid("privacy without authentication"))
    );
    assert_eq!(
        with(&|x| x.header.max_size = 483),
        Err(MsgError::Invalid("msgMaxSize below 484"))
    );
    assert_eq!(
        with(&|x| x.header.msg_id = -1),
        Err(MsgError::Invalid("msgID below zero"))
    );
    assert_eq!(
        with(&|x| x.header.security_model = 2),
        Err(MsgError::UnknownSecurityModel(2))
    );
    assert_eq!(
        with(&|x| x.data = ScopedPduData::Encrypted(vec![0; 8])),
        Err(MsgError::Invalid("encrypted data without privFlag"))
    );
    let mut b = DISCOVERY;
    b[20] = 0x07;
    assert_eq!(
        V3Message::decode(&b),
        Err(MsgError::Invalid("plain data with privFlag"))
    );
    b[20] = 0x05;
    assert!(V3Message::decode(&b).unwrap().header.flags.auth);
}
