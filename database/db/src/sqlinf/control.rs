// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The `CONTROL` entry: one row permission or column mask of a table
//! (row and column access control). See `docs/DB_FORMAT.md` §8.1.

use qsname::Name;

use super::{SqlInfo, tag};
use crate::error::{DbError, Result};
use crate::spec::{Field, Layout, field};

/// Bytes before the texts.
pub const CONTROL_LEN: usize = 64;

/// `SqlControl` layout.
pub static CONTROL_LAYOUT: Layout = Layout {
    name: "SqlControl",
    size: None,
    fields: &[
        field("kind", 0, 1),
        field("flags", 1, 1),
        field("column", 2, 10),
        field("schema", 12, 10),
        field("name_len", 22, 2),
        field("corr_len", 24, 2),
        field("reserved", 26, 2),
        field("rule_len", 28, 4),
        field("owner", 32, 10),
        field("reserved2", 42, 6),
        field("created", 48, 8),
        field("altered", 56, 8),
        Field {
            name: "texts",
            offset: Some(64),
            size: None,
        },
    ],
};

/// Blanks in CP037.
const BLANKS: [u8; 10] = [0x40; 10];

/// A permission or a mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlKind {
    /// `CREATE PERMISSION ... FOR ROWS WHERE`.
    Permission,
    /// `CREATE MASK ... FOR COLUMN`.
    Mask,
}

/// One row permission or column mask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Control {
    /// What it is.
    pub kind: ControlKind,
    /// `ENABLE`.
    pub enabled: bool,
    /// Made by the system (the default permission of row access control).
    pub implicit: bool,
    /// A mask's column (system name).
    pub column: Option<Name>,
    /// The schema (library) it is in.
    pub schema: Name,
    /// Its SQL name.
    pub name: String,
    /// The table's correlation name in the rule, empty for none.
    pub correlation: String,
    /// The search condition (a permission) or the `CASE` expression (a
    /// mask), as written.
    pub rule: String,
    /// The owner.
    pub owner: Name,
    /// Made, Unix seconds.
    pub created: u64,
    /// Last altered, Unix seconds; 0 for never.
    pub altered: u64,
}

fn len16(n: usize) -> [u8; 2] {
    u16::try_from(n).expect("short").to_le_bytes()
}

impl Control {
    /// The entry body.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut b = vec![0u8; CONTROL_LEN];
        b[0] = match self.kind {
            ControlKind::Permission => 1,
            ControlKind::Mask => 2,
        };
        b[1] = u8::from(self.enabled) | u8::from(self.implicit) << 1;
        b[2..12].copy_from_slice(self.column.as_ref().map_or(&BLANKS, |c| c.as_bytes()));
        b[12..22].copy_from_slice(self.schema.as_bytes());
        b[22..24].copy_from_slice(&len16(self.name.len()));
        b[24..26].copy_from_slice(&len16(self.correlation.len()));
        b[28..32].copy_from_slice(&u32::try_from(self.rule.len()).expect("fits").to_le_bytes());
        b[32..42].copy_from_slice(self.owner.as_bytes());
        b[48..56].copy_from_slice(&self.created.to_le_bytes());
        b[56..64].copy_from_slice(&self.altered.to_le_bytes());
        b.extend_from_slice(self.name.as_bytes());
        b.extend_from_slice(self.correlation.as_bytes());
        b.extend_from_slice(self.rule.as_bytes());
        b
    }

    /// From an entry body.
    pub fn decode(b: &[u8]) -> Result<Self> {
        let bad = || DbError::Corrupt {
            what: "SQL information: control entry".into(),
        };
        if b.len() < CONTROL_LEN {
            return Err(bad());
        }
        let kind = match b[0] {
            1 => ControlKind::Permission,
            2 => ControlKind::Mask,
            _ => return Err(bad()),
        };
        let name = |at: usize| Name::from_bytes(b[at..at + 10].try_into().expect("10"));
        let n = usize::from(u16::from_le_bytes([b[22], b[23]]));
        let c = usize::from(u16::from_le_bytes([b[24], b[25]]));
        let r = u32::from_le_bytes(b[28..32].try_into().expect("4")) as usize;
        let text = |from: usize, len: usize| -> Result<String> {
            String::from_utf8(b.get(from..from + len).ok_or_else(bad)?.to_vec()).map_err(|_| bad())
        };
        let column: [u8; 10] = b[2..12].try_into().expect("10");
        Ok(Self {
            kind,
            enabled: b[1] & 1 != 0,
            implicit: b[1] & 2 != 0,
            column: (column != BLANKS).then(|| Name::from_bytes(column)),
            schema: name(12),
            name: text(CONTROL_LEN, n)?,
            correlation: text(CONTROL_LEN + n, c)?,
            rule: text(CONTROL_LEN + n + c, r)?,
            owner: name(32),
            created: u64::from_le_bytes(b[48..56].try_into().expect("8")),
            altered: u64::from_le_bytes(b[56..64].try_into().expect("8")),
        })
    }
}

/// Every permission and mask of a table, in order.
pub fn all(info: &SqlInfo) -> Result<Vec<Control>> {
    info.all(tag::CONTROL).map(Control::decode).collect()
}

/// Replace a table's permissions and masks.
pub fn set_all(info: &mut SqlInfo, controls: &[Control]) {
    info.remove(tag::CONTROL);
    for c in controls {
        info.push(tag::CONTROL, c.encode());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_round_trips() {
        let c = Control {
            kind: ControlKind::Mask,
            enabled: true,
            implicit: false,
            column: Some(Name::parse("SAL").unwrap()),
            schema: Name::parse("LIB").unwrap(),
            name: "SAL_MASK".into(),
            correlation: "E".into(),
            rule: "CASE WHEN 1 = 1 THEN SAL ELSE 0 END".into(),
            owner: Name::parse("QSECOFR").unwrap(),
            created: 7,
            altered: 0,
        };
        assert_eq!(Control::decode(&c.encode()).unwrap(), c);
    }
}
