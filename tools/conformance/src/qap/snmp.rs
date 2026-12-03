// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Step 216's QAP half: the `Snmp` service (version 14) through the real
//! connection jobs against the running agent. As `QAPTEST` (no
//! `*IOSYSCFG`): the status refused. As `QSECOFR`: the agent's jobs and
//! engine, the attributes step 211 set, the communities, users and VACM
//! rules, a community added and removed.

use qap_proto::ops::snmp::{
    Communities, Community, CommunityRef, SnmpAttributes, SnmpStatus, SnmpUsers, VacmRules,
};
use qap_proto::{Op, Status};

use super::client::{Conn, brief, msgid};

/// The community the step adds and removes.
const COM: &str = "qapstep216";

/// Run the step on `a` (`QAPTEST`) and `sec` (`QSECOFR`), both signed on;
/// `contact` is the attributes' `SYSCONTACT`, `user` a v3 user there.
pub fn run(a: &mut Conn, sec: &mut Conn, contact: &str, user: &str) -> Result<String, String> {
    let no = a.call(Op::GetSnmpStatus, &())?;
    if no.status != Status::NotAuthorized {
        return Err(format!("GetSnmpStatus as QAPTEST: {}", brief(&no)));
    }
    let refused = msgid(&no).to_string();
    let st: SnmpStatus = sec.ok(Op::GetSnmpStatus, &())?;
    if !st.agent_active || st.engine_id.is_empty() || st.engine_boots == 0 {
        return Err(format!("status: {st:?}"));
    }
    let jobs = format!("{:?}", st.jobs);
    if !jobs.contains("QTMSNMP") || !jobs.contains("QSNMPSA") {
        return Err(format!("the agent's jobs: {jobs}"));
    }
    let at: SnmpAttributes = sec.ok(Op::GetSnmpAttributes, &())?;
    if at.contact != contact || at.trap_managers.len() < 2 || at.v3 != "*YES" {
        return Err(format!("attributes: {at:?}"));
    }
    let coms: Communities = sec.ok(Op::ListCommunities, &())?;
    if !coms.communities.iter().any(|c| c.name == "public") {
        return Err(format!("communities: {:?}", coms.communities));
    }
    let users: SnmpUsers = sec.ok(Op::ListSnmpUsers, &())?;
    let me = users
        .users
        .iter()
        .find(|u| u.name == user)
        .ok_or_else(|| format!("no {user} among {:?}", users.users))?;
    if !me.has_auth_key || me.auth_protocol != "*HMACSHA" {
        return Err(format!("{user}: {me:?}"));
    }
    let rules: VacmRules = sec.ok(Op::ListVacmRules, &())?;
    // A community added and removed.
    let _ = sec.call(
        Op::RemoveCommunity,
        &CommunityRef {
            name: COM.into(),
            ascii: true,
        },
    );
    let add = Community {
        name: COM.into(),
        ascii: true,
        managers: vec![qap_proto::ops::snmp::Manager {
            address: "10.0.2.2".into(),
            mask: "255.255.255.255".into(),
        }],
        object_access: "*READ".into(),
        log_set: "*SNMPATR".into(),
        log_get: "*SNMPATR".into(),
    };
    let r = sec.call(Op::AddCommunity, &add)?;
    if r.status != Status::Ok {
        return Err(format!("AddCommunity {COM}: {}", brief(&r)));
    }
    let with: Communities = sec.ok(Op::ListCommunities, &())?;
    if !with.communities.iter().any(|c| c.name == COM) {
        return Err(format!("{COM} not added: {:?}", with.communities));
    }
    let r = sec.call(
        Op::RemoveCommunity,
        &CommunityRef {
            name: COM.into(),
            ascii: true,
        },
    )?;
    if r.status != Status::Ok {
        return Err(format!("RemoveCommunity {COM}: {}", brief(&r)));
    }
    Ok(format!(
        "QAP: QAPTEST refused ({refused}); as QSECOFR the agent active with {} jobs, engine boots {}, {} trap managers, {} communities, {} users, {} VACM rules, {COM} added and removed",
        st.jobs.len(),
        st.engine_boots,
        at.trap_managers.len(),
        coms.communities.len(),
        users.users.len(),
        rules.rules.len()
    ))
}
