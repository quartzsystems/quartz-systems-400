// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Character data of another CCSID (`crate::ccsid`): an expression reads
//! such a field converted to the job's CCSID; an assignment converts its
//! value into the target's CCSID in one step (`_QRNX_CCSIDCVT`), cut to
//! the target's bytes or padded with its blank. `*HEX` data and data of
//! the same CCSID are copied as they are.

use super::Gen;
use super::expr::{V, Vk};
use crate::ccsid::{HEX, UCS2, converts};
use crate::types::Ty;

/// The CCSID the runtime is told a text value is in; `None` when it is
/// not character or UCS-2 data.
fn side_ccsid(v: &V) -> Option<u16> {
    match &v.ty {
        Ty::Char(_) | Ty::VarChar(..) => Some(v.ccsid),
        Ty::Ucs2(_) | Ty::VarUcs2(..) => Some(UCS2),
        _ => None,
    }
}

impl Gen<'_> {
    /// Convert `src` into the place `dst`, each in its CCSID.
    pub fn ccsid_cvt(&mut self, dst: &V, dc: u16, src: &V, sc: u16) {
        self.rt_proc(
            "_QRNX_CCSIDCVT",
            "($d: bytes(1) *VARSIZE, byval $dn: i64, byval $dp: i32, byval $dc: i32, $s: bytes(1) *VARSIZE, byval $sn: i64, byval $sp: i32, byval $sc: i32) -> i32",
        );
        let s = if src.kind == Vk::Place {
            src.op.clone()
        } else {
            let t = self.b.temp(&self.ir_ty(&src.ty));
            self.b.ins(format!("mov {t}, {}", src.op));
            t
        };
        let side = |v: &V| (v.ty.str_len().unwrap_or(1), v.ty.var_prefix().unwrap_or(0));
        let ((dn, dp), (sn, sp)) = (side(dst), side(src));
        let r = self.b.reg();
        self.b.ins(format!(
            "{r} = callb _QRNX_CCSIDCVT({}, {dn}, {dp}, {dc}, {s}, {sn}, {sp}, {sc})",
            dst.op
        ));
        // CCSIDCVT(*EXCP): a character without an encoding is status 452.
        if self.ctl.ccsidcvt_excp {
            let c = self.b.reg();
            self.b.ins(format!("{c} = cmp.eq {r}, 1"));
            self.signal_if(&c, 452);
        }
    }

    /// A field of a converting CCSID read in an expression: its value in
    /// the job's CCSID.
    pub fn ccsid_read(&mut self, v: V) -> V {
        if v.dim > 0 || !v.ty.is_char() || !converts(v.ccsid) || v.kind != Vk::Place {
            return v;
        }
        let n = v.ty.str_len().unwrap_or(1).max(1);
        let t = self.tmp(&Ty::varchar(n));
        self.ccsid_cvt(&t, 0, &v, v.ccsid);
        V { sym: v.sym, ..t }
    }

    /// An assignment between data of different CCSIDs; false when the
    /// plain assignment does it.
    pub fn ccsid_assign(&mut self, dst: &V, src: &V) -> bool {
        let Some(dc) = side_ccsid(dst) else {
            return false;
        };
        let dconv = dst.ty.is_char() && converts(dst.ccsid);
        let sconv = src.ty.is_char() && converts(src.ccsid);
        if !dconv && !sconv || dst.dim > 0 || src.dim > 0 {
            return false;
        }
        // `*HEX` data: the bytes as they are.
        if dst.ccsid == HEX || src.ccsid == HEX {
            return false;
        }
        let Some(sc) = side_ccsid(src).filter(|_| src.fig.is_none()) else {
            if !dconv {
                return false;
            }
            // A figurative constant or another value: first in the
            // job's CCSID, then converted.
            let n = dst.ty.str_len().unwrap_or(1).max(1);
            let ty = if dst.ty.is_varying() {
                Ty::varchar(n)
            } else {
                Ty::Char(n)
            };
            let t = self.tmp(&ty);
            self.assign(&t, src, false);
            self.ccsid_cvt(dst, dc, &t, 0);
            return true;
        };
        // The same CCSID copies, unless the target is padded.
        if sc == dc
            && (dst.ty.is_varying() || !src.ty.is_varying() && src.ty.str_len() >= dst.ty.str_len())
        {
            return false;
        }
        self.ccsid_cvt(dst, dc, src, sc);
        true
    }

    /// `MOVE` and `MOVEL`: a source of another CCSID than the result's,
    /// converted first into a temporary of its own length.
    pub fn move_ccsid(&mut self, v: V, t: &V) -> V {
        let (tc, vc) = (if t.ty.is_char() { t.ccsid } else { 0 }, v.ccsid);
        if !v.ty.is_char()
            || v.fig.is_some()
            || v.dim > 0
            || tc == vc
            || tc == HEX
            || vc == HEX
            || !converts(tc) && !converts(vc)
        {
            return v;
        }
        let tmp = V {
            ccsid: tc,
            ..self.tmp(&v.ty)
        };
        self.ccsid_cvt(&tmp, tc, &v, vc);
        V { sym: v.sym, ..tmp }
    }

    /// `CAT` over data of different CCSIDs: RNF5430 (and RNF5269 when it
    /// gives no number of blanks); true when refused.
    pub fn cat_ccsid(&mut self, op: &rpgfront::ast::Op, t: &V) -> bool {
        let of = |g: &Self, e: &rpgfront::ast::Expr| match e {
            rpgfront::ast::Expr::Ref { name, .. } => {
                g.t.find(g.scope, name).map_or(0, |id| g.t.syms[id].ccsid)
            }
            _ => 0,
        };
        let mut cs = vec![if t.ty.is_char() { t.ccsid } else { 0 }];
        cs.extend(op.f1.first().map(|e| of(self, e)));
        cs.extend(op.f2.first().map(|e| of(self, e)));
        if cs.iter().all(|&c| c == cs[0]) {
            return false;
        }
        if op.f2.get(1).is_none() {
            self.err(crate::diag::ids::CAT_NO_BLANKS, 0, "");
        }
        self.err(crate::diag::ids::CCSID_OPERAND, 30, "");
        true
    }

    /// The CCSID of the character field a reference names, when it
    /// converts; 0 otherwise.
    #[must_use]
    pub fn ref_ccsid(&self, e: &rpgfront::ast::Expr) -> u16 {
        let rpgfront::ast::Expr::Ref { name, steps, .. } = e else {
            return 0;
        };
        let Some(mut id) = self.t.find(self.scope, name) else {
            return 0;
        };
        for st in steps {
            if let rpgfront::ast::Step::Field(f) = st {
                let Ty::Ds(di) = self.t.syms[id].ty else {
                    return 0;
                };
                match self.t.subfield(di, f) {
                    Some(s) => id = s,
                    None => return 0,
                }
            }
        }
        let s = &self.t.syms[id];
        if s.ty.is_char() && converts(s.ccsid) {
            s.ccsid
        } else {
            0
        }
    }

    /// A text value as UCS-2 (other values as they are).
    pub fn as_ucs2(&mut self, v: V) -> Option<V> {
        if v.ty.is_char() && converts(v.ccsid) && v.dim == 0 && v.kind == Vk::Place {
            let n = v.ty.str_len().unwrap_or(1).max(1);
            let t = self.tmp(&Ty::varucs2(n));
            self.ccsid_cvt(&t, UCS2, &v, v.ccsid);
            return Some(t);
        }
        if v.ty.is_string() && v.fig.is_none() {
            return self.to_class(&v, super::ucs2::TextClass::Ucs2);
        }
        Some(v)
    }

    /// A reference read as stored, without its CCSID converted.
    pub fn expr_raw(&mut self, e: &rpgfront::ast::Expr) -> Option<V> {
        self.raw_read = matches!(e, rpgfront::ast::Expr::Ref { .. });
        let v = self.expr(e, super::expr::Want::default());
        self.raw_read = false;
        v
    }
}
