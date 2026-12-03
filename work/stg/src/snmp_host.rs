// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The subagent's data over the link (request 1584, docs/SNMP.md §3.3):
//! the groups `QSNMPSA` serves, read by the service at each ask.

use ipc::wire_struct;
use snmp::mib::host::{Entity, Host, Qs400, Resources, System};

/// The subagent's groups; a group the service could not read is `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnmpHostData {
    /// CLIENT-MIB's system row.
    pub system: Option<System>,
    /// HOST-RESOURCES-MIB and CLIENT-MIB.
    pub resources: Option<Resources>,
    /// ENTITY-MIB.
    pub entities: Option<Vec<Entity>>,
    /// QS400-MIB.
    pub qs400: Option<Qs400>,
}

wire_struct!(SnmpHostData {
    system,
    resources,
    entities,
    qs400
});

impl SnmpHostData {
    /// Every group a host gives (tests, and a host in memory).
    #[must_use]
    pub fn from_host(h: &dyn Host) -> Self {
        Self {
            system: h.system(),
            resources: h.resources(),
            entities: h.entities(),
            qs400: h.qs400(),
        }
    }
}

impl Host for SnmpHostData {
    fn system(&self) -> Option<System> {
        self.system.clone()
    }

    fn resources(&self) -> Option<Resources> {
        self.resources.clone()
    }

    fn entities(&self) -> Option<Vec<Entity>> {
        self.entities.clone()
    }

    fn qs400(&self) -> Option<Qs400> {
        self.qs400.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use snmp::mib::host::MemHost;

    #[test]
    fn round_trips() {
        let d = SnmpHostData::from_host(&MemHost::sample());
        assert!(d.resources.is_some() && d.qs400.is_some());
        assert_eq!(ipc::decode::<SnmpHostData>(&ipc::encode(&d)).ok(), Some(d));
    }
}
