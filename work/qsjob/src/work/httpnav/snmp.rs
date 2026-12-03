// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `snmp::admin::SnmpAdmin` as the user: each call is the storage
//! service's `snmp_admin` (1585) on the job's thread, the job swapped to
//! the signed-on profile so the service checks that profile's authority.

use snmp::admin::{AdminError, ErrorKind};
use stg::Client as _;
use stg::snmpadmin::{Sender, SnmpAdminOp, SnmpAdminReply};

use super::Link;

/// The SNMP agent's administration.
pub struct LiveSnmp {
    /// The job's thread.
    pub link: Link,
}

impl Sender for LiveSnmp {
    fn send(&self, user: &str, op: SnmpAdminOp) -> SnmpAdminReply {
        self.link
            .read(user, move |m| Some(m.ask(|l| l.snmp_admin(op))))
            .unwrap_or_else(|| {
                let g = super::gone();
                SnmpAdminReply::Refused {
                    error: AdminError::new(ErrorKind::Unavailable, &g.id, &g.text),
                }
            })
    }
}
