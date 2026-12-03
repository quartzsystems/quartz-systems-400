// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! By-reference arguments as pointers (`ABI.md` §3.1): argument pointers
//! a caller makes for its own storage, pointers passed on with a place's
//! offset, and what a prologue takes from the pointers it receives.

use cranelift_codegen::ir::InstBuilder;
use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{Value, types};
use qir::verify::place::resolve;
use qir::{Operand, Param, Place, Scope, StorageClass, Type};

use super::{Lowerer, le};
use crate::abi::{self, argptr};
use crate::error::Result;
use crate::rt::{Cond, RtFn};

/// Why a place's pointer is wanted: the null rules differ.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// Passed by reference: a whole based variable on a null pointer
    /// passes null; a whole omitted parameter raises `MCH3601`.
    Arg,
    /// `addr`: a whole omitted parameter's address is null; a based
    /// variable on a null pointer raises `MCH3601`.
    Addr,
}

impl Lowerer<'_, '_> {
    /// The low word of an argument pointer owned by `depth`: the kind
    /// and the owner, saturated at [`argptr::OWNER_MAX`].
    pub(crate) fn arg_word(&mut self, depth: Value) -> Value {
        let max = self
            .b
            .ins()
            .iconst(types::I64, i64::from(argptr::OWNER_MAX));
        let d = self.b.ins().umin(depth, max);
        let w = self.b.ins().ishl_imm_u(d, argptr::OWNER_SHIFT);
        self.b.ins().bor_imm_u(w, argptr::KIND)
    }

    /// An argument pointer to `size` bytes at `native` with the low word
    /// `word` (the owner), flagged as automatic storage when `frame`.
    pub(crate) fn arg_ptr(&mut self, native: Value, size: u64, word: Value, frame: bool) -> Value {
        #[allow(clippy::cast_possible_wrap)]
        let end = self.b.ins().iadd_imm_s(native, size as i64);
        let sh = self.b.ins().ishl_imm_u(end, argptr::END_SHIFT);
        let mut lo = self.b.ins().bor(word, sh);
        if frame {
            lo = self.b.ins().bor_imm_u(lo, argptr::FRAME);
        }
        self.b.ins().iconcat(lo, native)
    }

    /// [`Self::arg_ptr`], or the null pointer when `native` is 0.
    pub(crate) fn arg_ptr_or_null(&mut self, native: Value, size: u64, word: Value) -> Value {
        let p = self.arg_ptr(native, size, word, false);
        let (lo, _) = self.b.ins().isplit(p);
        let zero = self.b.ins().iconst(types::I64, 0);
        let null = self.b.ins().icmp_imm_s(IntCC::Equal, native, 0);
        let lo = self.b.ins().select(null, zero, lo);
        self.b.ins().iconcat(lo, native)
    }

    /// The block a prologue that fails before `enter` returns through.
    fn pre_fail(&mut self) -> cranelift_codegen::ir::Block {
        if let Some(b) = self.pre_fail {
            return b;
        }
        let b = self.b.create_block();
        self.b.set_cold_block(b);
        self.pre_fail = Some(b);
        b
    }

    /// Return zeros from the pre-entry failure block, if one was used.
    pub(crate) fn fill_pre_fail(&mut self) {
        if let Some(b) = self.pre_fail {
            self.b.switch_to_block(b);
            self.return_zeros();
        }
    }

    /// The native address behind a by-reference parameter's pointer, in
    /// the prologue before `enter`: an argument pointer's address, 0 for
    /// null, any other kind through `deref` (a condition it raises goes
    /// to the caller, and the procedure returns without entering).
    pub(crate) fn arg_native(&mut self, ptr: Value) -> Value {
        let (lo, hi) = self.b.ins().isplit(ptr);
        let kind = self.b.ins().band_imm_u(lo, 0xFF);
        let is_arg = self.b.ins().icmp_imm_s(IntCC::Equal, kind, argptr::KIND);
        let merge = self.b.create_block();
        self.b.append_block_param(merge, types::I64);
        let other = self.b.create_block();
        self.b.ins().brif(is_arg, merge, &[hi.into()], other, &[]);
        self.b.switch_to_block(other);
        let zero = self.b.ins().iconst(types::I64, 0);
        let is_null = self.b.ins().icmp_imm_s(IntCC::Equal, kind, 0);
        let slow = self.b.create_block();
        self.b.ins().brif(is_null, merge, &[zero.into()], slow, &[]);
        self.b.switch_to_block(slow);
        self.b.set_cold_block(slow);
        let f = self.rt_ref(RtFn::Deref);
        let call = self.b.ins().call(f, &[self.env, lo, hi]);
        let a = self.b.inst_results(call)[0];
        let job = self.b.ins().load(types::I64, le(), self.env, abi::ENV_JOB);
        let pend = self.b.ins().load(types::I64, le(), job, abi::JOB_PENDING);
        let fail = self.pre_fail();
        let ok = self.b.create_block();
        self.b.ins().brif(pend, fail, &[], ok, &[]);
        self.b.switch_to_block(ok);
        self.b.ins().jump(merge, &[a.into()]);
        self.b.switch_to_block(merge);
        self.b.block_params(merge)[0]
    }

    /// A pointer parameter passed by value that came as an argument
    /// pointer (the caller's prototype passed by reference), made a space
    /// pointer so no argument pointer is ever stored.
    pub(crate) fn arg_to_space(&mut self, ptr: Value) -> Value {
        let (lo, hi) = self.b.ins().isplit(ptr);
        let kind = self.b.ins().band_imm_u(lo, 0xFF);
        let is_arg = self.b.ins().icmp_imm_s(IntCC::Equal, kind, argptr::KIND);
        let slow = self.b.create_block();
        let merge = self.b.create_block();
        self.b.append_block_param(merge, types::I128);
        self.b.ins().brif(is_arg, slow, &[], merge, &[ptr.into()]);
        self.b.switch_to_block(slow);
        self.b.set_cold_block(slow);
        let out = self.ptr_slot();
        let len = self.b.ins().iconst(types::I64, -1);
        let f = self.rt_ref(RtFn::PtrArg);
        self.b.ins().call(f, &[self.env, out, lo, hi, len]);
        let v = self.b.ins().load(types::I128, le(), out, 0);
        self.b.ins().jump(merge, &[v.into()]);
        self.b.switch_to_block(merge);
        self.b.block_params(merge)[0]
    }

    /// The pointer a place stands for when its storage is not this
    /// entry's: inside a by-reference parameter, a based variable or a
    /// deref place, the base pointer moved on by the place's offset.
    /// `None` for storage this entry owns. The place's type comes with it.
    pub(crate) fn place_ptr(
        &mut self,
        place: &Place,
        purpose: Purpose,
    ) -> Result<Option<(Value, Type)>> {
        let acc = resolve(self.m, self.p, place).map_err(|e| self.unsupported(e))?;
        let whole = place.path.is_empty();
        let (base, extra, null_ok) = match (acc.var, acc.deref) {
            (Some(r), _) => {
                let v = self.m.var(r, Some(self.p)).expect("verified");
                match v.class {
                    StorageClass::Param(k)
                        if r.scope == Scope::Proc && !self.p.params[k as usize].by_value =>
                    {
                        let p = self.param_ptrs[k as usize].expect("a by-reference parameter");
                        (p, 0, whole && purpose == Purpose::Addr)
                    }
                    StorageClass::Based(on) => {
                        let pa = self.var_addr(on)?;
                        let p = self.b.ins().load(types::I128, le(), pa, 0);
                        (p, 0, whole && purpose == Purpose::Arg)
                    }
                    _ => return Ok(None),
                }
            }
            (None, Some((reg, off))) => (self.b.use_var(self.vars[reg.0 as usize]), off, false),
            (None, None) => unreachable!("a place has a base"),
        };
        let base = if null_ok {
            base
        } else {
            let (lo, _) = self.b.ins().isplit(base);
            let kind = self.b.ins().band_imm_u(lo, 0xFF);
            let bad = self.b.ins().icmp_imm_s(IntCC::Equal, kind, 0);
            self.guard(bad, Cond::Mch3601, types::I128, |_| base)
        };
        #[allow(clippy::cast_possible_wrap)]
        let delta = extra + acc.offset as i64;
        if delta == 0 && acc.index.is_empty() {
            return Ok(Some((base, acc.ty)));
        }
        let (lo, hi) = self.b.ins().isplit(base);
        let hi = self.b.ins().iadd_imm_s(hi, delta);
        let hi = self.add_index(hi, &acc);
        Ok(Some((self.b.ins().iconcat(lo, hi), acc.ty)))
    }

    /// The pointer passed for a by-reference argument.
    pub(crate) fn arg_pointer(&mut self, op: &Operand, param: &Param) -> Result<Value> {
        if let Operand::Place(p) = op {
            if let Some((ptr, _)) = self.place_ptr(p, Purpose::Arg)? {
                return Ok(ptr);
            }
            let (a, ty) = self.addr(p)?;
            let frame = self.in_frame(p);
            let word = self.arg_lo;
            return Ok(self.arg_ptr(a, ty.size(), word, frame));
        }
        // A literal or a register in a temporary of this frame.
        let (a, size) = self.arg_address(op, param)?;
        let word = self.arg_lo;
        Ok(self.arg_ptr(a, size, word, true))
    }
}
