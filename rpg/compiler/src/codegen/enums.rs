// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! `DCL-ENUM`: a constant of an enumeration is its value (`ENUM.NAME`
//! when it is qualified); `x IN enum` tests the values and `FOR-EACH x IN
//! enum` takes each in turn. The enumeration itself is no value
//! (RNF0203), cannot be changed (RNF7418) and is no `%LIST` operand
//! (RNF0748).

use rpgfront::ast::{Expr, Step};

use super::Gen;
use super::arrays::Range;
use super::expr::{V, Want};
use crate::diag::ids;
use crate::syms::{ConstVal, Kind};
use crate::types::Ty;

impl Gen<'_> {
    /// The enumeration a bare name is, if it is one.
    #[must_use]
    pub fn enum_of(&self, e: &Expr) -> Option<usize> {
        let Expr::Ref { name, steps, .. } = e else {
            return None;
        };
        if !steps.is_empty() {
            return None;
        }
        match self.t.find(self.scope, name).map(|i| &self.t.syms[i].kind) {
            Some(Some(Kind::Enum(ei))) => Some(*ei),
            _ => None,
        }
    }

    /// A reference to an enumeration: one of its constants.
    pub fn enum_ref(&mut self, name: &str, ei: usize, steps: &[Step], modify: bool) -> Option<V> {
        if modify {
            self.err(ids::CANNOT_MODIFY, 30, name.to_string());
            return None;
        }
        let [Step::Field(f)] = steps else {
            self.err(ids::BIF_NOT_VALID, 30, name.to_string());
            return None;
        };
        let f = f.to_ascii_uppercase();
        let member = self.t.enums[ei]
            .members
            .iter()
            .copied()
            .find(|&m| self.t.syms[m].name == f);
        let Some(m) = member else {
            let at = self.ref_at;
            self.undefined_name(&f, at);
            return None;
        };
        self.t.refer(m, self.at.line, false);
        let Some(Kind::Const(ConstVal::Expr(e))) = self.t.syms[m].kind.clone() else {
            return None;
        };
        self.expr(&e, Want::default())
    }

    /// The constants' values of an enumeration, as expressions.
    #[must_use]
    pub fn enum_values(&self, ei: usize) -> Vec<Expr> {
        self.t.enums[ei]
            .members
            .iter()
            .filter_map(|&m| match &self.t.syms[m].kind {
                Some(Kind::Const(ConstVal::Expr(e))) => Some(e.clone()),
                _ => None,
            })
            .collect()
    }

    /// `FOR-EACH x IN enum`: the values in an array of their own.
    pub fn enum_range(&mut self, ei: usize) -> Option<Range> {
        let vals = self.enum_values(ei);
        let mut vs = Vec::new();
        for e in &vals {
            vs.push(self.expr(e, Want::default())?);
        }
        let ty = if vs.iter().all(|v| v.ty.is_numeric()) {
            let (mut i, mut s) = (1u8, 0u8);
            for v in &vs {
                let (d, sc) = v.ty.shape().unwrap_or((1, 0));
                i = i.max(d - sc.min(d));
                s = s.max(sc);
            }
            Ty::Packed((i + s).min(63), s)
        } else {
            Ty::Char(
                vs.iter()
                    .filter_map(|v| v.ty.str_len())
                    .max()
                    .unwrap_or(1)
                    .max(1),
            )
        };
        let n = u32::try_from(vs.len()).unwrap_or(0).max(1);
        let arr = self.b.temp(&format!("array[{n}] of {}", self.ir_ty(&ty)));
        for (k, v) in vs.iter().enumerate() {
            self.assign(&V::place(ty.clone(), format!("{arr}[{k}]")), v, false);
        }
        let stride = self.t.size(&ty);
        Some(Range {
            base: arr,
            sym: 0,
            ty,
            stride,
            keyoff: 0,
            start: "0".into(),
            count: vs.len().to_string(),
            dim: n,
        })
    }
}
