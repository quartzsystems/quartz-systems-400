// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The functions against the fixture agent on the loopback: v1 gets,
//! get-next and sets with a community, the v3 functions through a
//! control block as the system's users, `GetBulk` into a response PDU,
//! contexts, every argument check, and the refused DPI interface.

#![allow(clippy::too_many_lines, clippy::many_single_char_names)]

mod common;

use common::{Fixture, Known, T, agent, e};
use snmpmgr::Allowed;
use snmpmgr::api::{dpi, v1, v3};
use snmpmgr::consts::*;

const SYS_DESCR: &str = "1.3.6.1.2.1.1.1.0";
const SYS_OBJECT_ID: &str = "1.3.6.1.2.1.1.2.0";
const SYS_UPTIME: &str = "1.3.6.1.2.1.1.3.0";
const SYS_CONTACT: &str = "1.3.6.1.2.1.1.4.0";
const SYS_LOCATION: &str = "1.3.6.1.2.1.1.6.0";
const SYS_SERVICES: &str = "1.3.6.1.2.1.1.7.0";

fn host(t: &mut T, a: std::net::SocketAddr) -> u128 {
    t.s(&a.to_string())
}

#[test]
fn v1_get_returns_every_type_into_the_callers_storage() {
    Fixture::new().set();
    let (_agent, a) = agent();
    let mut t = T::new();
    let h = host(&mut t, a);
    let c = t.bytes(b"public");
    let (p, b) = t.pdu(
        pdu::GET,
        0,
        0,
        &[
            (SYS_DESCR, 0, None),
            (SYS_OBJECT_ID, 0, None),
            (SYS_UPTIME, 0, None),
            (SYS_CONTACT, 0, None),
            (SYS_SERVICES, 0, None),
        ],
        256,
    );
    assert_eq!(v1::get(t.j(), p, h, 5, c, 6), 0);
    assert_eq!((t.int(p, 4), t.int(p, 8)), (0, 0));
    let (k, len, v) = t.got(b[0], 256);
    assert_eq!(k, asn::OCTET_STRING);
    assert!(len > 0 && v.len() == usize::try_from(len).unwrap());
    let (k, _, v) = t.got(b[1], 256);
    assert_eq!(k, asn::OBJECT_IDENTIFIER);
    assert!(e(&v).starts_with("1.3.6.1.4.1."), "{}", e(&v));
    let (k, len, _) = t.got(b[2], 256);
    assert_eq!((k, len), (asn::TIME_TICKS, 4));
    let (k, _, v) = t.got(b[3], 256);
    assert_eq!(
        (k, v.as_slice()),
        (asn::OCTET_STRING, b"Operations".as_slice())
    );
    // A string that fits is followed by a NUL.
    assert_eq!(t.view(b[3].val, 11)[10], 0);
    let (k, len, v) = t.got(b[4], 256);
    assert_eq!((k, len), (asn::INTEGER, 4));
    assert!(i32::from_be_bytes(v.try_into().unwrap()) > 0);
}

#[test]
fn v1_getnext_names_the_object_found_and_reports_errors_in_the_pdu() {
    Fixture::new().set();
    let (_agent, a) = agent();
    let mut t = T::new();
    let h = host(&mut t, a);
    let c = t.bytes(b"public");
    let (p, b) = t.pdu(pdu::GETNEXT, 0, 0, &[(".1.3.6.1.2.1.1", 0, None)], 512);
    assert_eq!(v1::get_next(t.j(), p, h, 5, c, 6), 0);
    assert_eq!(t.oid(b[0]), SYS_DESCR);
    // Past the end: v1's noSuchName in the PDU, the call itself fine.
    let (p, _) = t.pdu(pdu::GETNEXT, 0, 0, &[("1.3.6.1.9", 0, None)], 64);
    assert_eq!(v1::get_next(t.j(), p, h, 5, c, 6), 0);
    assert_eq!((t.int(p, 4), t.int(p, 8)), (2, 1));
}

#[test]
fn v1_set_writes_with_a_write_community_only() {
    Fixture::new().set();
    let (agent, a) = agent();
    let mut t = T::new();
    let h = host(&mut t, a);
    let private = t.bytes(b"private");
    let public = t.bytes(b"public");
    let v = b"Rack 7".to_vec();
    let (p, _) = t.pdu(
        pdu::SET,
        0,
        0,
        &[(SYS_LOCATION, asn::OCTET_STRING, Some(v.clone()))],
        0,
    );
    assert_eq!(v1::set(t.j(), p, h, 5, private, 7), 0);
    assert_eq!(t.int(p, 4), 0);
    let kept = agent.kept.0.lock().unwrap().clone();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].1, "Rack 7");
    let (p, b) = t.pdu(pdu::GET, 0, 0, &[(SYS_LOCATION, 0, None)], 64);
    assert_eq!(v1::get(t.j(), p, h, 5, public, 6), 0);
    assert_eq!(t.got(b[0], 64).2, v);
    // Read-only through public: v1 answers noSuchName.
    let (p, _) = t.pdu(
        pdu::SET,
        0,
        0,
        &[(SYS_LOCATION, asn::OCTET_STRING, Some(v))],
        0,
    );
    assert_eq!(v1::set(t.j(), p, h, 5, public, 6), 0);
    assert_eq!((t.int(p, 4), t.int(p, 8)), (2, 1));
    // An integer set on a string object: badValue.
    let (p, _) = t.pdu(
        pdu::SET,
        0,
        0,
        &[(
            SYS_LOCATION,
            asn::INTEGER,
            Some(7i32.to_be_bytes().to_vec()),
        )],
        0,
    );
    assert_eq!(v1::set(t.j(), p, h, 5, private, 7), 0);
    assert_eq!(t.int(p, 4), 3);
}

#[test]
fn values_longer_than_val_len_are_cut_with_the_warning() {
    Fixture::new().set();
    let (_agent, a) = agent();
    let mut t = T::new();
    let h = host(&mut t, a);
    let c = t.bytes(b"public");
    let (p, b) = t.pdu(pdu::GET, 0, 0, &[(SYS_CONTACT, 0, None)], 4);
    assert_eq!(
        v1::get(t.j(), p, h, 5, c, 6),
        i64::from(API_RC_VAL_LEN_LESS_THAN_RETURNED_VAL_LEN)
    );
    let (k, len, v) = t.got(b[0], 4);
    assert_eq!(
        (k, len, v.as_slice()),
        (asn::OCTET_STRING, 10, b"Oper".as_slice())
    );
}

#[test]
fn arguments_are_checked() {
    Fixture::new().set();
    let mut t = T::new();
    let h = t.s("127.0.0.1:1");
    let c = t.bytes(b"public");
    let (p, _) = t.pdu(pdu::GET, 0, 0, &[(SYS_DESCR, 0, None)], 8);
    assert_eq!(
        v1::get(t.j(), 0, h, 5, c, 6),
        i64::from(API_RC_INVALID_PDU_POINTER)
    );
    assert_eq!(
        v1::get(t.j(), p, 0, 5, c, 6),
        i64::from(API_RC_INVALID_HOST_POINTER)
    );
    assert_eq!(
        v1::get(t.j(), p, h, 0, c, 6),
        i64::from(API_RC_INVALID_TIMEOUT_PARM)
    );
    assert_eq!(
        v1::get(t.j(), p, h, 101, c, 6),
        i64::from(API_RC_INVALID_TIMEOUT_PARM)
    );
    assert_eq!(
        v1::get(t.j(), p, h, 5, 0, 6),
        i64::from(API_RC_INVALID_COMMUNITY_POINTER)
    );
    assert_eq!(
        v1::get(t.j(), p, h, 5, c, 0),
        i64::from(API_RC_INVALID_COMMUNITY_NAME_LENGTH)
    );
    assert_eq!(
        v1::get(t.j(), p, h, 5, c, 256),
        i64::from(API_RC_INVALID_COMMUNITY_NAME_LENGTH)
    );
    let bad = t.s("300.1.1.1");
    assert_eq!(
        v1::get(t.j(), p, bad, 5, c, 6),
        i64::from(API_RC_INVALID_IP_ADDRESS)
    );
    let unknown = t.s("no-such-host.invalid");
    assert_eq!(
        v1::get(t.j(), p, unknown, 5, c, 6),
        i64::from(API_RC_UNKNOWN_HOST)
    );
    // The type must be the function's, the OIDs OIDs.
    assert_eq!(
        v1::get_next(t.j(), p, h, 5, c, 6),
        i64::from(API_RC_INVALID_PDU_TYPE)
    );
    let (q, _) = t.pdu(pdu::GET, 0, 0, &[("1.3.x", 0, None)], 8);
    assert_eq!(v1::get(t.j(), q, h, 5, c, 6), i64::from(API_RC_INVALID_OID));
    let (q, _) = t.pdu(
        pdu::SET,
        0,
        0,
        &[(SYS_LOCATION, asn::INTEGER, Some(vec![1, 2]))],
        0,
    );
    assert_eq!(
        v1::set(t.j(), q, h, 5, c, 6),
        i64::from(API_RC_INVALID_VALUE_REP)
    );
    let (q, _) = t.pdu(pdu::SET, 0, 0, &[(SYS_LOCATION, 0x99, Some(vec![1]))], 0);
    assert_eq!(
        v1::set(t.j(), q, h, 5, c, 6),
        i64::from(API_RC_INVALID_VALUE)
    );
}

#[test]
fn a_wrong_community_times_out() {
    Fixture::new().set();
    let (_agent, a) = agent();
    let mut t = T::new();
    let h = host(&mut t, a);
    let c = t.bytes(b"nobody");
    let (p, _) = t.pdu(pdu::GET, 0, 0, &[(SYS_DESCR, 0, None)], 8);
    assert_eq!(v1::get(t.j(), p, h, 1, c, 6), i64::from(API_RC_TIMEOUT));
}

#[test]
fn the_attributes_decide_the_versions() {
    let mut f = Fixture::new();
    f.allowed = Allowed {
        v1: false,
        v3: true,
    };
    f.set();
    let mut t = T::new();
    let h = t.s("127.0.0.1:1");
    let c = t.bytes(b"public");
    let (p, _) = t.pdu(pdu::GET, 0, 0, &[(SYS_DESCR, 0, None)], 8);
    assert_eq!(
        v1::get(t.j(), p, h, 5, c, 6),
        i64::from(API_RC_SNMPV1_NOT_ALLOWED)
    );
    let mut f = Fixture::new();
    f.allowed = Allowed {
        v1: true,
        v3: false,
    };
    f.set();
    let cb = t.buf(16);
    assert_eq!(
        v3::discover(t.j(), h, 5, cb),
        i64::from(API_RC_SNMPV3_NOT_ALLOWED)
    );
}

/// Discovers the agent; the program's control block pointer.
fn discover(t: &mut T, h: u128) -> u128 {
    let cb = t.buf(16);
    assert_eq!(v3::discover(t.j(), h, 5, cb), 0);
    assert_ne!(t.ptr(cb, 0), 0);
    cb
}

#[test]
fn v3_requests_go_as_the_systems_users() {
    Fixture::new().set();
    let (agent, a) = agent();
    let mut t = T::new();
    let h = host(&mut t, a);
    let cb = discover(&mut t, h);
    for user in ["reader", "nopriv", "writer"] {
        let u = t.s(user);
        let (p, b) = t.pdu(pdu::GET, 0, 0, &[(SYS_CONTACT, 0, None)], 64);
        assert_eq!(v3::get(t.j(), p, h, 5, u, cb), 0, "{user}");
        assert_eq!(t.got(b[0], 64).2, b"Operations", "{user}");
    }
    let u = t.s("reader");
    let (p, b) = t.pdu(pdu::GETNEXT, 0, 0, &[(SYS_UPTIME, 0, None)], 64);
    assert_eq!(v3::get_next(t.j(), p, h, 5, u, cb), 0);
    assert_eq!(t.oid(b[0]), SYS_CONTACT);
    // v3 answers an exception in the binding, not an error status.
    let (p, b) = t.pdu(pdu::GET, 0, 0, &[("1.3.6.1.2.1.1.99.0", 0, None)], 64);
    assert_eq!(v3::get(t.j(), p, h, 5, u, cb), 0);
    assert_eq!(t.int(p, 4), 0);
    assert_eq!(t.got(b[0], 64).0, asn::NO_SUCH_OBJECT);
    // The writer may set the system group, the reader may not.
    let w = t.s("writer");
    let (p, _) = t.pdu(
        pdu::SET,
        0,
        0,
        &[(
            SYS_CONTACT,
            asn::OCTET_STRING,
            Some(b"Night shift".to_vec()),
        )],
        0,
    );
    assert_eq!(v3::set(t.j(), p, h, 5, w, cb), 0);
    assert_eq!(t.int(p, 4), 0);
    assert_eq!(agent.kept.0.lock().unwrap()[0].1, "Night shift");
    assert_eq!(v3::set(t.j(), p, h, 5, u, cb), 0);
    assert_eq!(t.int(p, 4), 16, "authorizationError");
}

#[test]
fn v3_refuses_users_and_blocks_it_cannot_use() {
    Fixture::new().set();
    let (_agent, a) = agent();
    let mut t = T::new();
    let h = host(&mut t, a);
    let cb = discover(&mut t, h);
    let (p, _) = t.pdu(pdu::GET, 0, 0, &[(SYS_DESCR, 0, None)], 64);
    let nobody = t.s("nobody");
    let local = t.s("local");
    let reader = t.s("reader");
    assert_eq!(
        v3::get(t.j(), p, h, 5, nobody, cb),
        i64::from(API_RC_UNKNOWN_USM_USER)
    );
    assert_eq!(
        v3::get(t.j(), p, h, 5, local, cb),
        i64::from(API_RC_LOCALIZED_USM_USER)
    );
    assert_eq!(
        v3::get(t.j(), p, h, 5, 0, cb),
        i64::from(API_RC_INVALID_USM_USER_POINTER)
    );
    assert_eq!(
        v3::get(t.j(), p, h, 5, reader, 0),
        i64::from(API_RC_INVALID_AUTH_CB_POINTER)
    );
    let junk = t.buf(16);
    assert_eq!(
        v3::get(t.j(), p, h, 5, reader, junk),
        i64::from(API_RC_INVALID_AUTH_CB)
    );
    // A block is for the host it was made for.
    let other = t.s("127.0.0.1:9");
    assert_eq!(
        v3::get(t.j(), p, other, 5, reader, cb),
        i64::from(API_RC_INVALID_AUTH_CB)
    );
    // A user the agent does not know is dropped by it: a time-out.
    let mut f = Fixture::new();
    f.users.insert(
        "stranger".into(),
        Known::Passwords(Some((snmp::usm::AuthProtocol::Sha1, "strangerpw")), None),
    );
    f.set();
    let s = t.s("stranger");
    assert_eq!(v3::get(t.j(), p, h, 1, s, cb), i64::from(API_RC_TIMEOUT));
    // Freed: the pointer is null and the block gone.
    let keep = t.ptr(cb, 0);
    assert_eq!(v3::free_auth_cb(t.j(), cb), 0);
    assert_eq!(t.ptr(cb, 0), 0);
    t.put_ptr(cb, 0, keep);
    assert_eq!(
        v3::get(t.j(), p, h, 5, reader, cb),
        i64::from(API_RC_INVALID_AUTH_CB)
    );
    assert_eq!(
        v3::free_auth_cb(t.j(), cb),
        i64::from(API_RC_INVALID_AUTH_CB)
    );
}

#[test]
fn v3_contexts_are_the_agents() {
    Fixture::new().set();
    let (_agent, a) = agent();
    let mut t = T::new();
    let h = host(&mut t, a);
    let cb = discover(&mut t, h);
    let u = t.s("reader");
    let ctx = t.s("other");
    assert_eq!(
        v3::set_context(t.j(), 0, cb),
        i64::from(API_RC_INVALID_CONTEXT_POINTER)
    );
    let long = t.s(&"x".repeat(33));
    assert_eq!(
        v3::set_context(t.j(), long, cb),
        i64::from(API_RC_INVALID_CONTEXT)
    );
    assert_eq!(v3::set_context(t.j(), ctx, cb), 0);
    let (p, _) = t.pdu(pdu::GET, 0, 0, &[(SYS_DESCR, 0, None)], 64);
    assert_eq!(
        v3::get(t.j(), p, h, 5, u, cb),
        i64::from(API_RC_UNKNOWN_CONTEXT)
    );
    let dflt = t.s("");
    assert_eq!(v3::set_context(t.j(), dflt, cb), 0);
    assert_eq!(v3::get(t.j(), p, h, 5, u, cb), 0);
}

#[test]
fn v3_getbulk_fills_the_response_pdu() {
    Fixture::new().set();
    let (_agent, a) = agent();
    let mut t = T::new();
    let h = host(&mut t, a);
    let cb = discover(&mut t, h);
    let u = t.s("reader");
    // One non-repeater, then three repetitions of one: four answers.
    let (req, _) = t.pdu(
        pdu::GETBULK,
        1,
        3,
        &[("1.3.6.1.2.1.1.1", 0, None), ("1.3.6.1.2.1.1", 0, None)],
        0,
    );
    let empty: Vec<(&str, u8, Option<Vec<u8>>)> = vec![("", 0, None); 5];
    let (resp, rb) = t.pdu(0, 0, 0, &empty, 256);
    assert_eq!(v3::get_bulk(t.j(), req, h, 5, u, cb, resp), 0);
    assert_eq!(t.view(resp, 1)[0], pdu::RESPONSE);
    assert_eq!(t.oid(rb[0]), SYS_DESCR);
    assert_eq!(t.oid(rb[1]), SYS_DESCR);
    assert_eq!(t.oid(rb[2]), SYS_OBJECT_ID);
    assert_eq!(t.oid(rb[3]), SYS_UPTIME);
    assert_eq!(t.got(rb[3], 256).0, asn::TIME_TICKS);
    // The fifth was not needed: cleared.
    assert_eq!(t.oid(rb[4]), "");
    assert_eq!(t.got(rb[4], 256).0, asn::UNKNOWN);
    // Too few response bindings; no response PDU; counts not a request.
    let (small, _) = t.pdu(0, 0, 0, &empty[..2], 256);
    assert_eq!(
        v3::get_bulk(t.j(), req, h, 5, u, cb, small),
        i64::from(API_RC_OUT_OF_VARBINDS)
    );
    assert_eq!(
        v3::get_bulk(t.j(), req, h, 5, u, cb, 0),
        i64::from(API_RC_INVALID_RESPONSE_PDU_PTR)
    );
    let (bad, _) = t.pdu(pdu::GETBULK, 0, 0, &[(SYS_DESCR, 0, None)], 0);
    assert_eq!(
        v3::get_bulk(t.j(), bad, h, 5, u, cb, resp),
        i64::from(API_RC_INVALID_GETBULK_REQUEST)
    );
    let (wrong, _) = t.pdu(pdu::GET, 0, 1, &[(SYS_DESCR, 0, None)], 0);
    assert_eq!(
        v3::get_bulk(t.j(), wrong, h, 5, u, cb, resp),
        i64::from(API_RC_INVALID_PDU_TYPE)
    );
}

#[test]
fn dpi_is_refused() {
    let mut t = T::new();
    assert_eq!(dpi::int(t.j()), i64::from(SNMPSA_RC_NOAGENT));
    assert_eq!(dpi::pointer(t.j()), snmpmgr::mem::raw(mi::FatPtr::null()));
    assert_eq!(dpi::void(t.j()), 0);
}
