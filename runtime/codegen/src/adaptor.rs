// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Adaptors to native procedures (`ABI.md` §3.2): a procedure the
//! runtime provides takes by-reference parameters as native addresses,
//! as code generator version 1 passed them. An adaptor takes the
//! version 2 arguments, turns each by-reference pointer into its native
//! address and calls the procedure.

use cranelift_codegen::control::ControlPlane;
use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{
    AbiParam, Function, InstBuilder, MemFlagsData, Signature, UserFuncName, Value, types,
};
use cranelift_codegen::isa::CallConv;
use cranelift_codegen::{Context, ir};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use qir::{Param, Type};

use crate::abi::{self, argptr};
use crate::error::{CodegenError, Result};
use crate::output::{CODEGEN_VERSION, ModuleCode, ProcCode};

/// The adaptor for a native procedure at `target` called with these
/// parameters; `deref` is the runtime's `deref`. The code has no
/// relocations: both addresses are in it.
pub fn adaptor(
    params: &[Param],
    ret: Option<&Type>,
    target: u64,
    deref: u64,
) -> Result<ModuleCode> {
    let isa = crate::lower::target()?;
    let mut func =
        Function::with_name_signature(UserFuncName::user(0, 0), abi::signature(params, ret, false));
    let mut fctx = FunctionBuilderContext::new();
    {
        let mut b = FunctionBuilder::new(&mut func, &mut fctx);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let vals: Vec<Value> = b.block_params(entry).to_vec();
        let env = vals[0];
        let fail = b.create_block();
        b.set_cold_block(fail);
        let mut deref_sig = Signature::new(CallConv::SystemV);
        for _ in 0..3 {
            deref_sig.params.push(AbiParam::new(types::I64));
        }
        deref_sig.returns.push(AbiParam::new(types::I64));
        let deref_ref = b.import_signature(deref_sig);
        let skip = vals.len() - params.len();
        let mut args = vals[..skip].to_vec();
        for (k, p) in params.iter().enumerate() {
            let v = vals[skip + k];
            if p.by_value {
                args.push(v);
                continue;
            }
            args.push(native(&mut b, env, v, deref, deref_ref, fail));
        }
        let sig = b.import_signature(abi::native_signature(params, ret));
        #[allow(clippy::cast_possible_wrap)]
        let callee = b.ins().iconst(types::I64, target as i64);
        let call = b.ins().call_indirect(sig, callee, &args);
        let results = b.inst_results(call).to_vec();
        b.ins().return_(&results);
        b.switch_to_block(fail);
        let zeros: Vec<Value> = b
            .func
            .signature
            .returns
            .clone()
            .iter()
            .map(|r| zero(&mut b, r.value_type))
            .collect();
        b.ins().return_(&zeros);
        b.seal_all_blocks();
    }
    let mut ctx = Context::for_function(func);
    let compiled = ctx
        .compile(&*isa, &mut ControlPlane::default())
        .map_err(|e| CodegenError::Backend {
            proc: "adaptor".into(),
            msg: format!("{e:?}"),
        })?;
    let code = compiled.code_buffer().to_vec();
    if !compiled.buffer.relocs().is_empty() {
        return Err(CodegenError::Backend {
            proc: "adaptor".into(),
            msg: "an adaptor with relocations".into(),
        });
    }
    Ok(ModuleCode {
        name: "ADAPTOR".into(),
        version: CODEGEN_VERSION,
        procs: vec![ProcCode {
            name: "adaptor".into(),
            index: 0,
            offset: 0,
            size: u32::try_from(code.len()).expect("small"),
            export: false,
            entry: false,
            stmts: Vec::new(),
        }],
        code,
        relocs: Vec::new(),
        statics: abi::StaticLayout::default(),
        static_init: Vec::new(),
        data_exports: Vec::new(),
        regions: Vec::new(),
    })
}

/// The native address behind a by-reference pointer: an argument
/// pointer's address, 0 for null, `deref` for any other kind (a raised
/// condition branches to `fail`).
fn native(
    b: &mut FunctionBuilder<'_>,
    env: Value,
    ptr: Value,
    deref: u64,
    deref_sig: ir::SigRef,
    fail: ir::Block,
) -> Value {
    let (lo, hi) = b.ins().isplit(ptr);
    let kind = b.ins().band_imm_u(lo, 0xFF);
    let is_arg = b.ins().icmp_imm_s(IntCC::Equal, kind, argptr::KIND);
    let merge = b.create_block();
    b.append_block_param(merge, types::I64);
    let other = b.create_block();
    b.ins().brif(is_arg, merge, &[hi.into()], other, &[]);
    b.switch_to_block(other);
    let zero = b.ins().iconst(types::I64, 0);
    let is_null = b.ins().icmp_imm_s(IntCC::Equal, kind, 0);
    let slow = b.create_block();
    b.ins().brif(is_null, merge, &[zero.into()], slow, &[]);
    b.switch_to_block(slow);
    b.set_cold_block(slow);
    #[allow(clippy::cast_possible_wrap)]
    let f = b.ins().iconst(types::I64, deref as i64);
    let call = b.ins().call_indirect(deref_sig, f, &[env, lo, hi]);
    let a = b.inst_results(call)[0];
    let flags = MemFlagsData::new().with_notrap();
    let job = b.ins().load(types::I64, flags, env, abi::ENV_JOB);
    let pend = b.ins().load(types::I64, flags, job, abi::JOB_PENDING);
    let ok = b.create_block();
    b.ins().brif(pend, fail, &[], ok, &[]);
    b.switch_to_block(ok);
    b.ins().jump(merge, &[a.into()]);
    b.switch_to_block(merge);
    b.block_params(merge)[0]
}

fn zero(b: &mut FunctionBuilder<'_>, t: types::Type) -> Value {
    if t == types::F32 {
        b.ins().f32const(0.0)
    } else if t == types::F64 {
        b.ins().f64const(0.0)
    } else if t == types::I128 {
        let z = b.ins().iconst(types::I64, 0);
        b.ins().iconcat(z, z)
    } else {
        b.ins().iconst(t, 0)
    }
}
