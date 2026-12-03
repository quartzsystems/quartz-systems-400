// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A `CONST` or `VALUE` parameter's `OPTIONS`: `*CONVERT` passes a
//! number, date, time or timestamp as its `%CHAR` text, `*EXACT` refuses
//! an argument that would be cut (RNF3250), `*TRIM` trims it and
//! `*RIGHTADJ` right-adjusts it in the parameter. `*NULLIND` passes the
//! argument's null indicator right after it.

use rpgfront::ast::Expr;

use super::Gen;
use super::expr::V;
use crate::diag::ids;
use crate::syms::{Parm, Proto, SymId};
use crate::types::Ty;

impl Gen<'_> {
    /// The value a `CONST` or `VALUE` argument passes with its options.
    pub fn parm_value(&mut self, prm: &Parm, e: &Expr, v: V) -> Option<V> {
        let v = if prm.convert && v.fig.is_none() && (v.ty.is_numeric() || v.ty.is_datetime()) {
            let c = Expr::Bif {
                name: "%CHAR".into(),
                args: vec![e.clone()],
                at: e.pos(),
            };
            self.expr(&c, super::expr::Want::default())?
        } else {
            v
        };
        if prm.exact && v.fig.is_none() && !Self::exact_fits(&prm.ty, &v) {
            self.err(ids::NOT_EXACT, 30, prm.name.clone());
            return None;
        }
        if prm.trim && v.ty.is_string() && v.fig.is_none() {
            let n = v.ty.str_len().unwrap_or(1).max(1);
            let t = self.tmp(&Ty::varchar(n));
            self.b.ins(format!("str.trim {}, {}", t.op, v.op));
            return Some(t);
        }
        Some(v)
    }

    /// Whether an argument fits an `OPTIONS(*EXACT)` parameter: no longer
    /// text, no more integer or decimal digits.
    fn exact_fits(ty: &Ty, v: &V) -> bool {
        if ty.is_string() && v.ty.is_string() {
            return v.ty.str_len().unwrap_or(0) <= ty.str_len().unwrap_or(0);
        }
        let shape = |t: &Ty| match t {
            Ty::Int(d) | Ty::Uns(d) => Some((*d, 0)),
            t => t.shape(),
        };
        match (shape(ty), shape(&v.ty)) {
            (Some((pd, ps)), Some((d, s))) => d - s.min(d) <= pd - ps.min(pd) && s <= ps,
            _ => true,
        }
    }

    /// `OPTIONS(*RIGHTADJ)`: the value right-adjusted in a temporary of
    /// the parameter's fixed type.
    pub fn parm_rightadj(&mut self, prm: &Parm, v: &V) -> Option<String> {
        if !prm.rightadj || !matches!(prm.ty, Ty::Char(_)) || v.fig.is_some() {
            return None;
        }
        let v = self.as_chars(v);
        if !v.ty.is_char() {
            return None;
        }
        let t = self.tmp(&prm.ty);
        let src = self.rt_of(&v, None);
        let dd = self.desc_of(&t);
        self.rt_proc(
            "_QRNX_MOVE",
            "(byval $left: i32, byval $pad: i32, $dst: bytes(1) *VARSIZE, byval $dd: i64, $src: bytes(1) *VARSIZE, byval $sd: i64)",
        );
        self.b.ins(format!(
            "callb _QRNX_MOVE(0, 1, {}, {dd}, {}, {})",
            t.op, src.op, src.desc
        ));
        Some(t.op)
    }

    /// The null-capable field an argument names, if any.
    fn arg_null_sym(&mut self, e: &Expr) -> Option<SymId> {
        if !self.t.alwnull_usrctl || !matches!(e, Expr::Ref { .. }) {
            return None;
        }
        let n = self.diags.len();
        let b = self.b.clone();
        let v = self.expr_raw(e);
        self.b = b;
        self.diags.truncate(n);
        v?.sym
            .filter(|&s| self.t.syms[s].nullind && self.t.alwnull_usrctl)
    }

    /// After an argument: its null indicator for an `OPTIONS(*NULLIND)`
    /// parameter (RNF7354 when it has none and passes by reference); a
    /// null-capable argument to another parameter is RNF7356.
    pub fn parm_null(&mut self, prm: &Parm, e: &Expr) -> Option<Option<String>> {
        let sym = self.arg_null_sym(e);
        if !prm.nullind {
            if sym.is_some() {
                self.err(ids::NULLIND_LOST, 0, prm.name.clone());
            }
            return Some(None);
        }
        match sym {
            Some(s) => Some(Some(self.null_place(s))),
            None if prm.konst || prm.value => {
                let t = self.b.temp("ind");
                self.b.ins(format!("store {t}, *OFF"));
                Some(Some(t))
            }
            None => {
                self.err(ids::NULLIND_ARG, 30, prm.name.clone());
                None
            }
        }
    }

    /// The hidden null indicators a procedure's parameters bring.
    #[must_use]
    pub fn hidden_nulls(p: &Proto) -> i64 {
        i64::try_from(p.parms.iter().filter(|x| x.nullind).count()).unwrap_or(0)
    }
}
