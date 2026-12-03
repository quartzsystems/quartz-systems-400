// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! One request PDU over the tree under VACM (RFC 3413 §3.2, RFC 3416
//! §4.2): Get, GetNext, GetBulk and Set, the v1 rules of RFC 3584 §4
//! (no `Counter64`, exceptions as `noSuchName`, statuses mapped).

use crate::mib::modules::snmp::{AgentStats, Counter};
use crate::mib::{SetSink, Tree};
use crate::pdu::{ErrorStatus, Pdu, PduType};
use crate::usm::SecurityLevel;
use crate::vacm::{SecurityModel, Vacm, ViewType};
use crate::value::{Value, VarBind};

/// Who asks, as VACM names them.
#[derive(Clone, Copy, Debug)]
pub struct Principal<'a> {
    /// The security model.
    pub model: SecurityModel,
    /// The community or user name.
    pub name: &'a [u8],
    /// The message's level.
    pub level: SecurityLevel,
    /// The context.
    pub context: &'a [u8],
}

impl Principal<'_> {
    fn v1(&self) -> bool {
        self.model == SecurityModel::V1
    }
}

/// What a request came to.
pub struct Outcome {
    /// The response PDU.
    pub response: Pdu,
    /// VACM gave the principal no view for the request
    /// (`snmpInBadCommunityUses` for a community).
    pub refused: bool,
}

/// The request's tools: the tree, the tables, the counters.
pub struct Ctx<'a> {
    /// The tree.
    pub tree: &'a mut Tree,
    /// The VACM tables.
    pub vacm: &'a Vacm,
    /// The `snmp` group's counters.
    pub stats: &'a AgentStats,
}

fn error(req: &Pdu, status: ErrorStatus, index: usize, v1: bool) -> Pdu {
    let status = if v1 { status.to_v1() } else { status };
    Pdu::response(
        req.request_id,
        status,
        i32::try_from(index).unwrap_or(i32::MAX),
        req.varbinds.clone(),
    )
}

fn v1_hidden(v: &Value) -> bool {
    v.is_exception() || matches!(v, Value::Counter64(_))
}

impl Ctx<'_> {
    /// Answer `req` for `who`; `sink` takes a `SET`'s changes.
    pub fn answer(&mut self, req: &Pdu, who: &Principal<'_>, sink: &mut dyn SetSink) -> Outcome {
        let view_type = if req.kind == PduType::Set {
            ViewType::Write
        } else {
            ViewType::Read
        };
        let view = match self
            .vacm
            .view_for(who.model, who.name, who.level, view_type, who.context)
        {
            Ok(v) => v.to_vec(),
            Err(_) => {
                // RFC 3413 §3.2 step 5: no view at all.
                return Outcome {
                    response: error(req, ErrorStatus::AuthorizationError, 1, who.v1()),
                    refused: true,
                };
            }
        };
        let response = match req.kind {
            PduType::Get => self.get(req, who, &view),
            PduType::GetNext => self.next(req, who, &view),
            PduType::GetBulk => self.bulk(req, &view),
            _ => self.set(req, who, &view, sink),
        };
        Outcome {
            response,
            refused: false,
        }
    }

    fn visible(&self, view: &[u8], vb: &VarBind) -> bool {
        self.vacm.in_view(view, &vb.oid).unwrap_or(false)
    }

    fn get(&mut self, req: &Pdu, who: &Principal<'_>, view: &[u8]) -> Pdu {
        let mut out = Vec::with_capacity(req.varbinds.len());
        for (i, vb) in req.varbinds.iter().enumerate() {
            let value = if self.visible(view, vb) {
                match self.tree.get(&vb.oid) {
                    Ok(v) => v,
                    Err(e) => {
                        tracing::warn!(oid = %vb.oid, "get: {e}");
                        return error(req, ErrorStatus::GenErr, i + 1, who.v1());
                    }
                }
            } else {
                Value::NoSuchObject
            };
            if who.v1() && v1_hidden(&value) {
                return error(req, ErrorStatus::NoSuchName, i + 1, true);
            }
            out.push(VarBind::new(vb.oid.clone(), value));
        }
        self.stats.add(Counter::InTotalReqVars, count(out.len()));
        Pdu::response(req.request_id, ErrorStatus::NoError, 0, out)
    }

    /// The binding after `vb` the principal may see.
    fn after(
        &self,
        vb: &VarBind,
        view: &[u8],
        v1: bool,
    ) -> Result<VarBind, crate::mib::RemoteError> {
        self.tree.next_where(&vb.oid, |n| {
            self.vacm.in_view(view, &n.oid).unwrap_or(false)
                && !(v1 && matches!(n.value, Value::Counter64(_)))
        })
    }

    fn next(&mut self, req: &Pdu, who: &Principal<'_>, view: &[u8]) -> Pdu {
        let mut out = Vec::with_capacity(req.varbinds.len());
        for (i, vb) in req.varbinds.iter().enumerate() {
            let n = match self.after(vb, view, who.v1()) {
                Ok(n) => n,
                Err(e) => {
                    tracing::warn!(oid = %vb.oid, "getnext: {e}");
                    return error(req, ErrorStatus::GenErr, i + 1, who.v1());
                }
            };
            if who.v1() && n.value == Value::EndOfMibView {
                return error(req, ErrorStatus::NoSuchName, i + 1, true);
            }
            out.push(n);
        }
        self.stats.add(Counter::InTotalReqVars, count(out.len()));
        Pdu::response(req.request_id, ErrorStatus::NoError, 0, out)
    }

    /// RFC 3416 §4.2.3: the non-repeaters once, then the repeaters
    /// row by row until every one is past the end or the repetitions
    /// run out. Cutting to fit is the caller's.
    fn bulk(&mut self, req: &Pdu, view: &[u8]) -> Pdu {
        let total = req.varbinds.len();
        let n = usize::try_from(req.non_repeaters()).map_or(total, |n| n.min(total));
        let m = usize::try_from(req.max_repetitions()).unwrap_or(usize::MAX);
        let mut out = Vec::new();
        for (i, vb) in req.varbinds[..n].iter().enumerate() {
            match self.after(vb, view, false) {
                Ok(x) => out.push(x),
                Err(e) => {
                    tracing::warn!(oid = %vb.oid, "getbulk: {e}");
                    return error(req, ErrorStatus::GenErr, i + 1, false);
                }
            }
        }
        let mut last: Vec<VarBind> = req.varbinds[n..].to_vec();
        // A response holds at most what one message can.
        let cap = crate::msg::MAX_MESSAGE / 4;
        for _ in 0..m {
            if last.is_empty() || last.iter().all(|v| v.value == Value::EndOfMibView) {
                break;
            }
            let mut row = Vec::with_capacity(last.len());
            for (j, vb) in last.iter().enumerate() {
                let x = if vb.value == Value::EndOfMibView {
                    vb.clone()
                } else {
                    match self.after(vb, view, false) {
                        Ok(x) => x,
                        Err(e) => {
                            tracing::warn!(oid = %vb.oid, "getbulk: {e}");
                            return error(req, ErrorStatus::GenErr, n + j + 1, false);
                        }
                    }
                };
                row.push(x);
            }
            out.extend(row.iter().cloned());
            last = row;
            if out.len() >= cap {
                break;
            }
        }
        self.stats.add(Counter::InTotalReqVars, count(out.len()));
        Pdu::response(req.request_id, ErrorStatus::NoError, 0, out)
    }

    fn set(&mut self, req: &Pdu, who: &Principal<'_>, view: &[u8], sink: &mut dyn SetSink) -> Pdu {
        for (i, vb) in req.varbinds.iter().enumerate() {
            if !self.visible(view, vb) {
                return error(req, ErrorStatus::NoAccess, i + 1, who.v1());
            }
        }
        match self.tree.set(&req.varbinds, sink) {
            Ok(()) => {
                self.stats
                    .add(Counter::InTotalSetVars, count(req.varbinds.len()));
                Pdu::response(
                    req.request_id,
                    ErrorStatus::NoError,
                    0,
                    req.varbinds.clone(),
                )
            }
            Err(e) => {
                let status = ErrorStatus::from_i32(e.status.code()).unwrap_or(ErrorStatus::GenErr);
                error(req, status, e.index + 1, who.v1())
            }
        }
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}
