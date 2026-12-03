// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The SNMP manager API's source in a job: the versions allowed and an
//! SNMP user's localized keys, from the storage service (request 1587).

use std::rc::Rc;

use snmpmgr::{Allowed, Source, UserAnswer, UserKeys};
use stg::snmp_mgr::{SnmpMgrAsk, SnmpMgrUser};
use stg::{Client, Shared};

/// Asks the service.
struct Service(Shared);

impl Source for Service {
    fn allowed(&self) -> Result<Allowed, String> {
        let ask = SnmpMgrAsk::default();
        let r = self.0.borrow_mut().with(|l| l.snmp_mgr(ask))?;
        Ok(Allowed::from_keyword(&r.allow_v3))
    }

    fn user(&self, name: &str, engine_id: &[u8]) -> UserAnswer {
        let ask = SnmpMgrAsk {
            user: Some(name.to_string()),
            engine_id: engine_id.to_vec(),
        };
        match self.0.borrow_mut().with(|l| l.snmp_mgr(ask)) {
            Err(e) => UserAnswer::Failed(e),
            Ok(r) => match r.user {
                SnmpMgrUser::NotAsked | SnmpMgrUser::Unknown => UserAnswer::Unknown,
                SnmpMgrUser::Localized => UserAnswer::Localized,
                SnmpMgrUser::Unavailable { why } => UserAnswer::Failed(why.to_string()),
                SnmpMgrUser::Keys { keys } => UserAnswer::Keys(UserKeys {
                    auth: snmpmgr::source::auth_protocol(&keys.auth).map(|p| (p, keys.auth_key)),
                    privacy: snmpmgr::source::priv_protocol(&keys.privacy)
                        .map(|p| (p, keys.privacy_key)),
                }),
            },
        }
    }
}

/// Installs `QTOMEAPI` and `QTOSSAPI` into a job: text in its CCSID,
/// the questions to the service over `link`.
pub fn install(job: &mut mi::Job, link: &Shared, ccsid: u16) {
    snmpmgr::install(job);
    snmpmgr::configure(job, ccsid);
    snmpmgr::set_source(Some(Rc::new(Service(Rc::clone(link)))));
}
