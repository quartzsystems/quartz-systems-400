// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `QIBM_QZCA_SNMPTRAP`'s format `ZCAT0100` (docs/SNMP.md §6.4): the
//! trap manager calls each program with every trap it takes. IBM's
//! layout is not in any header the oracles have; this one is QS/400's
//! (docs/HOSTSVR.md): one structure, its fixed part then the trap's
//! OID as text and its bindings as received (BER).

use super::{ParmList, Usage, parm};
use crate::spec::{Layout, field};

/// The trap information's fixed part.
pub static ZCAT0100: Layout = Layout {
    name: "ZCAT0100",
    size: 116,
    fields: &[
        field("LEN", 0, 4),
        field("VERSION", 4, 10),
        field("ADDRESS", 14, 46),
        field("PRINCIPAL", 60, 32),
        field("INFORM", 92, 1),
        field("RSV", 93, 3),
        field("UPTIME", 96, 4),
        field("OFFOID", 100, 4),
        field("LENOID", 104, 4),
        field("OFFVB", 108, 4),
        field("LENVB", 112, 4),
    ],
};

/// `ZCAT0100`'s parameter.
pub static ZCAT0100_PARMS: ParmList = ParmList {
    name: "ZCAT0100",
    parms: &[parm(1, Usage::Input, "CHAR(*)", "Trap information")],
};

/// The parameter lists.
pub static LISTS: &[&ParmList] = &[&ZCAT0100_PARMS];

/// A trap as the trap manager took it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trap {
    /// `*SNMPV1`, `*SNMPV2C`, `*SNMPV3`.
    pub version: String,
    /// The sender's address, as text.
    pub address: String,
    /// The community or user, as received.
    pub principal: Vec<u8>,
    /// An inform (answered).
    pub inform: bool,
    /// The sender's `sysUpTime`.
    pub uptime: u32,
    /// `snmpTrapOID.0`, dotted.
    pub trap_oid: String,
    /// The bindings after `sysUpTime.0` and `snmpTrapOID.0`, BER.
    pub varbinds: Vec<u8>,
}

fn n32(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// The parameters for `t`.
#[must_use]
pub fn zcat0100(t: &Trap) -> Vec<Vec<u8>> {
    let oid = crate::text::ebcdic(&t.trap_oid);
    let off_oid = ZCAT0100.size;
    let off_vb = off_oid + oid.len();
    let mut r = ZCAT0100.blank();
    r.bin4("LEN", n32(off_vb + t.varbinds.len()))
        .text("VERSION", &t.version)
        .text("ADDRESS", &t.address)
        .bytes_blank("PRINCIPAL", &t.principal)
        .ch("INFORM", if t.inform { '1' } else { '0' })
        .bytes("RSV", &[])
        .bin4("UPTIME", i32::from_be_bytes(t.uptime.to_be_bytes()))
        .bin4("OFFOID", n32(off_oid))
        .bin4("LENOID", n32(oid.len()))
        .bin4("OFFVB", n32(off_vb))
        .bin4("LENVB", n32(t.varbinds.len()));
    let mut b = r.into_bytes();
    b.extend(oid);
    b.extend(&t.varbinds);
    vec![b]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text;

    #[test]
    fn the_trap_follows_the_fixed_part() {
        let p = zcat0100(&Trap {
            version: "*SNMPV2C".into(),
            address: "192.0.2.1".into(),
            principal: text::ebcdic("public"),
            inform: true,
            uptime: 77,
            trap_oid: "1.3.6.1.6.3.1.1.5.1".into(),
            varbinds: vec![0x30, 0],
        });
        let b = &p[0];
        assert_eq!(text::bin4(b, 0), n32(b.len()));
        assert_eq!(text::field(&b[4..14]), "*SNMPV2C");
        assert_eq!(text::field(&b[60..92]), "public");
        assert_eq!(text::field(&b[92..93]), "1");
        assert_eq!(text::bin4(b, 96), 77);
        let at = |off| usize::try_from(text::bin4(b, off)).unwrap();
        let (o, n) = (at(100), at(104));
        assert_eq!(text::field(&b[o..o + n]), "1.3.6.1.6.3.1.1.5.1");
        let v = at(108);
        assert_eq!(&b[v..], &[0x30, 0]);
    }
}
