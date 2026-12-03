// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The fixture agent on the loopback (`snmp::agent::testing`), a source
//! that knows its users' passwords, and a job with storage to build
//! `snmppdu`s in.

#![allow(dead_code, clippy::many_single_char_names)]

use std::collections::HashMap;
use std::net::SocketAddr;
use std::rc::Rc;

use mi::{FatPtr, Job};
use snmp::agent::testing::{Running, config};
use snmp::usm::key::{localize, password_to_key};
use snmp::usm::{AuthProtocol, PrivProtocol};
use snmpmgr::{Allowed, Source, UserAnswer, UserKeys};

/// The fixture's agent on 127.0.0.1.
pub fn agent() -> (Running, SocketAddr) {
    let r = Running::start(config(), None, 0);
    let a = r.addr;
    (r, a)
}

/// A user the source knows.
#[derive(Clone)]
pub enum Known {
    /// From passwords (`KEYTYPE(*NONLOCALIZED)`).
    Passwords(
        Option<(AuthProtocol, &'static str)>,
        Option<(PrivProtocol, &'static str)>,
    ),
    /// Given localized (`KEYTYPE(*LOCALIZED)`).
    Localized,
}

/// A source over the fixture's users.
pub struct Fixture {
    /// The versions allowed.
    pub allowed: Allowed,
    /// The users.
    pub users: HashMap<String, Known>,
}

impl Fixture {
    /// Both versions, the fixture's `reader`, `writer`, `nopriv` and
    /// `noauth`, and a localized `local`.
    pub fn new() -> Self {
        let mut users = HashMap::new();
        users.insert(
            "reader".into(),
            Known::Passwords(
                Some((AuthProtocol::Sha1, "readerauth")),
                Some((PrivProtocol::Aes128, "readerpriv")),
            ),
        );
        users.insert(
            "writer".into(),
            Known::Passwords(Some((AuthProtocol::Sha1, "writerauth")), None),
        );
        users.insert(
            "nopriv".into(),
            Known::Passwords(Some((AuthProtocol::Md5, "noprivauth")), None),
        );
        users.insert("noauth".into(), Known::Passwords(None, None));
        users.insert("local".into(), Known::Localized);
        Self {
            allowed: Allowed { v1: true, v3: true },
            users,
        }
    }

    /// Installs it for this thread.
    pub fn set(self) {
        snmpmgr::set_source(Some(Rc::new(self)));
    }
}

impl Source for Fixture {
    fn allowed(&self) -> Result<Allowed, String> {
        Ok(self.allowed)
    }

    fn user(&self, name: &str, engine_id: &[u8]) -> UserAnswer {
        match self.users.get(name) {
            None => UserAnswer::Unknown,
            Some(Known::Localized) => UserAnswer::Localized,
            Some(Known::Passwords(a, p)) => {
                let auth = a.map(|(ap, pw)| {
                    let ku = password_to_key(ap, pw.as_bytes()).unwrap();
                    (ap, localize(ap, &ku, engine_id))
                });
                let privacy = p.map(|(pp, pw)| {
                    let ap = a.unwrap().0;
                    let ku = password_to_key(ap, pw.as_bytes()).unwrap();
                    (pp, localize(ap, &ku, engine_id))
                });
                UserAnswer::Keys(UserKeys { auth, privacy })
            }
        }
    }
}

/// A job and the storage made for it.
pub struct T {
    /// The job.
    pub job: Box<Job>,
    keep: Vec<Box<[u8]>>,
}

/// One binding built: its `varBind`, OID and value storage.
#[derive(Clone, Copy, Debug)]
pub struct Bind {
    /// The `varBind`.
    pub at: u128,
    /// The OID text's storage.
    pub oid: u128,
    /// The value's storage.
    pub val: u128,
}

impl T {
    /// A job with the procedures.
    pub fn new() -> Self {
        let mut job = Job::boxed(Box::new(mi::MemSource::default()));
        snmpmgr::install(&mut job);
        Self {
            job,
            keep: Vec::new(),
        }
    }

    /// The job.
    pub fn j(&mut self) -> &mut Job {
        &mut self.job
    }

    /// `n` zero bytes; their pointer.
    pub fn buf(&mut self, n: usize) -> u128 {
        let b = vec![0u8; n.max(1)].into_boxed_slice();
        let p = self
            .job
            .spaces
            .add_region(b.as_ptr() as u64, b.len() as u64);
        self.keep.push(b);
        u128::from_le_bytes(p.to_bytes())
    }

    /// `n` bytes behind a pointer.
    pub fn view(&self, p: u128, n: usize) -> &'static mut [u8] {
        let (at, _) = self
            .job
            .spaces
            .extent(FatPtr::from_bytes(&p.to_le_bytes()))
            .unwrap();
        mi::storage::view(at, n)
    }

    /// Bytes; their pointer.
    pub fn bytes(&mut self, b: &[u8]) -> u128 {
        let p = self.buf(b.len());
        self.view(p, b.len()).copy_from_slice(b);
        p
    }

    /// A NUL-terminated EBCDIC (CCSID 37) string.
    pub fn s(&mut self, t: &str) -> u128 {
        let mut b = ccsid::to_ebcdic(t).unwrap();
        b.push(0);
        self.bytes(&b)
    }

    /// A pointer stored at `p + off`.
    pub fn put_ptr(&self, p: u128, off: usize, v: u128) {
        self.view(p, off + 16)[off..].copy_from_slice(&v.to_le_bytes());
    }

    /// The pointer at `p + off`.
    pub fn ptr(&self, p: u128, off: usize) -> u128 {
        u128::from_le_bytes(self.view(p, off + 16)[off..].try_into().unwrap())
    }

    /// The `int` at `p + off`.
    pub fn int(&self, p: u128, off: usize) -> i32 {
        i32::from_be_bytes(self.view(p, off + 4)[off..].try_into().unwrap())
    }

    /// A PDU of `kind` with `a` and `b` (status and index, or a bulk's
    /// counts) over bindings `(oid, asn_type, value)`: a value of `None`
    /// gets `cap` bytes to receive into.
    pub fn pdu(
        &mut self,
        kind: u8,
        a: i32,
        b: i32,
        binds: &[(&str, u8, Option<Vec<u8>>)],
        cap: usize,
    ) -> (u128, Vec<Bind>) {
        let p = self.buf(32);
        let h = self.view(p, 32);
        h[0] = kind;
        h[4..8].copy_from_slice(&a.to_be_bytes());
        h[8..12].copy_from_slice(&b.to_be_bytes());
        let mut out: Vec<Bind> = Vec::new();
        for (oid, asn, val) in binds {
            let vb = self.buf(64);
            let o = self.buf(1501);
            let t = ccsid::to_ebcdic(oid).unwrap();
            self.view(o, t.len()).copy_from_slice(&t);
            let (v, len) = match val {
                Some(bytes) => (self.bytes(bytes), bytes.len()),
                None => (self.buf(cap), cap),
            };
            self.put_ptr(vb, 16, o);
            self.view(vb, 64)[32] = *asn;
            self.view(vb, 64)[36..40].copy_from_slice(&i32::try_from(len).unwrap().to_be_bytes());
            self.put_ptr(vb, 48, v);
            match out.last() {
                Some(prev) => self.put_ptr(prev.at, 0, vb),
                None => self.put_ptr(p, 16, vb),
            }
            out.push(Bind {
                at: vb,
                oid: o,
                val: v,
            });
        }
        (p, out)
    }

    /// A binding's `asn_type`, `val_len` and value bytes (as many as
    /// `val_len`, or `cap` when smaller).
    pub fn got(&self, b: Bind, cap: usize) -> (u8, i32, Vec<u8>) {
        let h = self.view(b.at, 64);
        let len = i32::from_be_bytes(h[36..40].try_into().unwrap());
        let n = usize::try_from(len).unwrap_or(0).min(cap);
        (h[32], len, self.view(b.val, n).to_vec())
    }

    /// A binding's OID text.
    pub fn oid(&self, b: Bind) -> String {
        let v = self.view(b.oid, 1501);
        let end = v.iter().position(|&c| c == 0).unwrap();
        ccsid::from_ebcdic(&v[..end])
    }
}

/// Text from EBCDIC bytes.
pub fn e(b: &[u8]) -> String {
    ccsid::from_ebcdic(b)
}
