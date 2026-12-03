// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! SNMP-VIEW-BASED-ACM-MIB (RFC 3415): the tables the configuration
//! made (docs/SNMP.md §2.3), read-only. Communities and users are
//! changed with IBM's commands, not by `SET`.

use std::sync::Arc;

use crate::agent::state::AgentState;
use crate::mib::host::Snapshot;
use crate::mib::index::Index;
use crate::mib::{Capability, Instances, Module, Obj, Syntax};
use crate::vacm::ContextMatch;
use crate::value::Value;

const CONTEXT: &[u32] = &[1, 3, 6, 1, 6, 3, 16, 1, 1, 1];
const GROUP: &[u32] = &[1, 3, 6, 1, 6, 3, 16, 1, 2, 1];
const ACCESS: &[u32] = &[1, 3, 6, 1, 6, 3, 16, 1, 4, 1];
const VIEWS: &[u32] = &[1, 3, 6, 1, 6, 3, 16, 1, 5];
const FAMILY: &[u32] = &[1, 3, 6, 1, 6, 3, 16, 1, 5, 2, 1];

static OBJS: &[Obj] = &[
    Obj::ro("vacmContextName", CONTEXT, 1, Syntax::OctetString),
    Obj::index("vacmSecurityModel", GROUP, 1, Syntax::Integer),
    Obj::index("vacmSecurityName", GROUP, 2, Syntax::OctetString),
    Obj::ro("vacmGroupName", GROUP, 3, Syntax::OctetString),
    Obj::ro("vacmSecurityToGroupStorageType", GROUP, 4, Syntax::Integer),
    Obj::ro("vacmSecurityToGroupStatus", GROUP, 5, Syntax::Integer),
    Obj::index("vacmAccessContextPrefix", ACCESS, 1, Syntax::OctetString),
    Obj::index("vacmAccessSecurityModel", ACCESS, 2, Syntax::Integer),
    Obj::index("vacmAccessSecurityLevel", ACCESS, 3, Syntax::Integer),
    Obj::ro("vacmAccessContextMatch", ACCESS, 4, Syntax::Integer),
    Obj::ro("vacmAccessReadViewName", ACCESS, 5, Syntax::OctetString),
    Obj::ro("vacmAccessWriteViewName", ACCESS, 6, Syntax::OctetString),
    Obj::ro("vacmAccessNotifyViewName", ACCESS, 7, Syntax::OctetString),
    Obj::ro("vacmAccessStorageType", ACCESS, 8, Syntax::Integer),
    Obj::ro("vacmAccessStatus", ACCESS, 9, Syntax::Integer),
    // TestAndIncr in RFC 3415; nothing here sets views.
    Obj::ro("vacmViewSpinLock", VIEWS, 1, Syntax::Integer),
    Obj::index("vacmViewTreeFamilyViewName", FAMILY, 1, Syntax::OctetString),
    Obj::index("vacmViewTreeFamilySubtree", FAMILY, 2, Syntax::ObjectId),
    Obj::ro("vacmViewTreeFamilyMask", FAMILY, 3, Syntax::OctetString),
    Obj::ro("vacmViewTreeFamilyType", FAMILY, 4, Syntax::Integer),
    Obj::ro("vacmViewTreeFamilyStorageType", FAMILY, 5, Syntax::Integer),
    Obj::ro("vacmViewTreeFamilyStatus", FAMILY, 6, Syntax::Integer),
];

/// `nonVolatile(3)`.
const NON_VOLATILE: i32 = 3;
/// `active(1)`.
const ACTIVE: i32 = 1;

/// The VACM tables.
pub struct VacmMib {
    state: Arc<AgentState>,
}

impl VacmMib {
    /// The module over the agent's state.
    #[must_use]
    pub fn new(state: Arc<AgentState>) -> Self {
        Self { state }
    }
}

impl Module for VacmMib {
    fn name(&self) -> &'static str {
        "SNMP-VIEW-BASED-ACM-MIB"
    }

    fn objects(&self) -> &'static [Obj] {
        OBJS
    }

    fn capability(&self) -> Option<Capability> {
        Some(Capability {
            id: &[1, 3, 6, 1, 6, 3, 16, 2, 1, 1],
            descr: "The view-based access control model MIB (RFC 3415)",
        })
    }

    fn fill(&self, _: &Snapshot, out: &mut Instances) {
        let v = self.state.published().vacm;
        for c in &v.contexts {
            let idx = Index::new().octets(c);
            out.row(CONTEXT, idx.arcs())
                .col(1, Value::OctetString(c.clone()));
        }
        for ((model, name), group) in &v.groups {
            let idx = Index::new().int(*model as u32).octets(name);
            out.row(GROUP, idx.arcs())
                .col(3, Value::OctetString(group.clone()))
                .col(4, Value::Integer(NON_VOLATILE))
                .col(5, Value::Integer(ACTIVE));
        }
        for a in &v.access {
            let idx = Index::new()
                .octets(&a.group)
                .octets(&a.context_prefix)
                .int(a.model as u32)
                .int(a.level as u32);
            let m = match a.context_match {
                ContextMatch::Exact => 1,
                ContextMatch::Prefix => 2,
            };
            out.row(ACCESS, idx.arcs())
                .col(4, Value::Integer(m))
                .col(5, Value::OctetString(a.read_view.clone()))
                .col(6, Value::OctetString(a.write_view.clone()))
                .col(7, Value::OctetString(a.notify_view.clone()))
                .col(8, Value::Integer(NON_VOLATILE))
                .col(9, Value::Integer(ACTIVE));
        }
        out.scalar(VIEWS, 1, Value::Integer(0));
        for f in &v.views {
            let idx = Index::new().octets(&f.name).oid(&f.subtree, false);
            out.row(FAMILY, idx.arcs())
                .col(3, Value::OctetString(f.mask.clone()))
                .col(4, Value::Integer(if f.included { 1 } else { 2 }))
                .col(5, Value::Integer(NON_VOLATILE))
                .col(6, Value::Integer(ACTIVE));
        }
    }
}
