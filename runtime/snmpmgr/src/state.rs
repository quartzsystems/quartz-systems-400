// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! One job's manager state: its CCSID and the authentication control
//! blocks `snmpDiscover_v3` made, each a block of the job's storage the
//! program holds a pointer to.

use std::cell::RefCell;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::rc::Rc;
use std::time::Instant;

use mi::{FatPtr, Job};
use snmp::usm::EngineState;

use crate::mem::Codec;

/// One agent discovered (`snmp_auth_cb`).
pub struct AuthCb {
    /// The agent's address.
    pub peer: SocketAddr,
    /// Its engine as discovered.
    pub engine: EngineState,
    /// When it was discovered (the engine's time moves on from it).
    pub found: Instant,
    /// `snmpSetContext_v3`'s context name (empty: the default).
    pub context: Vec<u8>,
}

/// A job's state.
pub struct State {
    /// The job's CCSID.
    pub ccsid: u16,
    /// Control blocks by the native address of their storage.
    pub cbs: HashMap<u64, AuthCb>,
    blocks: HashMap<u64, Box<[u8]>>,
}

impl State {
    fn new(ccsid: u16) -> Self {
        Self {
            ccsid,
            cbs: HashMap::new(),
            blocks: HashMap::new(),
        }
    }

    /// How text crosses.
    #[must_use]
    pub fn codec(&self) -> Codec {
        Codec { ccsid: self.ccsid }
    }

    /// A new control block; the pointer the program gets.
    pub fn new_cb(&mut self, j: &mut Job, cb: AuthCb) -> FatPtr {
        let data = vec![0u8; 16].into_boxed_slice();
        let native = data.as_ptr() as u64;
        let p = j.spaces.add_region(native, data.len() as u64);
        self.blocks.insert(native, data);
        self.cbs.insert(native, cb);
        p
    }

    /// Frees a control block; false if `native` is not one.
    pub fn free_cb(&mut self, j: &mut Job, native: u64) -> bool {
        if self.cbs.remove(&native).is_none() {
            return false;
        }
        self.blocks.remove(&native);
        j.spaces.kill_at(native);
        true
    }

    /// Frees everything the job holds.
    pub fn clear(&mut self, j: &mut Job) {
        self.cbs.clear();
        for (n, _) in self.blocks.drain() {
            j.spaces.kill_at(n);
        }
    }
}

thread_local! {
    static STATES: RefCell<HashMap<usize, Rc<RefCell<State>>>> = RefCell::new(HashMap::new());
}

fn key(j: &Job) -> usize {
    std::ptr::from_ref(j) as usize
}

/// The job's state, made at first use with CCSID 37.
pub fn of(j: &Job) -> Rc<RefCell<State>> {
    STATES.with(|m| {
        Rc::clone(
            m.borrow_mut()
                .entry(key(j))
                .or_insert_with(|| Rc::new(RefCell::new(State::new(37)))),
        )
    })
}

/// Sets the job's CCSID (65535 and 0 mean 37).
pub fn set_ccsid(j: &Job, ccsid: u16) {
    let c = if ccsid == 0 || ccsid == 65535 {
        37
    } else {
        ccsid
    };
    of(j).borrow_mut().ccsid = c;
}

/// Forgets a job's state, its control blocks and sockets.
pub fn forget(j: &mut Job) {
    let st = STATES.with(|m| m.borrow_mut().remove(&key(j)));
    if let Some(s) = st
        && let Ok(mut s) = s.try_borrow_mut()
    {
        s.clear(j);
    }
}
