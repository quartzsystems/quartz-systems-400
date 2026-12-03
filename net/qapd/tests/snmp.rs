// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Version 14 (draft): the `Snmp` service against the test system,
//! whose agent is the administration over the shipped configuration in
//! memory: each group of operations, the authority, the exit point, and
//! version 13 without it.

mod common;

use qap_proto::ops::connection::HelloReply;
use qap_proto::ops::snmp::{
    Communities, Community, CommunityRef, Manager, NameRef, SetSnmpUser, SnmpAttributes,
    SnmpServer, SnmpServerRef, SnmpStatus, SnmpUser, SnmpUsers, TrapManager, VacmRule, VacmRules,
};
use qap_proto::{Envelope, Op, Secret, Service, Status};
use qapd::manage::ExitRequest;
use snmp::admin::SnmpAdmin as _;

use common::{Run, cfg, start};

fn signed_on(user: &str, password: &str) -> Run {
    let mut r = start(cfg());
    let h: HelloReply = r.client.hello_range(1, 14).body_as().unwrap();
    assert!(h.services.contains(&Service::Snmp));
    r.client.sign_on(user, password);
    r
}

fn id(e: &Envelope) -> String {
    e.message.as_ref().map(|m| m.id.clone()).unwrap_or_default()
}

fn branch(access: &str) -> Community {
    Community {
        name: "branch".into(),
        ascii: true,
        managers: vec![Manager {
            address: "10.2.0.0".into(),
            mask: "255.255.0.0".into(),
        }],
        object_access: access.into(),
        log_set: "*SNMPATR".into(),
        log_get: "*SNMPATR".into(),
    }
}

#[test]
fn status_attributes_and_trap_managers() {
    let mut r = signed_on("SECOFR", "SECPW01");
    let s: SnmpStatus = r.client.call(Op::GetSnmpStatus, &()).body_as().unwrap();
    assert!(s.agent_active && !s.trap_manager_active);
    assert_eq!(s.jobs[0].job.name, "QTMSNMP");
    assert_eq!(s.engine_id.len(), 9);
    let mut a: SnmpAttributes = r.client.call(Op::GetSnmpAttributes, &()).body_as().unwrap();
    assert_eq!((a.v3.as_str(), a.auth_traps), ("*NO", true));
    a.contact = "Network team".into();
    a.v3 = "*YES".into();
    a.trap_managers.push(TrapManager {
        address: "10.1.20.5".into(),
        mask: "255.255.255.255".into(),
        name: "public".into(),
        ascii: true,
        kind: "*TRAPV1".into(),
    });
    let ok = r.client.call(Op::SetSnmpAttributes, &a);
    assert_eq!((ok.status, id(&ok).as_str()), (Status::Ok, "TCP401F"));
    let b: SnmpAttributes = r.client.call(Op::GetSnmpAttributes, &()).body_as().unwrap();
    assert_eq!(b, a);
    // The command's checks: a default time-out over the maximum.
    a.default_timeout = 90;
    assert_eq!(
        r.client.call(Op::SetSnmpAttributes, &a).status,
        Status::Error
    );
    // A special value the command does not have.
    a.default_timeout = 5;
    a.object_access = "*ALL".into();
    assert_eq!(
        r.client.call(Op::SetSnmpAttributes, &a).status,
        Status::InvalidRequest
    );
}

#[test]
fn communities_users_and_rules() {
    let mut r = signed_on("SECOFR", "SECPW01");
    let ok = r.client.call(Op::AddCommunity, &branch("*READ"));
    assert_eq!((ok.status, id(&ok).as_str()), (Status::Ok, "TCP4051"));
    let again = r.client.call(Op::AddCommunity, &branch("*READ"));
    assert_eq!(again.status, Status::Exists);
    assert_eq!(
        r.client.call(Op::ChangeCommunity, &branch("*WRITE")).status,
        Status::Ok
    );
    let l: Communities = r.client.call(Op::ListCommunities, &()).body_as().unwrap();
    assert_eq!(l.communities[1].object_access, "*WRITE");
    let gone = CommunityRef {
        name: "public".into(),
        ascii: true,
    };
    assert_eq!(r.client.call(Op::RemoveCommunity, &gone).status, Status::Ok);
    assert_eq!(
        r.client.call(Op::RemoveCommunity, &gone).status,
        Status::NotFound
    );

    let user = SetSnmpUser {
        user: SnmpUser {
            name: "nms01".into(),
            auth_protocol: "*HMACSHA".into(),
            privacy_protocol: "*CFBAES".into(),
            storage: "*NONVOLATILE".into(),
            log_set: "*SNMPATR".into(),
            log_get: "*SNMPATR".into(),
            ..SnmpUser::default()
        },
        auth_password: Some(Secret::new("first-secret-1")),
        privacy_password: Some(Secret::new("second-secret-2")),
    };
    assert_eq!(r.client.call(Op::AddSnmpUser, &user).status, Status::Ok);
    let mut nopriv = user.clone();
    nopriv.user.privacy_protocol = "*NONE".into();
    nopriv.auth_password = None;
    nopriv.privacy_password = None;
    assert_eq!(
        r.client.call(Op::ChangeSnmpUser, &nopriv).status,
        Status::Ok
    );
    let u: SnmpUsers = r.client.call(Op::ListSnmpUsers, &()).body_as().unwrap();
    assert_eq!(u.users[0].privacy_protocol, "*NONE");
    assert!(u.users[0].has_auth_key && !u.users[0].has_privacy_key);

    let rule = VacmRule {
        name: "tcp".into(),
        read: true,
        objects: vec!["*TCP".into(), "1.3.6.1.2.1.31".into()],
        users: vec!["nms01".into()],
        ..VacmRule::default()
    };
    assert_eq!(r.client.call(Op::AddVacmRule, &rule).status, Status::Ok);
    let l: VacmRules = r.client.call(Op::ListVacmRules, &()).body_as().unwrap();
    assert_eq!(l.rules[0].name, "TCP");
    assert_eq!(l.rules[0].objects, ["*TCP", "1.3.6.1.2.1.31"]);
    let mut bad = rule.clone();
    bad.objects = vec!["1.x".into()];
    let no = r.client.call(Op::ChangeVacmRule, &bad);
    assert_eq!((no.status, id(&no).as_str()), (Status::Error, "TCP402D"));
    let name = NameRef { name: "TCP".into() };
    assert_eq!(r.client.call(Op::RemoveVacmRule, &name).status, Status::Ok);
    let name = NameRef {
        name: "nms01".into(),
    };
    assert_eq!(r.client.call(Op::RemoveSnmpUser, &name).status, Status::Ok);
    assert!(r.c.snmp.read("SECOFR").unwrap().config.users.is_empty());
}

#[test]
fn start_and_end() {
    let mut r = signed_on("SECOFR", "SECPW01");
    let trp = SnmpServerRef {
        server: SnmpServer::TrapManager,
        forward: true,
    };
    let ok = r.client.call(Op::StartSnmp, &trp);
    assert_eq!((ok.status, id(&ok).as_str()), (Status::Ok, "TCP1A07"));
    let s: SnmpStatus = r.client.call(Op::GetSnmpStatus, &()).body_as().unwrap();
    assert!(s.trap_manager_active);
    let agent = SnmpServerRef::default();
    let no = r.client.call(Op::StartSnmp, &agent);
    assert_eq!((no.status, id(&no).as_str()), (Status::Error, "TCP400B"));
    assert_eq!(r.client.call(Op::EndSnmp, &agent).status, Status::Ok);
}

#[test]
fn without_the_authority_nothing_is_read_or_changed() {
    let mut r = signed_on("BOB", "SECRET1");
    let no = r.client.call(Op::ListCommunities, &());
    assert_eq!(
        (no.status, id(&no).as_str()),
        (Status::NotAuthorized, "CPF222E")
    );
    let no = r.client.call(Op::EndSnmp, &SnmpServerRef::default());
    assert_eq!(no.status, Status::NotAuthorized);
    assert!(r.c.snmp.read("SECOFR").unwrap().status.agent_active());
}

#[test]
fn the_exit_point_sees_each_request() {
    let mut r = signed_on("SECOFR", "SECPW01");
    r.c.manage.lock().unwrap().exit_refuses = Some(Box::new(|x: &ExitRequest| {
        x.server == qapd::snmp::SERVER && x.op == 5 && x.target == "branch"
    }));
    let no = r.client.call(Op::AddCommunity, &branch("*READ"));
    assert_eq!(
        (no.status, id(&no).as_str()),
        (Status::NotAuthorized, "TCP1A5E")
    );
    let l: Communities = r.client.call(Op::ListCommunities, &()).body_as().unwrap();
    assert_eq!(l.communities.len(), 1);
}

#[test]
fn version_13_has_no_snmp() {
    let mut r = start(cfg());
    let h: HelloReply = r.client.hello_range(1, 13).body_as().unwrap();
    assert!(!h.services.contains(&Service::Snmp));
}
