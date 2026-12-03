// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The SNMP version 3 functions. `snmpDiscover_v3` asks an agent its
//! engine and makes the control block the others take; each request is
//! sent as an SNMP user of this system (`ADDUSRSNMP`), at the level its
//! keys give, with the keys the storage service localizes to the
//! agent's engine. A user whose keys were given localized
//! (`KEYTYPE(*LOCALIZED)`) cannot be used (`API_RC_LOCALIZED_USM_USER`).

use std::time::Instant;

use mi::Job;
use snmp::client::{Client, KeySource, Security, UsmCredentials};
use snmp::usm::{EngineState, SecurityLevel};

use super::v1::{Op, allowed, exchange};
use super::{args, client_rc, pdu, ret, with};
use crate::consts::*;
use crate::mem::{self, Codec};
use crate::source::{self, UserAnswer};
use crate::state::AuthCb;

/// The longest context name (RFC 3411's `SnmpAdminString`).
pub const MAX_CONTEXT: usize = 32;

/// `snmpDiscover_v3`.
pub fn discover(j: &mut Job, host: u128, time_out: i64, cb_p: u128) -> i64 {
    let codec = with(j, |s, _| s.codec());
    let run = || -> Result<AuthCb, i32> {
        let peer = args::host(j, codec, host)?;
        let opts = args::timeout(time_out)?;
        if mem::is_null(cb_p) {
            return Err(API_RC_INVALID_AUTH_CB_POINTER);
        }
        allowed(true)?;
        let sec = Security::Usm {
            user: UsmCredentials {
                name: Vec::new(),
                auth: None,
                privacy: None,
            },
            level: SecurityLevel::NoAuthNoPriv,
            context_name: Vec::new(),
            context_engine_id: None,
        };
        let mut c = Client::new(peer, sec, opts).map_err(|e| client_rc(&e))?;
        let engine = c.discover().map_err(|e| client_rc(&e))?;
        Ok(AuthCb {
            peer,
            engine,
            found: Instant::now(),
            context: Vec::new(),
        })
    };
    match run() {
        Ok(cb) => with(j, |s, j| {
            let p = s.new_cb(j, cb);
            if mem::put_ptr(j, cb_p, p) {
                ret(API_RC_OK)
            } else {
                if let Some(n) = mem::native(j, mem::raw(p)) {
                    s.free_cb(j, n);
                }
                ret(API_RC_INVALID_AUTH_CB_POINTER)
            }
        }),
        Err(e) => ret(e),
    }
}

/// The control block `cb_p` points to: its key.
fn cb_key(j: &mut Job, cb_p: u128) -> Result<u64, i32> {
    if mem::is_null(cb_p) {
        return Err(API_RC_INVALID_AUTH_CB_POINTER);
    }
    let inner = mem::get_ptr(j, cb_p).ok_or(API_RC_INVALID_AUTH_CB)?;
    let n = mem::native(j, inner).ok_or(API_RC_INVALID_AUTH_CB)?;
    with(j, |s, _| {
        if s.cbs.contains_key(&n) {
            Ok(n)
        } else {
            Err(API_RC_INVALID_AUTH_CB)
        }
    })
}

/// `snmpFreeAuthCB_v3`: the block freed, the program's pointer set to
/// null.
pub fn free_auth_cb(j: &mut Job, cb_p: u128) -> i64 {
    let n = match cb_key(j, cb_p) {
        Ok(n) => n,
        Err(e) => return ret(e),
    };
    with(j, |s, j| s.free_cb(j, n));
    mem::put_ptr(j, cb_p, mi::FatPtr::null());
    ret(API_RC_OK)
}

/// `snmpSetContext_v3`: the context later requests through the block
/// name.
pub fn set_context(j: &mut Job, ctx: u128, cb_p: u128) -> i64 {
    if mem::is_null(ctx) {
        return ret(API_RC_INVALID_CONTEXT_POINTER);
    }
    let codec = with(j, |s, _| s.codec());
    let Some(raw) = mem::cbytes(j, ctx) else {
        return ret(API_RC_INVALID_CONTEXT_POINTER);
    };
    let name = codec.text(&raw);
    if name.len() > MAX_CONTEXT || name.chars().any(char::is_control) {
        return ret(API_RC_INVALID_CONTEXT);
    }
    let n = match cb_key(j, cb_p) {
        Ok(n) => n,
        Err(e) => return ret(e),
    };
    with(j, |s, _| {
        if let Some(cb) = s.cbs.get_mut(&n) {
            cb.context = name.into_bytes();
        }
    });
    ret(API_RC_OK)
}

/// The engine as it is now, from what discovery found.
fn engine_now(cb: &AuthCb) -> EngineState {
    let secs = u32::try_from(cb.found.elapsed().as_secs()).unwrap_or(u32::MAX);
    EngineState {
        id: cb.engine.id.clone(),
        boots: cb.engine.boots,
        time: cb.engine.time.saturating_add(secs),
    }
}

/// A client for the user through the block.
fn client(
    j: &mut Job,
    codec: Codec,
    host: u128,
    time_out: i64,
    user_p: u128,
    cb_p: u128,
) -> Result<Client, i32> {
    if mem::is_null(host) {
        return Err(API_RC_INVALID_HOST_POINTER);
    }
    let peer = args::host(j, codec, host)?;
    let opts = args::timeout(time_out)?;
    if mem::is_null(user_p) {
        return Err(API_RC_INVALID_USM_USER_POINTER);
    }
    let user = codec
        .arg(j, user_p)
        .ok_or(API_RC_INVALID_USM_USER_POINTER)?;
    let n = cb_key(j, cb_p)?;
    let (cb_peer, engine, context) = with(j, |s, _| {
        let cb = &s.cbs[&n];
        (cb.peer, engine_now(cb), cb.context.clone())
    });
    if cb_peer != peer {
        return Err(API_RC_INVALID_AUTH_CB);
    }
    allowed(true)?;
    let keys = match source::source().map(|s| s.user(&user, &engine.id)) {
        Some(UserAnswer::Keys(k)) => k,
        Some(UserAnswer::Localized) => return Err(API_RC_LOCALIZED_USM_USER),
        Some(UserAnswer::Failed(e)) => {
            tracing::warn!("SNMP manager API: user {user}: {e}");
            return Err(API_RC_NOT_OK);
        }
        Some(UserAnswer::Unknown) | None => return Err(API_RC_UNKNOWN_USM_USER),
    };
    let level = match (&keys.auth, &keys.privacy) {
        (Some(_), Some(_)) => SecurityLevel::AuthPriv,
        (Some(_), None) => SecurityLevel::AuthNoPriv,
        _ => SecurityLevel::NoAuthNoPriv,
    };
    let sec = Security::Usm {
        user: UsmCredentials {
            name: user.into_bytes(),
            auth: keys.auth.map(|(p, k)| (p, KeySource::Localized(k))),
            privacy: keys.privacy.map(|(p, k)| (p, KeySource::Localized(k))),
        },
        level,
        context_name: context,
        context_engine_id: None,
    };
    let mut c = Client::new(peer, sec, opts).map_err(|e| client_rc(&e))?;
    c.assume_engine(&engine).map_err(|e| client_rc(&e))?;
    Ok(c)
}

/// `snmpGet_v3`, `snmpGetnext_v3` or `snmpSet_v3`.
pub fn call(j: &mut Job, op: Op, p: u128, host: u128, t: i64, user: u128, cb: u128) -> i64 {
    if mem::is_null(p) {
        return ret(API_RC_INVALID_PDU_POINTER);
    }
    let codec = with(j, |s, _| s.codec());
    match client(j, codec, host, t, user, cb) {
        Ok(mut c) => ret(exchange(j, codec, &mut c, op, p)),
        Err(e) => ret(e),
    }
}

/// `snmpGet_v3`.
pub fn get(j: &mut Job, p: u128, host: u128, t: i64, user: u128, cb: u128) -> i64 {
    call(j, Op::Get, p, host, t, user, cb)
}

/// `snmpGetnext_v3`.
pub fn get_next(j: &mut Job, p: u128, host: u128, t: i64, user: u128, cb: u128) -> i64 {
    call(j, Op::GetNext, p, host, t, user, cb)
}

/// `snmpSet_v3`.
pub fn set(j: &mut Job, p: u128, host: u128, t: i64, user: u128, cb: u128) -> i64 {
    call(j, Op::Set, p, host, t, user, cb)
}

/// `snmpGetbulk_v3`: the answers go into the response PDU's bindings,
/// which the caller made (`((V - N) * M) + N` of them, at most 512);
/// bindings left over are cleared, more answers than bindings is
/// `API_RC_OUT_OF_VARBINDS`.
pub fn get_bulk(j: &mut Job, p: u128, host: u128, t: i64, user: u128, cb: u128, resp: u128) -> i64 {
    let codec = with(j, |s, _| s.codec());
    let mut run = || -> Result<i32, i32> {
        let req = pdu::read(j, p)?;
        if req.kind != crate::consts::pdu::GETBULK {
            return Err(API_RC_INVALID_PDU_TYPE);
        }
        if mem::is_null(resp) {
            return Err(API_RC_INVALID_RESPONSE_PDU_PTR);
        }
        let (n, m) = (req.a, req.b);
        if n < 0 || m < 0 || (n < 1 && m < 1) || n as usize > req.binds.len() {
            return Err(API_RC_INVALID_GETBULK_REQUEST);
        }
        let out = pdu::read(j, resp)?;
        let oids = pdu::oids(j, codec, &req)?;
        let mut c = client(j, codec, host, t, user, cb)?;
        let a = c.get_bulk(n, m, &oids).map_err(|e| client_rc(&e))?;
        pdu::write_head(
            j,
            resp,
            Some(crate::consts::pdu::RESPONSE),
            a.error_status,
            a.error_index,
        );
        if a.varbinds.len() > out.binds.len() {
            return Err(API_RC_OUT_OF_VARBINDS);
        }
        let rc = pdu::write_all(j, codec, &out.binds, &a.varbinds, true);
        for b in &out.binds[a.varbinds.len()..] {
            pdu::clear_bind(j, b);
        }
        Ok(rc)
    };
    ret(run().unwrap_or_else(|e| e))
}
