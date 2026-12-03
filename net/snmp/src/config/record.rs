// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `QUSRSYS/QATOSCFG`'s records (`snmpcfg` version 1, docs/SNMP.md
//! §3.1): IBM's layout (`SNMPTYPE` CHAR 1, `SNMPKEY1` CHAR 266,
//! `SNMPDATA` CHAR 33) with QS/400's bytes inside. Each item (the
//! attributes, a community, a user, a rule) is a body of tagged values
//! cut into 32-byte chunks, one record per chunk, numbered in the key.
//!
//! ```text
//! SNMPTYPE  0      1    item type, CCSID 37 digit: F1 attributes, F2 community,
//!                       F3 user, F4 VACM rule
//! SNMPKEY1  1      1    format version, 0x01
//!           2      2    sequence of the record within its item, u16 BE, from 0
//!           4      2    name length in bytes, u16 BE
//!           6      1    flags: 0x01 the community is translated to ASCII
//!           7    256    name, CCSID 37, blank (0x40) padded
//!         263      4    reserved, 0x00
//! SNMPDATA 267     1    chunk length, 0 to 32
//!         268     32    chunk, 0x00 padded
//! ```
//!
//! The body is tag (u8), length (u16 BE), value, repeated; the tags of
//! each type are listed in docs/SNMP.md. Unknown tags are skipped, so
//! a later version may add values.

use thiserror::Error;

use super::attrs::{AddInfo, Attributes, Contact, Description, LocalTrapManager, TrapManager};
use super::community::{ComAccess, Community, Manager};
use super::rule::{Object, Rule, RuleAccess, Views};
use super::user::{KeyType, SealedKeys, User};
use super::{Config, Inherit};
use crate::oid::Oid;

/// A record's length.
pub const RECORD_LEN: usize = 300;
/// `SNMPKEY1`'s length.
pub const KEY_LEN: usize = 266;
/// `SNMPDATA`'s length.
pub const DATA_LEN: usize = 33;
/// The body bytes one record carries.
pub const CHUNK: usize = 32;
/// The longest name, in bytes.
pub const NAME_LEN: usize = 256;
/// The format version.
pub const VERSION: u8 = 1;

const KEY: usize = 1;
const DATA: usize = KEY + KEY_LEN;
const NAME_AT: usize = KEY + 6;

/// The item types (`SNMPTYPE`, CCSID 37 digits).
pub mod kind {
    /// The attributes.
    pub const ATTRS: u8 = 0xF1;
    /// A community.
    pub const COMMUNITY: u8 = 0xF2;
    /// An SNMP v3 user.
    pub const USER: u8 = 0xF3;
    /// A VACM rule.
    pub const RULE: u8 = 0xF4;
}

/// Why records do not make a configuration.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RecordError {
    /// A record is not 300 bytes.
    #[error("a configuration record is {0} bytes, not 300")]
    Length(usize),
    /// An item's records do not run 0, 1, 2 ... without a gap.
    #[error("the records of {0} are not complete")]
    Sequence(String),
    /// A body is cut short or holds a value of the wrong size.
    #[error("the record of {0} is damaged")]
    Body(String),
    /// A name does not fit or has a character CCSID 37 lacks.
    #[error("the name {0} cannot be kept")]
    Name(String),
    /// An item holds more than 65535 records.
    #[error("{0} is too large to keep")]
    TooLarge(String),
}

/// The byte each value of an enumeration is kept as: its place in its
/// table here (frozen with the format).
mod codes {
    use super::super::Access as A;
    use super::super::Inherit as I;
    use super::super::attrs::{AddInfo as D, TrapKind as T, V3Mode as V};
    use super::super::user::{AuthProtocol as P, PrivProtocol as R, StorageType as S};

    pub const INHERIT: &[I] = &[I::SnmpAttr, I::Yes, I::No];
    pub const ACCESS: &[A] = &[A::Read, A::Write, A::None];
    pub const V3: &[V] = &[V::No, V::Yes, V::V3Only, V::V3Agent];
    pub const ADD: &[D] = &[D::AspNbr, D::Sysd];
    pub const TRAP: &[T] = &[T::TrapV1, T::TrapV3, T::InformV3];
    pub const AUTH: &[P] = &[
        P::None,
        P::HmacMd5,
        P::HmacSha,
        P::HmacSha256,
        P::HmacSha512,
    ];
    pub const PRIV: &[R] = &[R::None, R::CbcDes, R::CfbAes];
    pub const STORAGE: &[S] = &[S::NonVolatile, S::Permanent, S::ReadOnly];
    /// A community's `OBJACC(*SNMPATR)`.
    pub const SNMPATR: u8 = 0xFF;

    /// `v`'s byte.
    pub fn of<X: PartialEq>(table: &[X], v: &X) -> u8 {
        let i = table.iter().position(|x| x == v).unwrap_or(0);
        u8::try_from(i).unwrap_or(0)
    }

    /// The value of byte `c`.
    pub fn at<X: Copy>(table: &[X], c: u8) -> Option<X> {
        table.get(usize::from(c)).copied()
    }
}

// ---- writing

struct Body(Vec<u8>);

impl Body {
    fn put(&mut self, tag: u8, v: &[u8]) {
        let len = u16::try_from(v.len()).unwrap_or(u16::MAX);
        self.0.push(tag);
        self.0.extend_from_slice(&len.to_be_bytes());
        self.0.extend_from_slice(&v[..usize::from(len)]);
    }
    fn byte(&mut self, tag: u8, b: u8) {
        self.put(tag, &[b]);
    }
    fn u16(&mut self, tag: u8, n: u16) {
        self.put(tag, &n.to_be_bytes());
    }
    fn u32(&mut self, tag: u8, n: u32) {
        self.put(tag, &n.to_be_bytes());
    }
}

/// Strings inside a value: u16 length, UTF-8; `0xFFFF` for none.
fn strs(parts: &[Option<&str>]) -> Vec<u8> {
    let mut v = Vec::new();
    for p in parts {
        match p {
            Some(s) => {
                let b = &s.as_bytes()[..s.len().min(0xFFFE)];
                v.extend_from_slice(&u16::try_from(b.len()).unwrap_or(0).to_be_bytes());
                v.extend_from_slice(b);
            }
            None => v.extend_from_slice(&[0xFF, 0xFF]),
        }
    }
    v
}

fn inherit(i: Inherit) -> u8 {
    codes::of(codes::INHERIT, &i)
}

fn attrs_body(a: &Attributes) -> Vec<u8> {
    let mut b = Body(Vec::new());
    let text = |kind: u8, t: &str| {
        let mut v = vec![kind];
        v.extend_from_slice(t.as_bytes());
        v
    };
    b.put(
        1,
        &match &a.sysd {
            Description::None => text(0, ""),
            Description::SysGen => text(1, ""),
            Description::Text(t) => text(2, t),
        },
    );
    for (tag, c) in [(2, &a.contact), (3, &a.location)] {
        b.put(
            tag,
            &match c {
                Contact::None => text(0, ""),
                Contact::CntInf => text(1, ""),
                Contact::Text(t) => text(2, t),
            },
        );
    }
    let flags = u8::from(a.auth_traps)
        | u8::from(a.autostart) << 1
        | u8::from(a.log_set) << 2
        | u8::from(a.log_get) << 3
        | u8::from(a.log_trap) << 4
        | u8::from(a.allow_dup_ids) << 5;
    b.byte(4, flags);
    b.byte(5, codes::of(codes::ACCESS, &a.access));
    b.byte(6, codes::of(codes::V3, &a.v3));
    b.u16(7, a.default_timeout);
    b.u16(8, a.max_timeout);
    b.u16(9, a.stats_interval);
    if let Some(id) = &a.engine_id {
        b.put(10, id);
    }
    b.u32(11, a.engine_boots);
    let mut blk = a.block_size.0.to_be_bytes().to_vec();
    blk.extend_from_slice(&a.block_size.1.to_be_bytes());
    b.put(12, &blk);
    let add: Vec<u8> = a
        .additional
        .iter()
        .map(|x| codes::of(codes::ADD, x))
        .collect();
    b.put(13, &add);
    for t in &a.trap_managers {
        let mut v = vec![codes::of(codes::TRAP, &t.kind), u8::from(t.ascii)];
        v.extend(strs(&[Some(&t.address), Some(&t.mask), Some(&t.name)]));
        b.put(14, &v);
    }
    let l = &a.local_trap_manager;
    let mut v = vec![u8::from(l.start), u8::from(l.forward)];
    v.extend(strs(&[l.user.as_deref(), l.inform_address.as_deref()]));
    b.put(15, &v);
    b.put(16, &a.change.to_be_bytes());
    b.0
}

fn community_body(c: &Community) -> Vec<u8> {
    let mut b = Body(Vec::new());
    b.byte(
        1,
        match c.access {
            ComAccess::SnmpAttr => codes::SNMPATR,
            ComAccess::Own(a) => codes::of(codes::ACCESS, &a),
        },
    );
    b.byte(2, inherit(c.log_set));
    b.byte(3, inherit(c.log_get));
    for m in &c.managers {
        b.put(4, &strs(&[Some(&m.address), Some(&m.mask)]));
    }
    b.0
}

fn user_body(u: &User) -> Vec<u8> {
    let mut b = Body(Vec::new());
    b.byte(1, codes::of(codes::AUTH, &u.auth));
    b.byte(2, codes::of(codes::PRIV, &u.privacy));
    b.byte(3, u8::from(u.key_type == KeyType::NonLocalized));
    b.byte(4, codes::of(codes::STORAGE, &u.storage));
    b.byte(5, inherit(u.log_set));
    b.byte(6, inherit(u.log_get));
    b.u32(7, u.keys.generation);
    b.put(8, &u.keys.engine_id);
    b.put(9, &u.keys.auth);
    b.put(10, &u.keys.privacy);
    b.0
}

fn rule_body(r: &Rule) -> Vec<u8> {
    let mut b = Body(Vec::new());
    b.byte(1, u8::from(r.access == RuleAccess::Exclude));
    b.byte(
        2,
        u8::from(r.views.read) | u8::from(r.views.write) << 1 | u8::from(r.views.notify) << 2,
    );
    for o in &r.objects {
        let v = match o {
            Object::Special(s) => {
                let mut v = vec![0];
                v.extend_from_slice(s.as_bytes());
                v
            }
            Object::Id(oid) => {
                let mut v = vec![1];
                for a in oid.arcs() {
                    v.extend_from_slice(&a.to_be_bytes());
                }
                v
            }
        };
        b.put(3, &v);
    }
    for u in &r.users {
        b.put(4, u.as_bytes());
    }
    b.0
}

/// One item's records.
fn item(kind: u8, name: &str, flags: u8, body: &[u8]) -> Result<Vec<Vec<u8>>, RecordError> {
    let ename = ccsid::to_ebcdic(name).map_err(|_| RecordError::Name(name.to_string()))?;
    if ename.len() > NAME_LEN {
        return Err(RecordError::Name(name.to_string()));
    }
    let chunks: Vec<&[u8]> = if body.is_empty() {
        vec![&[]]
    } else {
        body.chunks(CHUNK).collect()
    };
    if chunks.len() > usize::from(u16::MAX) {
        return Err(RecordError::TooLarge(name.to_string()));
    }
    let mut out = Vec::with_capacity(chunks.len());
    for (seq, c) in chunks.into_iter().enumerate() {
        let mut r = vec![0u8; RECORD_LEN];
        r[0] = kind;
        r[KEY] = VERSION;
        let seq = u16::try_from(seq).unwrap_or(u16::MAX);
        r[KEY + 1..KEY + 3].copy_from_slice(&seq.to_be_bytes());
        let len = u16::try_from(ename.len()).unwrap_or(0);
        r[KEY + 3..KEY + 5].copy_from_slice(&len.to_be_bytes());
        r[KEY + 5] = flags;
        r[NAME_AT..NAME_AT + NAME_LEN].fill(0x40);
        r[NAME_AT..NAME_AT + ename.len()].copy_from_slice(&ename);
        r[DATA] = u8::try_from(c.len()).unwrap_or(0);
        r[DATA + 1..DATA + 1 + c.len()].copy_from_slice(c);
        out.push(r);
    }
    Ok(out)
}

/// The configuration as records: the attributes, then the communities,
/// the users and the rules in their order.
///
/// # Errors
/// A name CCSID 37 cannot hold, or an item too large.
pub fn encode(cfg: &Config) -> Result<Vec<Vec<u8>>, RecordError> {
    let mut out = item(kind::ATTRS, "", 0, &attrs_body(&cfg.attrs))?;
    for c in &cfg.communities {
        out.extend(item(
            kind::COMMUNITY,
            &c.name,
            u8::from(c.ascii),
            &community_body(c),
        )?);
    }
    for u in &cfg.users {
        out.extend(item(kind::USER, &u.name, 0, &user_body(u))?);
    }
    for r in &cfg.rules {
        out.extend(item(kind::RULE, &r.name, 0, &rule_body(r))?);
    }
    Ok(out)
}

// ---- reading

/// The values of a body by tag, in order.
fn values<'a>(body: &'a [u8], what: &str) -> Result<Vec<(u8, &'a [u8])>, RecordError> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < body.len() {
        let bad = || RecordError::Body(what.to_string());
        let tag = body[i];
        let len = body.get(i + 1..i + 3).ok_or_else(bad)?;
        let len = usize::from(u16::from_be_bytes([len[0], len[1]]));
        let v = body.get(i + 3..i + 3 + len).ok_or_else(bad)?;
        out.push((tag, v));
        i += 3 + len;
    }
    Ok(out)
}

struct Reader<'a> {
    what: &'a str,
}

impl Reader<'_> {
    fn bad(&self) -> RecordError {
        RecordError::Body(self.what.to_string())
    }
    fn byte(&self, v: &[u8]) -> Result<u8, RecordError> {
        match v {
            [b] => Ok(*b),
            _ => Err(self.bad()),
        }
    }
    fn u16(&self, v: &[u8]) -> Result<u16, RecordError> {
        <[u8; 2]>::try_from(v)
            .map(u16::from_be_bytes)
            .map_err(|_| self.bad())
    }
    fn u32(&self, v: &[u8]) -> Result<u32, RecordError> {
        <[u8; 4]>::try_from(v)
            .map(u32::from_be_bytes)
            .map_err(|_| self.bad())
    }
    fn text(&self, v: &[u8]) -> Result<String, RecordError> {
        String::from_utf8(v.to_vec()).map_err(|_| self.bad())
    }
    fn inherit(&self, v: &[u8]) -> Result<Inherit, RecordError> {
        codes::at(codes::INHERIT, self.byte(v)?).ok_or_else(|| self.bad())
    }
    /// Length-prefixed strings.
    fn strs(&self, mut v: &[u8], n: usize) -> Result<Vec<Option<String>>, RecordError> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let len = self.u16(v.get(..2).ok_or_else(|| self.bad())?)?;
            v = &v[2..];
            if len == 0xFFFF {
                out.push(None);
                continue;
            }
            let s = v.get(..usize::from(len)).ok_or_else(|| self.bad())?;
            out.push(Some(self.text(s)?));
            v = &v[usize::from(len)..];
        }
        Ok(out)
    }
    fn str2(&self, v: &[u8], n: usize) -> Result<Vec<String>, RecordError> {
        Ok(self
            .strs(v, n)?
            .into_iter()
            .map(Option::unwrap_or_default)
            .collect())
    }
}

fn attrs_of(body: &[u8]) -> Result<Attributes, RecordError> {
    let r = Reader {
        what: "the attributes",
    };
    let mut a = Attributes::default();
    for (tag, v) in values(body, r.what)? {
        match tag {
            1 => {
                let (k, t) = v.split_first().ok_or_else(|| r.bad())?;
                a.sysd = match k {
                    0 => Description::None,
                    1 => Description::SysGen,
                    _ => Description::Text(r.text(t)?),
                };
            }
            2 | 3 => {
                let (k, t) = v.split_first().ok_or_else(|| r.bad())?;
                let c = match k {
                    0 => Contact::None,
                    1 => Contact::CntInf,
                    _ => Contact::Text(r.text(t)?),
                };
                if tag == 2 {
                    a.contact = c;
                } else {
                    a.location = c;
                }
            }
            4 => {
                let f = r.byte(v)?;
                a.auth_traps = f & 1 != 0;
                a.autostart = f & 2 != 0;
                a.log_set = f & 4 != 0;
                a.log_get = f & 8 != 0;
                a.log_trap = f & 0x10 != 0;
                a.allow_dup_ids = f & 0x20 != 0;
            }
            5 => a.access = codes::at(codes::ACCESS, r.byte(v)?).ok_or_else(|| r.bad())?,
            6 => a.v3 = codes::at(codes::V3, r.byte(v)?).ok_or_else(|| r.bad())?,
            7 => a.default_timeout = r.u16(v)?,
            8 => a.max_timeout = r.u16(v)?,
            9 => a.stats_interval = r.u16(v)?,
            10 => a.engine_id = Some(v.to_vec()),
            11 => a.engine_boots = r.u32(v)?,
            12 => {
                let (p, d) = v.split_at_checked(4).ok_or_else(|| r.bad())?;
                a.block_size = (r.u32(p)?, r.u32(d)?);
            }
            13 => {
                a.additional = v
                    .iter()
                    .map(|c| codes::at(codes::ADD, *c).ok_or_else(|| r.bad()))
                    .collect::<Result<Vec<AddInfo>, _>>()?;
            }
            14 => {
                let [k, ascii, rest @ ..] = v else {
                    return Err(r.bad());
                };
                let s = r.str2(rest, 3)?;
                a.trap_managers.push(TrapManager {
                    address: s[0].clone(),
                    mask: s[1].clone(),
                    name: s[2].clone(),
                    ascii: *ascii != 0,
                    kind: codes::at(codes::TRAP, *k).ok_or_else(|| r.bad())?,
                });
            }
            15 => {
                let [start, fwd, rest @ ..] = v else {
                    return Err(r.bad());
                };
                let mut s = r.strs(rest, 2)?.into_iter();
                a.local_trap_manager = LocalTrapManager {
                    start: *start != 0,
                    forward: *fwd != 0,
                    user: s.next().flatten(),
                    inform_address: s.next().flatten(),
                };
            }
            16 => {
                a.change = <[u8; 8]>::try_from(v)
                    .map(u64::from_be_bytes)
                    .map_err(|_| r.bad())?;
            }
            _ => {}
        }
    }
    Ok(a)
}

fn community_of(name: &str, flags: u8, body: &[u8]) -> Result<Community, RecordError> {
    let what = format!("community {name}");
    let r = Reader { what: &what };
    let mut c = Community::new(name, flags & 1 != 0);
    for (tag, v) in values(body, &what)? {
        match tag {
            1 => {
                let b = r.byte(v)?;
                c.access = if b == codes::SNMPATR {
                    ComAccess::SnmpAttr
                } else {
                    ComAccess::Own(codes::at(codes::ACCESS, b).ok_or_else(|| r.bad())?)
                };
            }
            2 => c.log_set = r.inherit(v)?,
            3 => c.log_get = r.inherit(v)?,
            4 => {
                let s = r.str2(v, 2)?;
                c.managers.push(Manager {
                    address: s[0].clone(),
                    mask: s[1].clone(),
                });
            }
            _ => {}
        }
    }
    Ok(c)
}

fn user_of(name: &str, body: &[u8]) -> Result<User, RecordError> {
    let what = format!("user {name}");
    let r = Reader { what: &what };
    let mut u = User::new(name);
    u.keys = SealedKeys::default();
    for (tag, v) in values(body, &what)? {
        match tag {
            1 => u.auth = codes::at(codes::AUTH, r.byte(v)?).ok_or_else(|| r.bad())?,
            2 => u.privacy = codes::at(codes::PRIV, r.byte(v)?).ok_or_else(|| r.bad())?,
            3 => {
                u.key_type = if r.byte(v)? == 0 {
                    KeyType::Localized
                } else {
                    KeyType::NonLocalized
                };
            }
            4 => u.storage = codes::at(codes::STORAGE, r.byte(v)?).ok_or_else(|| r.bad())?,
            5 => u.log_set = r.inherit(v)?,
            6 => u.log_get = r.inherit(v)?,
            7 => u.keys.generation = r.u32(v)?,
            8 => u.keys.engine_id = v.to_vec(),
            9 => u.keys.auth = v.to_vec(),
            10 => u.keys.privacy = v.to_vec(),
            _ => {}
        }
    }
    Ok(u)
}

fn rule_of(name: &str, body: &[u8]) -> Result<Rule, RecordError> {
    let what = format!("rule {name}");
    let r = Reader { what: &what };
    let mut x = Rule::new(name);
    for (tag, v) in values(body, &what)? {
        match tag {
            1 => {
                x.access = if r.byte(v)? == 0 {
                    RuleAccess::Include
                } else {
                    RuleAccess::Exclude
                };
            }
            2 => {
                let b = r.byte(v)?;
                if b == 0 || b > 7 {
                    return Err(r.bad());
                }
                x.views = Views {
                    read: b & 1 != 0,
                    write: b & 2 != 0,
                    notify: b & 4 != 0,
                };
            }
            3 => {
                let (k, rest) = v.split_first().ok_or_else(|| r.bad())?;
                x.objects.push(if *k == 0 {
                    Object::Special(r.text(rest)?)
                } else {
                    if rest.len() % 4 != 0 {
                        return Err(r.bad());
                    }
                    let arcs = rest
                        .chunks(4)
                        .map(|c| u32::from_be_bytes([c[0], c[1], c[2], c[3]]))
                        .collect();
                    Object::Id(Oid::new(arcs).map_err(|_| r.bad())?)
                });
            }
            4 => x.users.push(r.text(v)?),
            _ => {}
        }
    }
    Ok(x)
}

/// One item gathered from its records.
struct Gathered {
    kind: u8,
    name: String,
    flags: u8,
    parts: Vec<(u16, Vec<u8>)>,
}

/// The configuration from records, in file order. Records of another
/// format (not version 1: IBM's, from a restored library) are left
/// out; with no attributes record the shipped attributes stand.
///
/// # Errors
/// A record of the wrong length, an item with missing records, or a
/// damaged body.
pub fn decode(records: &[Vec<u8>]) -> Result<Config, RecordError> {
    let mut items: Vec<Gathered> = Vec::new();
    for rec in records {
        if rec.len() != RECORD_LEN {
            return Err(RecordError::Length(rec.len()));
        }
        let k = rec[0];
        if rec[KEY] != VERSION
            || ![kind::ATTRS, kind::COMMUNITY, kind::USER, kind::RULE].contains(&k)
        {
            continue;
        }
        let seq = u16::from_be_bytes([rec[KEY + 1], rec[KEY + 2]]);
        let len = usize::from(u16::from_be_bytes([rec[KEY + 3], rec[KEY + 4]])).min(NAME_LEN);
        let flags = rec[KEY + 5];
        let name = ccsid::from_ebcdic(&rec[NAME_AT..NAME_AT + len]);
        let clen = usize::from(rec[DATA]).min(CHUNK);
        let chunk = rec[DATA + 1..DATA + 1 + clen].to_vec();
        match items
            .iter_mut()
            .find(|g| g.kind == k && g.name == name && g.flags == flags)
        {
            Some(g) => g.parts.push((seq, chunk)),
            None => items.push(Gathered {
                kind: k,
                name,
                flags,
                parts: vec![(seq, chunk)],
            }),
        }
    }
    let mut cfg = Config {
        attrs: Attributes::default(),
        communities: Vec::new(),
        users: Vec::new(),
        rules: Vec::new(),
    };
    for mut g in items {
        g.parts.sort_by_key(|(s, _)| *s);
        if g.parts
            .iter()
            .enumerate()
            .any(|(i, (s, _))| usize::from(*s) != i)
        {
            return Err(RecordError::Sequence(g.name));
        }
        let body: Vec<u8> = g.parts.into_iter().flat_map(|(_, c)| c).collect();
        match g.kind {
            kind::ATTRS => cfg.attrs = attrs_of(&body)?,
            kind::COMMUNITY => cfg.communities.push(community_of(&g.name, g.flags, &body)?),
            kind::USER => cfg.users.push(user_of(&g.name, &body)?),
            _ => cfg.rules.push(rule_of(&g.name, &body)?),
        }
    }
    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::super::Access;
    use super::super::attrs::{TrapKind, V3Mode};
    use super::super::user::StorageType;
    use super::*;

    fn full() -> Config {
        let mut cfg = Config::default();
        cfg.attrs.sysd = Description::Text("QS/400 test box".into());
        cfg.attrs.contact = Contact::CntInf;
        cfg.attrs.location = Contact::Text("Rack 4".into());
        cfg.attrs.log_get = true;
        cfg.attrs.allow_dup_ids = true;
        cfg.attrs.v3 = V3Mode::V3Only;
        cfg.attrs.engine_id = Some(vec![0x80, 0, 0x7E, 0xD9, 4, 1, 2]);
        cfg.attrs.engine_boots = 63;
        cfg.attrs.block_size = (65536, 4096);
        cfg.attrs.additional = vec![AddInfo::Sysd, AddInfo::AspNbr];
        cfg.attrs.change = 9;
        cfg.attrs.trap_managers = (0..40)
            .map(|i| TrapManager {
                address: format!("10.0.{i}.1"),
                mask: "255.255.255.255".into(),
                name: "x".repeat(200),
                ascii: i % 2 == 0,
                kind: TrapKind::InformV3,
            })
            .collect();
        cfg.attrs.local_trap_manager = LocalTrapManager {
            start: true,
            forward: false,
            user: Some("trapper".into()),
            inform_address: None,
        };
        let mut c = Community::new(&"Q".repeat(255), false);
        c.access = ComAccess::Own(Access::Write);
        c.log_set = Inherit::Yes;
        c.managers = (0..300)
            .map(|i| Manager {
                address: format!("fd00::{i:x}"),
                mask: "128".into(),
            })
            .collect();
        cfg.communities.push(c);
        cfg.communities.push(Community::new("public", false));
        let mut u = User::new("monitor");
        u.key_type = KeyType::Localized;
        u.storage = StorageType::ReadOnly;
        u.keys = SealedKeys {
            generation: 3,
            engine_id: vec![1, 2, 3, 4, 5],
            auth: vec![7; 48],
            privacy: vec![9; 44],
        };
        cfg.users.push(u);
        let mut r = Rule::new("NOTCP");
        r.access = RuleAccess::Exclude;
        r.views = Views::parse(&["*READ"]).unwrap();
        r.objects = vec![
            Object::parse("*TCP").unwrap(),
            Object::parse("1.3.6.1.4.1.32473.400").unwrap(),
        ];
        r.users = vec!["monitor".into()];
        cfg.rules.push(r);
        cfg
    }

    #[test]
    fn round_trip() {
        let cfg = full();
        let recs = encode(&cfg).unwrap();
        assert!(recs.iter().all(|r| r.len() == RECORD_LEN));
        assert_eq!(decode(&recs).unwrap(), cfg);
        let shipped = Config::default();
        assert_eq!(decode(&encode(&shipped).unwrap()).unwrap(), shipped);
    }

    #[test]
    fn the_shipped_records() {
        let recs = encode(&Config::default()).unwrap();
        // The attributes in three records, the community `public` in one.
        assert_eq!(recs.len(), 4);
        assert_eq!(recs[0][0], kind::ATTRS);
        let p = &recs[recs.len() - 1];
        assert_eq!(p[0], kind::COMMUNITY);
        assert_eq!(p[1], VERSION);
        assert_eq!(&p[2..4], &[0, 0]);
        assert_eq!(&p[4..6], &[0, 6]);
        assert_eq!(p[6], 1);
        assert_eq!(&p[7..13], &ccsid::to_ebcdic("public").unwrap()[..]);
        assert!(p[13..263].iter().all(|b| *b == 0x40));
        assert_eq!(p[267], 12);
        // OBJACC(*READ), LOGSET and LOGGET *SNMPATR.
        assert_eq!(&p[268..280], &[1, 0, 1, 0, 2, 0, 1, 0, 3, 0, 1, 0]);
    }

    #[test]
    fn damage_is_reported_and_foreign_records_skipped() {
        let mut recs = encode(&full()).unwrap();
        let ibm = {
            let mut r = vec![0u8; RECORD_LEN];
            r[0] = 0xF5;
            r
        };
        recs.push(ibm);
        assert!(decode(&recs).is_ok());
        recs.remove(1);
        assert!(matches!(decode(&recs), Err(RecordError::Sequence(_))));
        assert_eq!(decode(&[vec![0; 12]]).unwrap_err(), RecordError::Length(12));
        assert!(matches!(
            encode(&Config {
                communities: vec![Community::new("\u{4e2d}", false)],
                ..Config::default()
            }),
            Err(RecordError::Name(_))
        ));
    }
}
