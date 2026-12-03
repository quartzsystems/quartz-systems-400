// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Entry points for the fuzz targets `snmpber`, `snmpmsg`, `snmpusm`
//! and `snmptext` (tools/fuzz). Each takes any bytes and must return
//! without a panic or a hang. What parses is written again, read again
//! and compared; a difference is a bug and panics.

use std::sync::OnceLock;

use crate::ber::smi::{read_value, write_value};
use crate::ber::{Reader, Writer, tag};
use crate::engine::EngineId;
use crate::msg::Message;
use crate::oid::Oid;
use crate::usm::{
    AuthProtocol, EngineState, InError, PrivProtocol, Role, Salt, TimeCache, UsmUser,
    process_incoming,
};
use crate::vacm::ibm::ObjectSel;

/// A v2c `get sysDescr.0` with the community `public`.
pub const V2C_GET: &[u8] = &[
    0x30, 0x26, 0x02, 0x01, 0x01, 0x04, 0x06, b'p', b'u', b'b', b'l', b'i', b'c', 0xa0, 0x19, 0x02,
    0x01, 0x01, 0x02, 0x01, 0x00, 0x02, 0x01, 0x00, 0x30, 0x0e, 0x30, 0x0c, 0x06, 0x08, 0x2b, 0x06,
    0x01, 0x02, 0x01, 0x01, 0x01, 0x00, 0x05, 0x00,
];

/// A v3 discovery request (RFC 3414 §4).
pub const V3_DISCOVERY: &[u8] = &[
    0x30, 0x3e, 0x02, 0x01, 0x03, 0x30, 0x11, 0x02, 0x04, 0x12, 0x34, 0x56, 0x78, 0x02, 0x03, 0x00,
    0xff, 0xe3, 0x04, 0x01, 0x04, 0x02, 0x01, 0x03, 0x04, 0x10, 0x30, 0x0e, 0x04, 0x00, 0x02, 0x01,
    0x00, 0x02, 0x01, 0x00, 0x04, 0x00, 0x04, 0x00, 0x04, 0x00, 0x30, 0x14, 0x04, 0x00, 0x04, 0x00,
    0xa0, 0x0e, 0x02, 0x04, 0x01, 0x02, 0x03, 0x04, 0x02, 0x01, 0x00, 0x02, 0x01, 0x00, 0x30, 0x00,
];

/// Seeds for `snmpmsg` and `snmpber`.
pub const MSG_SEEDS: &[&[u8]] = &[V2C_GET, V3_DISCOVERY];

/// Seeds for `snmptext`.
pub const TEXT_SEEDS: &[&[u8]] = &[b"1.3.6.1.2.1.1.1.0", b"*HOSTSFW", b"0x80007ed904515334"];

/// Walks every element of `r`, into constructed ones, reading the SMI
/// values among them and checking that each writes back to itself.
fn walk(r: &mut Reader<'_>) {
    while !r.is_empty() {
        let Some(t) = r.peek_tag() else { return };
        if t & tag::CONSTRUCTED != 0 {
            match r.sequence(t) {
                Ok(mut inner) => walk(&mut inner),
                Err(_) => return,
            }
            continue;
        }
        let mut probe = r.clone();
        if let Ok(v) = read_value(&mut probe) {
            let mut w = Writer::new();
            write_value(&mut w, &v);
            let b = w.into_bytes();
            let mut again = Reader::new(&b);
            assert_eq!(read_value(&mut again).as_ref(), Ok(&v), "value round trip");
            *r = probe;
        } else if r.element().is_err() {
            return;
        }
    }
}

/// BER: elements, nesting and every SMI value.
pub fn ber(data: &[u8]) {
    walk(&mut Reader::new(data));
}

/// Messages of every version: what decodes encodes to a message that
/// decodes the same.
pub fn msg(data: &[u8]) {
    if let Ok(m) = Message::decode(data) {
        let b = m.encode();
        assert_eq!(Message::decode(&b).as_ref(), Ok(&m), "message round trip");
    }
}

fn engine() -> &'static EngineState {
    static E: OnceLock<EngineState> = OnceLock::new();
    E.get_or_init(|| EngineState {
        id: EngineId::qs400("FUZZ").as_bytes().to_vec(),
        boots: 1,
        time: 100,
    })
}

/// The fixed user: localized keys given directly (no megabyte of
/// hashing a run).
fn fuzz_user() -> UsmUser {
    static U: OnceLock<UsmUser> = OnceLock::new();
    U.get_or_init(|| {
        UsmUser::from_localized(
            b"fuzz",
            Some((AuthProtocol::Sha1, vec![0x11; 20])),
            Some((PrivProtocol::Aes128, vec![0x22; 20])),
        )
        .expect("valid keys")
    })
    .clone()
}

/// USM's inbound processing as an agent and as a manager with one user;
/// a refusal's Report must build and read back.
pub fn usm(data: &[u8]) {
    let lookup = |_: &[u8], n: &[u8]| match n {
        b"fuzz" => Some(fuzz_user()),
        b"" => Some(UsmUser::no_auth(n)),
        _ => None,
    };
    let local = engine();
    match process_incoming(data, local, &lookup, Role::Authoritative) {
        Err(InError::Usm(f)) => {
            if let Some(r) = f.report(1, local, 65_507, &mut Salt::starting(1, 1)) {
                assert!(Message::decode(&r).is_ok(), "report decodes");
            }
        }
        Ok(inc) => {
            let r = inc.respond(
                inc.scoped.pdu.clone(),
                local,
                65_507,
                &mut Salt::starting(1, 1),
            );
            assert!(r.is_ok(), "response secures");
        }
        Err(InError::Msg(_)) => {}
    }
    let mut cache = TimeCache::new();
    let _ = process_incoming(
        data,
        &EngineState::default(),
        &lookup,
        Role::NonAuthoritative(&mut cache),
    );
}

/// Text: dotted OIDs, `ADDVACSNMP OBJID` values and `SNMPENGID` hex.
pub fn text(data: &[u8]) {
    let s = String::from_utf8_lossy(data);
    if let Ok(o) = s.parse::<Oid>() {
        assert_eq!(
            o.to_string().parse::<Oid>().as_ref(),
            Ok(&o),
            "OID round trip"
        );
    }
    let _ = s.parse::<ObjectSel>();
    if let Ok(id) = EngineId::parse_hex(&s) {
        assert_eq!(
            EngineId::parse_hex(&id.to_string()).as_ref(),
            Ok(&id),
            "engine ID round trip"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::msg::ScopedPdu;
    use crate::pdu::{Pdu, PduType};
    use crate::usm::{Outgoing, SecurityLevel, secure};

    #[test]
    fn seeds_run() {
        ber(&[0x30, 0x06, 0x02, 0x01, 0x05, 0x46, 0x01, 0x01]);
        ber(&[0x30, 0x80]);
        msg(&[
            0x30, 0x0b, 0x02, 0x01, 0x01, 0x04, 0x00, 0xa0, 0x04, 0x02, 0x01, 0x01, 0x30,
        ]);
        text(b"1.3.6.1.2.1");
        text(b"*HOSTSFW");
        text(b"80:00:7e:d9:04:51");
        let scoped = ScopedPdu {
            context_engine_id: engine().id.clone(),
            context_name: Vec::new(),
            pdu: Pdu::new(PduType::Get, 1, Vec::new()),
        };
        let raw = secure(
            &Outgoing {
                msg_id: 1,
                max_size: 1500,
                level: SecurityLevel::AuthPriv,
                user: &fuzz_user(),
                engine: engine(),
                scoped: &scoped,
            },
            &mut Salt::starting(1, 1),
        )
        .unwrap();
        usm(&raw);
        msg(&raw);
        ber(&raw);
    }
}
