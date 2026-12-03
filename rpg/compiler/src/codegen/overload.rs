// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `OVERLOAD`: a call through an overloaded prototype goes to the one
//! candidate its arguments fit. Each candidate is tried as a call whose
//! code and messages are then thrown away; a `CONST` or `VALUE`
//! parameter takes only an argument of its own kind of data there.
//! None fitting is RNF3245, more than one RNF3246, as IBM has no best
//! match.

use rpgfront::ast::Expr;

use super::Gen;
use super::expr::V;
use crate::diag::ids;
use crate::syms::{Kind, Proto};
use crate::types::Ty;

/// The kind of data a type is, for matching an argument to a candidate.
fn data_kind(t: &Ty) -> u8 {
    match t {
        t if t.is_numeric() => 1,
        t if t.is_string() => 2,
        Ty::Date(..) => 3,
        Ty::Time(..) => 4,
        Ty::Timestamp(_) => 5,
        Ty::Ind => 6,
        Ty::Ptr => 7,
        Ty::ProcPtr => 8,
        Ty::Ds(_) => 9,
        _ => 0,
    }
}

impl Gen<'_> {
    /// The candidate of an overloaded prototype the arguments fit.
    pub fn overload_pick(&mut self, p: &Proto, args: &[Expr], want_value: bool) -> Option<Proto> {
        let mut fits = Vec::new();
        for name in &p.overload {
            let Some(id) = self.t.find(0, name) else {
                continue;
            };
            let Some(Kind::Proto(ci)) = self.t.syms[id].kind.clone() else {
                continue;
            };
            let c = self.t.protos[ci].clone();
            if c.overload.is_empty() && self.fits(&c, args, want_value) {
                fits.push(c);
            }
        }
        match fits.len() {
            1 => fits.pop(),
            0 => {
                self.err(ids::OVERLOAD_NONE, 30, p.name.clone());
                None
            }
            _ => {
                self.err(ids::OVERLOAD_MANY, 30, p.name.clone());
                None
            }
        }
    }

    /// Whether a call of `c` with `args` compiles without an error; what
    /// it generated is dropped.
    fn fits(&mut self, c: &Proto, args: &[Expr], want_value: bool) -> bool {
        let b = self.b.clone();
        let n = self.diags.len();
        let externs = self.externs.clone();
        let refs = self.t.refs.clone();
        let undefined = self.undefined.clone();
        let undefined_at = self.undefined_at.clone();
        let marked = self.marked.clone();
        let strict = std::mem::replace(&mut self.strict_args, true);
        let r = self.call(c, args, want_value);
        self.strict_args = strict;
        let ok = r.is_some() && self.diags[n..].iter().all(|d| d.severity < 30);
        self.b = b;
        self.diags.truncate(n);
        self.externs = externs;
        self.t.refs = refs;
        self.undefined = undefined;
        self.undefined_at = undefined_at;
        self.marked = marked;
        ok
    }

    /// While candidates are tried, a `CONST` or `VALUE` argument of
    /// another kind of data than its parameter's does not fit.
    pub fn strict_mismatch(&self, prm_ty: &Ty, v: &V) -> bool {
        self.strict_args && v.fig.is_none() && data_kind(prm_ty) != data_kind(&v.ty)
    }
}
