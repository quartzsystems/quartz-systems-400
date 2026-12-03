// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A walk's structure: which scalars and table columns exist and their
//! value types, without the values or the table rows. `snmptest record`
//! writes it; the structure scenario compares a live walk with it.
//!
//! The file is text, one object a line: `scalar OID TYPES`, `column OID
//! TYPES` or `other OID TYPES` (TYPES joined by `|` when an object has more
//! than one), and `entry OID` lines that name table entries beyond the
//! standard ones snmptest knows. `#` starts a comment.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::Error;
use crate::wire::{Oid, Value};

/// The table entries of the standard MIBs (`docs/SNMP.md` section 5).
pub const ENTRIES: &[&[u32]] = &[
    &[1, 3, 6, 1, 2, 1, 1, 9, 1],
    &[1, 3, 6, 1, 2, 1, 2, 2, 1],
    &[1, 3, 6, 1, 2, 1, 3, 1, 1],
    &[1, 3, 6, 1, 2, 1, 4, 20, 1],
    &[1, 3, 6, 1, 2, 1, 4, 21, 1],
    &[1, 3, 6, 1, 2, 1, 4, 22, 1],
    &[1, 3, 6, 1, 2, 1, 4, 24, 4, 1],
    &[1, 3, 6, 1, 2, 1, 4, 24, 7, 1],
    &[1, 3, 6, 1, 2, 1, 4, 28, 1],
    &[1, 3, 6, 1, 2, 1, 4, 30, 1],
    &[1, 3, 6, 1, 2, 1, 4, 31, 1, 1],
    &[1, 3, 6, 1, 2, 1, 4, 31, 3, 1],
    &[1, 3, 6, 1, 2, 1, 4, 32, 1],
    &[1, 3, 6, 1, 2, 1, 4, 34, 1],
    &[1, 3, 6, 1, 2, 1, 4, 35, 1],
    &[1, 3, 6, 1, 2, 1, 4, 37, 1],
    &[1, 3, 6, 1, 2, 1, 5, 29, 1],
    &[1, 3, 6, 1, 2, 1, 5, 30, 1],
    &[1, 3, 6, 1, 2, 1, 6, 13, 1],
    &[1, 3, 6, 1, 2, 1, 6, 19, 1],
    &[1, 3, 6, 1, 2, 1, 6, 20, 1],
    &[1, 3, 6, 1, 2, 1, 7, 5, 1],
    &[1, 3, 6, 1, 2, 1, 7, 7, 1],
    &[1, 3, 6, 1, 2, 1, 25, 2, 3, 1],
    &[1, 3, 6, 1, 2, 1, 25, 3, 2, 1],
    &[1, 3, 6, 1, 2, 1, 25, 3, 3, 1],
    &[1, 3, 6, 1, 2, 1, 25, 3, 4, 1],
    &[1, 3, 6, 1, 2, 1, 25, 3, 5, 1],
    &[1, 3, 6, 1, 2, 1, 25, 3, 6, 1],
    &[1, 3, 6, 1, 2, 1, 25, 3, 7, 1],
    &[1, 3, 6, 1, 2, 1, 25, 3, 8, 1],
    &[1, 3, 6, 1, 2, 1, 25, 4, 2, 1],
    &[1, 3, 6, 1, 2, 1, 25, 5, 1, 1],
    &[1, 3, 6, 1, 2, 1, 25, 6, 3, 1],
    &[1, 3, 6, 1, 2, 1, 31, 1, 1, 1],
    &[1, 3, 6, 1, 2, 1, 31, 1, 2, 1],
    &[1, 3, 6, 1, 2, 1, 31, 1, 4, 1],
    &[1, 3, 6, 1, 2, 1, 47, 1, 1, 1, 1],
    &[1, 3, 6, 1, 6, 3, 12, 1, 2, 1],
    &[1, 3, 6, 1, 6, 3, 12, 1, 3, 1],
    &[1, 3, 6, 1, 6, 3, 13, 1, 1, 1],
    &[1, 3, 6, 1, 6, 3, 15, 1, 2, 2, 1],
    &[1, 3, 6, 1, 6, 3, 16, 1, 1, 1],
    &[1, 3, 6, 1, 6, 3, 16, 1, 2, 1],
    &[1, 3, 6, 1, 6, 3, 16, 1, 4, 1],
    &[1, 3, 6, 1, 6, 3, 16, 1, 5, 2, 1],
    &[1, 3, 6, 1, 6, 3, 18, 1, 1, 1],
];

/// What an object is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// A scalar (`.0` instance).
    Scalar,
    /// A column of a known table.
    Column,
    /// Neither: the OID without its last arc.
    Other,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Scalar => "scalar",
            Kind::Column => "column",
            Kind::Other => "other",
        }
    }
}

/// A walk's structure.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Structure {
    /// Object to its kind and the types seen.
    pub objects: BTreeMap<Oid, (Kind, BTreeSet<String>)>,
    /// Table entries beyond [`ENTRIES`].
    pub entries: BTreeSet<Oid>,
}

impl Structure {
    /// The object an instance belongs to.
    pub fn classify(&self, oid: &Oid) -> (Kind, Oid) {
        let a = oid.arcs();
        let known = ENTRIES
            .iter()
            .map(|e| e.to_vec())
            .chain(self.entries.iter().map(|e| e.0.clone()))
            .filter(|e| a.len() > e.len() + 1 && a.starts_with(e))
            .max_by_key(Vec::len);
        if let Some(e) = known {
            return (Kind::Column, Oid(a[..=e.len()].to_vec()));
        }
        let parent = Oid(a[..a.len().saturating_sub(1)].to_vec());
        if a.last() == Some(&0) {
            (Kind::Scalar, parent)
        } else {
            (Kind::Other, parent)
        }
    }

    /// Adds a walk's rows (exceptions are left out).
    pub fn add(&mut self, rows: &[(Oid, Value)]) {
        for (oid, v) in rows {
            if v.is_exception() {
                continue;
            }
            let (k, obj) = self.classify(oid);
            self.objects
                .entry(obj)
                .or_insert_with(|| (k, BTreeSet::new()))
                .1
                .insert(v.type_name().to_string());
        }
    }

    /// The file's text.
    pub fn to_text(&self, header: &str) -> String {
        let mut s = String::from("# snmptest structure 1\n");
        for l in header.lines() {
            let _ = writeln!(s, "# {l}");
        }
        for e in &self.entries {
            let _ = writeln!(s, "entry {e}");
        }
        for (o, (k, types)) in &self.objects {
            let t: Vec<&str> = types.iter().map(String::as_str).collect();
            let _ = writeln!(s, "{} {o} {}", k.name(), t.join("|"));
        }
        s
    }

    /// Reads the file's text.
    pub fn parse(text: &str) -> Result<Structure, Error> {
        let mut st = Structure::default();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let f: Vec<&str> = line.split_whitespace().collect();
            let bad = || Error::Usage(format!("line {}: {line}", n + 1));
            match f.as_slice() {
                ["entry", o] => {
                    st.entries.insert(Oid::parse(o)?);
                }
                [k, o, types] => {
                    let kind = match *k {
                        "scalar" => Kind::Scalar,
                        "column" => Kind::Column,
                        "other" => Kind::Other,
                        _ => return Err(bad()),
                    };
                    st.objects.insert(
                        Oid::parse(o)?,
                        (kind, types.split('|').map(str::to_string).collect()),
                    );
                }
                _ => return Err(bad()),
            }
        }
        Ok(st)
    }
}

/// How a walk differs from a record.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    /// In the record, not in the walk.
    pub missing: Vec<Oid>,
    /// In the walk, not in the record.
    pub extra: Vec<Oid>,
    /// In both with other types: the object, the record's and the walk's.
    pub types: Vec<(Oid, String, String)>,
}

/// Compares a walk (`live`) with a record, leaving out `ignore`'s subtrees.
pub fn compare(record: &Structure, live: &Structure, ignore: &[Oid]) -> Diff {
    let skip = |o: &Oid| ignore.iter().any(|i| o.starts_with(i.arcs()));
    let mut d = Diff::default();
    let join = |t: &BTreeSet<String>| t.iter().cloned().collect::<Vec<_>>().join("|");
    for (o, (_, t)) in &record.objects {
        if skip(o) {
            continue;
        }
        match live.objects.get(o) {
            None => d.missing.push(o.clone()),
            Some((_, lt)) if lt != t => d.types.push((o.clone(), join(t), join(lt))),
            Some(_) => {}
        }
    }
    for o in live.objects.keys() {
        if !skip(o) && !record.objects.contains_key(o) {
            d.extra.push(o.clone());
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(s: &str) -> Oid {
        Oid::parse(s).unwrap()
    }

    fn walk() -> Vec<(Oid, Value)> {
        vec![
            (o("1.3.6.1.2.1.1.1.0"), Value::OctetString(b"x".to_vec())),
            (o("1.3.6.1.2.1.2.2.1.1.1"), Value::Integer(1)),
            (o("1.3.6.1.2.1.2.2.1.1.2"), Value::Integer(2)),
            (
                o("1.3.6.1.2.1.6.13.1.1.0.0.0.0.22.0.0.0.0.0"),
                Value::Integer(2),
            ),
            (o("1.3.6.1.4.1.32473.400.1.5"), Value::Gauge32(5)),
        ]
    }

    #[test]
    fn classifies_and_round_trips() {
        let mut s = Structure::default();
        s.add(&walk());
        let keys: Vec<String> = s.objects.keys().map(Oid::to_string).collect();
        assert_eq!(
            keys,
            [
                "1.3.6.1.2.1.1.1",
                "1.3.6.1.2.1.2.2.1.1",
                "1.3.6.1.2.1.6.13.1.1",
                "1.3.6.1.4.1.32473.400.1"
            ]
        );
        assert_eq!(s.objects[&o("1.3.6.1.2.1.6.13.1.1")].0, Kind::Column);
        let text = s.to_text("root 1.3.6.1");
        assert_eq!(Structure::parse(&text).unwrap(), s);
        assert!(Structure::parse("frob 1.3 x").is_err());
    }

    #[test]
    fn compares() {
        let mut rec = Structure::default();
        rec.add(&walk());
        let mut live = Structure::default();
        let mut w = walk();
        w[0].1 = Value::Integer(1);
        w.remove(1);
        w.remove(1);
        w.push((o("1.3.6.1.2.1.25.1.1.0"), Value::TimeTicks(1)));
        live.add(&w);
        let d = compare(&rec, &live, &[o("1.3.6.1.4.1")]);
        assert_eq!(d.missing, [o("1.3.6.1.2.1.2.2.1.1")]);
        assert_eq!(d.extra, [o("1.3.6.1.2.1.25.1.1")]);
        assert_eq!(d.types.len(), 1);
        // A record's own entries classify the live walk.
        let mut e = Structure::default();
        e.entries.insert(o("1.3.6.1.4.1.32473.400.2.1"));
        assert_eq!(
            e.classify(&o("1.3.6.1.4.1.32473.400.2.1.3.7.7")),
            (Kind::Column, o("1.3.6.1.4.1.32473.400.2.1.3"))
        );
    }
}
