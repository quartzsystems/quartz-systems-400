// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `snmpGet`, `snmpGetnext` and `snmpSet`: SNMP version 1 with a
//! community. The PDU's type must be the function's; the agent's error
//! status and index are written into the PDU (the call itself answers
//! `API_RC_OK`), the values only when the agent answered without error.

use mi::Job;
use snmp::client::{Client, Security};
use snmp::msg::Version;
use snmp::pdu::Pdu;

use super::{args, client_rc, pdu, ret, with};
use crate::consts::*;
use crate::source;

/// Which request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// `GetRequest`.
    Get,
    /// `GetNextRequest`.
    GetNext,
    /// `SetRequest`.
    Set,
}

impl Op {
    /// The `pdu_type` the function takes.
    #[must_use]
    pub fn pdu_type(self) -> u8 {
        match self {
            Self::Get => crate::consts::pdu::GET,
            Self::GetNext => crate::consts::pdu::GETNEXT,
            Self::Set => crate::consts::pdu::SET,
        }
    }
}

/// Whether the SNMP attributes allow a version.
pub fn allowed(v3: bool) -> Result<(), i32> {
    let Some(s) = source::source() else {
        return Ok(());
    };
    match s.allowed() {
        Ok(a) if if v3 { a.v3 } else { a.v1 } => Ok(()),
        Ok(_) if v3 => Err(API_RC_SNMPV3_NOT_ALLOWED),
        Ok(_) => Err(API_RC_SNMPV1_NOT_ALLOWED),
        Err(e) => {
            tracing::warn!("SNMP manager API: the SNMP attributes: {e}");
            Err(API_RC_NOT_OK)
        }
    }
}

/// Sends the request a program's PDU gives and writes the answer back.
pub fn exchange(j: &Job, codec: crate::mem::Codec, c: &mut Client, op: Op, p: u128) -> i32 {
    let prog = match pdu::read(j, p) {
        Ok(x) => x,
        Err(e) => return e,
    };
    if prog.kind != op.pdu_type() {
        return API_RC_INVALID_PDU_TYPE;
    }
    let answer: Result<Pdu, i32> = match op {
        Op::Get | Op::GetNext => {
            let oids = match pdu::oids(j, codec, &prog) {
                Ok(o) => o,
                Err(e) => return e,
            };
            let r = if op == Op::Get {
                c.get(&oids)
            } else {
                c.get_next(&oids)
            };
            r.map_err(|e| client_rc(&e))
        }
        Op::Set => {
            let mut vbs = Vec::new();
            for b in &prog.binds {
                match pdu::set_bind(j, codec, b) {
                    Ok(v) => vbs.push(v),
                    Err(e) => return e,
                }
            }
            c.set(vbs).map_err(|e| client_rc(&e))
        }
    };
    let a = match answer {
        Ok(a) => a,
        Err(e) => return e,
    };
    pdu::write_head(j, p, None, a.error_status, a.error_index);
    if a.error_status != 0 {
        return API_RC_OK;
    }
    if a.varbinds.len() != prog.binds.len() {
        return API_RC_DECODE_ERROR;
    }
    pdu::write_all(j, codec, &prog.binds, &a.varbinds, op == Op::GetNext)
}

/// `snmpGet`, `snmpGetnext` or `snmpSet`.
pub fn call(j: &mut Job, op: Op, p: u128, host: u128, time_out: i64, comm: u128, len: i64) -> i64 {
    let codec = with(j, |s, _| s.codec());
    let run = || -> Result<i32, i32> {
        if crate::mem::is_null(p) {
            return Err(API_RC_INVALID_PDU_POINTER);
        }
        let peer = args::host(j, codec, host)?;
        let opts = args::timeout(time_out)?;
        let community = args::community(j, comm, len)?;
        allowed(false)?;
        let sec = Security::Community {
            version: Version::V1,
            community,
        };
        let mut c = Client::new(peer, sec, opts).map_err(|e| client_rc(&e))?;
        Ok(exchange(j, codec, &mut c, op, p))
    };
    ret(run().unwrap_or_else(|e| e))
}

/// `snmpGet`.
pub fn get(j: &mut Job, p: u128, host: u128, t: i64, comm: u128, len: i64) -> i64 {
    call(j, Op::Get, p, host, t, comm, len)
}

/// `snmpGetnext`.
pub fn get_next(j: &mut Job, p: u128, host: u128, t: i64, comm: u128, len: i64) -> i64 {
    call(j, Op::GetNext, p, host, t, comm, len)
}

/// `snmpSet`.
pub fn set(j: &mut Job, p: u128, host: u128, t: i64, comm: u128, len: i64) -> i64 {
    call(j, Op::Set, p, host, t, comm, len)
}
