// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Notifications sent: v1 traps, v2c and v3 traps and informs.

use std::time::Instant;

use super::{Engine, Security, Session};
use crate::Error;
use crate::wire::{Oid, Pdu, PduKind, V1Trap, Value, mib};

/// A notification to send.
#[derive(Clone, Debug)]
pub struct Notice {
    /// `snmpTrapOID.0` (for v1, a generic trap maps to its number; any
    /// other is enterprise-specific under its parent).
    pub trap_oid: Oid,
    /// `sysUpTime.0`, in hundredths.
    pub uptime: u32,
    /// The bindings after the first two.
    pub varbinds: Vec<(Oid, Value)>,
}

/// Sends a trap (no answer).
pub fn trap(s: &mut Session, n: &Notice, own_engine: &[u8]) -> Result<(), Error> {
    match &mut s.security {
        Security::Community(crate::wire::Version::V1, _) => {
            let (generic, specific, enterprise) = v1_fields(&n.trap_oid);
            let p = Pdu {
                kind: PduKind::V1Trap(Box::new(V1Trap {
                    enterprise,
                    agent_addr: [0, 0, 0, 0],
                    generic,
                    specific,
                    time_stamp: n.uptime,
                })),
                request_id: 0,
                error_status: 0,
                error_index: 0,
                varbinds: n.varbinds.clone(),
            };
            s.send_pdu(p)
        }
        Security::Community(..) => {
            let p = v2_pdu(PduKind::Trap, n);
            s.send_pdu(p)
        }
        Security::V3(st) => {
            // The sender of a trap is the authoritative engine.
            st.engine = Some(Engine {
                id: own_engine.to_vec(),
                boots: 1,
                time: i64::from(n.uptime / 100),
                at: Instant::now(),
            });
            let p = v2_pdu(PduKind::Trap, n);
            s.send_pdu(p)
        }
    }
}

/// Sends an inform and waits for its Response.
pub fn inform(s: &mut Session, n: &Notice) -> Result<Pdu, Error> {
    if let Security::Community(crate::wire::Version::V1, _) = s.security {
        return Err(Error::Usage("v1 has no inform".into()));
    }
    let p = v2_pdu(PduKind::Inform, n);
    s.request(p.kind, p.varbinds)
}

fn v2_pdu(kind: PduKind, n: &Notice) -> Pdu {
    let mut vbs = vec![
        (Oid::new(mib::SYS_UP_TIME), Value::TimeTicks(n.uptime)),
        (Oid::new(mib::SNMP_TRAP_OID), Value::Oid(n.trap_oid.clone())),
    ];
    vbs.extend(n.varbinds.iter().cloned());
    Pdu {
        kind,
        request_id: 0,
        error_status: 0,
        error_index: 0,
        varbinds: vbs,
    }
}

/// v1's generic, specific and enterprise for a v2 trap OID (RFC 3584 3.2).
pub fn v1_fields(trap: &Oid) -> (i64, i64, Oid) {
    if let Some([n]) = trap.suffix(mib::SNMP_TRAPS)
        && (1..=5).contains(n)
    {
        return (i64::from(*n) - 1, 0, Oid::new(mib::SNMP_TRAPS));
    }
    let a = trap.arcs();
    let specific = i64::from(*a.last().unwrap_or(&0));
    let mut ent = a[..a.len().saturating_sub(1)].to_vec();
    if ent.last() == Some(&0) {
        ent.pop();
    }
    (6, specific, Oid(ent))
}

/// The v2 trap OID of a v1 trap (RFC 3584 3.1).
pub fn v2_trap_oid(t: &V1Trap) -> Oid {
    if (0..=5).contains(&t.generic) {
        Oid::new(mib::SNMP_TRAPS).child(&[t.generic as u32 + 1])
    } else {
        t.enterprise.child(&[0, t.specific as u32])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v1_and_v2_trap_oids_map() {
        let link_up = Oid::new(mib::SNMP_TRAPS).child(&[4]);
        let (g, s, e) = v1_fields(&link_up);
        assert_eq!((g, s), (3, 0));
        let t = V1Trap {
            enterprise: e,
            agent_addr: [0; 4],
            generic: g,
            specific: s,
            time_stamp: 0,
        };
        assert_eq!(v2_trap_oid(&t), link_up);
        let ent = Oid::parse("1.3.6.1.4.1.32473.400.0.7").unwrap();
        let (g, s, e) = v1_fields(&ent);
        assert_eq!(
            (g, s, e.to_string().as_str()),
            (6, 7, "1.3.6.1.4.1.32473.400")
        );
        let t = V1Trap {
            enterprise: e,
            agent_addr: [0; 4],
            generic: g,
            specific: s,
            time_stamp: 0,
        };
        assert_eq!(v2_trap_oid(&t), ent);
    }
}
