// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

use super::ibm::{Community, IbmModel, ObjAccess, ObjectSel, VacmRule, ViewTypes};
use super::*;

fn oid(s: &str) -> Oid {
    s.parse().unwrap()
}

/// RFC 3415 §3.2's tables, by hand.
fn tables() -> Vacm {
    let mut v = Vacm::new();
    v.contexts.insert(b"bridge1".to_vec());
    v.groups
        .insert((SecurityModel::Usm, b"alice".to_vec()), b"ops".to_vec());
    v.groups
        .insert((SecurityModel::V2c, b"public".to_vec()), b"ro".to_vec());
    let entry = |group: &[u8], prefix: &[u8], model, level, m, read: &[u8]| AccessEntry {
        group: group.to_vec(),
        context_prefix: prefix.to_vec(),
        model,
        level,
        context_match: m,
        read_view: read.to_vec(),
        write_view: Vec::new(),
        notify_view: Vec::new(),
    };
    v.access.push(entry(
        b"ops",
        b"",
        SecurityModel::Any,
        SecurityLevel::NoAuthNoPriv,
        ContextMatch::Exact,
        b"small",
    ));
    v.access.push(entry(
        b"ops",
        b"",
        SecurityModel::Usm,
        SecurityLevel::AuthNoPriv,
        ContextMatch::Exact,
        b"big",
    ));
    v.access.push(entry(
        b"ops",
        b"bri",
        SecurityModel::Usm,
        SecurityLevel::NoAuthNoPriv,
        ContextMatch::Prefix,
        b"small",
    ));
    v.access.push(entry(
        b"ro",
        b"",
        SecurityModel::Any,
        SecurityLevel::NoAuthNoPriv,
        ContextMatch::Exact,
        b"nothere",
    ));
    v.views.push(ViewEntry::new(b"big", oid("1.3.6.1"), true));
    v.views
        .push(ViewEntry::new(b"big", oid("1.3.6.1.6.3.15"), false));
    v.views
        .push(ViewEntry::new(b"small", oid("1.3.6.1.2.1.1"), true));
    v
}

#[test]
fn access_entry_preferences() {
    let v = tables();
    let ask = |level, ctx: &[u8], o: &str| {
        v.is_access_allowed(
            SecurityModel::Usm,
            b"alice",
            level,
            ViewType::Read,
            ctx,
            &oid(o),
        )
    };
    // authNoPriv picks the USM entry with the big view.
    assert_eq!(
        ask(SecurityLevel::AuthPriv, b"", "1.3.6.1.2.1.2.1.0"),
        Ok(())
    );
    // Its excluded subtree is longer, so it wins.
    assert_eq!(
        ask(SecurityLevel::AuthNoPriv, b"", "1.3.6.1.6.3.15.1.1.1.0"),
        Err(AccessError::NotInView)
    );
    // noAuthNoPriv gets the "any" entry and the small view.
    assert_eq!(
        ask(SecurityLevel::NoAuthNoPriv, b"", "1.3.6.1.2.1.2.1.0"),
        Err(AccessError::NotInView)
    );
    assert_eq!(
        ask(SecurityLevel::NoAuthNoPriv, b"", "1.3.6.1.2.1.1.5.0"),
        Ok(())
    );
    // The prefix entry serves bridge1.
    assert_eq!(
        ask(SecurityLevel::AuthPriv, b"bridge1", "1.3.6.1.2.1.1.5.0"),
        Ok(())
    );
    assert_eq!(
        ask(SecurityLevel::AuthPriv, b"other", "1.3.6.1.2.1.1.5.0"),
        Err(AccessError::NoSuchContext)
    );
    assert_eq!(
        v.is_access_allowed(
            SecurityModel::Usm,
            b"bob",
            SecurityLevel::AuthPriv,
            ViewType::Read,
            b"",
            &oid("1.3.6")
        ),
        Err(AccessError::NoGroupName)
    );
    assert_eq!(
        v.is_access_allowed(
            SecurityModel::Usm,
            b"alice",
            SecurityLevel::AuthPriv,
            ViewType::Write,
            b"",
            &oid("1.3.6")
        ),
        Err(AccessError::NoSuchView)
    );
    assert_eq!(
        v.is_access_allowed(
            SecurityModel::V2c,
            b"public",
            SecurityLevel::NoAuthNoPriv,
            ViewType::Read,
            b"",
            &oid("1.3.6")
        ),
        Err(AccessError::NoSuchView)
    );
    let mut none = tables();
    none.access.clear();
    assert_eq!(
        none.view_for(
            SecurityModel::Usm,
            b"alice",
            SecurityLevel::AuthPriv,
            ViewType::Read,
            b""
        ),
        Err(AccessError::NoAccessEntry)
    );
}

#[test]
fn masks_are_wildcards() {
    // RFC 3415's example: ifEntry columns of interface 2 only, any
    // column (the 11th arc is the column).
    let mut v = Vacm::new();
    v.views.push(ViewEntry {
        name: b"if2".to_vec(),
        subtree: oid("1.3.6.1.2.1.2.2.1.1.2"),
        mask: vec![0xff, 0xa0],
        included: true,
    });
    assert_eq!(v.in_view(b"if2", &oid("1.3.6.1.2.1.2.2.1.10.2")), Ok(true));
    assert_eq!(v.in_view(b"if2", &oid("1.3.6.1.2.1.2.2.1.10.3")), Ok(false));
    assert_eq!(v.in_view(b"if2", &oid("1.3.6.1.2.1.2.2.1")), Ok(false));
    assert_eq!(
        v.in_view(b"none", &oid("1.3")),
        Err(AccessError::NoSuchView)
    );
}

fn ibm() -> IbmModel {
    IbmModel {
        communities: vec![
            Community {
                name: b"public".to_vec(),
                access: ObjAccess::Read,
            },
            Community {
                name: b"admin".to_vec(),
                access: ObjAccess::Write,
            },
            Community {
                name: b"off".to_vec(),
                access: ObjAccess::None,
            },
        ],
        users: vec![b"ann".to_vec(), b"bob".to_vec(), b"cy".to_vec()],
        rules: vec![
            VacmRule {
                name: "ANNTCP".into(),
                include: true,
                view_types: ViewTypes {
                    read: true,
                    ..ViewTypes::default()
                },
                objects: vec!["*TCP".parse().unwrap(), "1.3.6.1.2.1.1.5".parse().unwrap()],
                users: Some(vec![b"ann".to_vec()]),
            },
            VacmRule {
                name: "NOHOST".into(),
                include: false,
                view_types: ViewTypes::ALL,
                objects: vec!["*hostsfw".parse().unwrap()],
                users: None,
            },
            VacmRule {
                name: "BOBSET".into(),
                include: true,
                view_types: ViewTypes {
                    write: true,
                    ..ViewTypes::default()
                },
                objects: vec![ObjectSel::Special("*SYSTEM")],
                users: Some(vec![b"bob".to_vec()]),
            },
        ],
    }
}

#[test]
fn ibm_communities() {
    let v = ibm().build();
    let com = |m, name: &[u8], t, o: &str| {
        v.is_access_allowed(m, name, SecurityLevel::NoAuthNoPriv, t, b"", &oid(o))
    };
    assert_eq!(
        com(
            SecurityModel::V1,
            b"public",
            ViewType::Read,
            "1.3.6.1.2.1.1.1.0"
        ),
        Ok(())
    );
    assert_eq!(
        com(
            SecurityModel::V2c,
            b"public",
            ViewType::Write,
            "1.3.6.1.2.1.1.4.0"
        ),
        Err(AccessError::NoSuchView)
    );
    assert_eq!(
        com(
            SecurityModel::V2c,
            b"admin",
            ViewType::Write,
            "1.3.6.1.2.1.1.4.0"
        ),
        Ok(())
    );
    assert_eq!(
        com(
            SecurityModel::V2c,
            b"off",
            ViewType::Read,
            "1.3.6.1.2.1.1.4.0"
        ),
        Err(AccessError::NoGroupName)
    );
    // A community is no v3 user.
    assert_eq!(
        com(
            SecurityModel::Usm,
            b"public",
            ViewType::Read,
            "1.3.6.1.2.1.1.4.0"
        ),
        Err(AccessError::NoGroupName)
    );
}

#[test]
fn ibm_rules() {
    let v = ibm().build();
    let usr = |name: &[u8], t, o: &str| {
        v.is_access_allowed(
            SecurityModel::Usm,
            name,
            SecurityLevel::AuthPriv,
            t,
            b"",
            &oid(o),
        )
    };
    // ann reads only TCP and sysName.
    assert_eq!(usr(b"ann", ViewType::Read, "1.3.6.1.2.1.6.5.0"), Ok(()));
    assert_eq!(usr(b"ann", ViewType::Read, "1.3.6.1.2.1.1.5.0"), Ok(()));
    assert_eq!(
        usr(b"ann", ViewType::Read, "1.3.6.1.2.1.1.1.0"),
        Err(AccessError::NotInView)
    );
    // ann's notify view keeps the default less the exclusion.
    assert_eq!(usr(b"ann", ViewType::Notify, "1.3.6.1.2.1.1.1.0"), Ok(()));
    assert_eq!(
        usr(b"ann", ViewType::Notify, "1.3.6.1.2.1.25.6.3.1.2.1"),
        Err(AccessError::NotInView)
    );
    // No write rule names ann; bob writes the system group.
    assert_eq!(
        usr(b"ann", ViewType::Write, "1.3.6.1.2.1.1.4.0"),
        Err(AccessError::NoSuchView)
    );
    assert_eq!(usr(b"bob", ViewType::Write, "1.3.6.1.2.1.1.4.0"), Ok(()));
    assert_eq!(
        usr(b"bob", ViewType::Write, "1.3.6.1.2.1.2.1.0"),
        Err(AccessError::NotInView)
    );
    // cy has defaults less the exclusion.
    assert_eq!(
        usr(b"cy", ViewType::Read, "1.3.6.1.4.1.32473.400.1"),
        Ok(())
    );
    assert_eq!(
        usr(b"cy", ViewType::Read, "1.3.6.1.2.1.25.4.2.1.1.1"),
        Err(AccessError::NotInView)
    );
    assert!(" 1..3".parse::<ObjectSel>().is_err());
}
