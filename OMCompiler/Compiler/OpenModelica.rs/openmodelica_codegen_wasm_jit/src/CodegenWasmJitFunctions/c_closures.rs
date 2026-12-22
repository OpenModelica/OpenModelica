//! Function values in a function of `_functions.c` as `daeExpClosure` and
//! `daeExpCallFunctionReference` write them: a pointer to an `omc_closure`
//! (`{ctor, fn, env}`, util/omc_box.h) in the frame that makes it.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};

use super::c_functions::NativeFunction;
use super::*;
use we::Instruction as I;

const FN: u32 = 8;
const ENV: u32 = 16;
const CLOSURE_SIZE: u32 = 24;

static CLOSURES: AtomicU32 = AtomicU32::new(0);

thread_local! {
    /// The `closure<N>_<f>` functions made while one function was lowered.
    static MADE: RefCell<Vec<NativeFunction>> = const { RefCell::new(Vec::new()) };
}

/// The closure functions that the lowering of the last function made.
pub(crate) fn take() -> Vec<NativeFunction> {
    MADE.with(|m| std::mem::take(&mut *m.borrow_mut()))
}

fn scalar(t: &SigTy) -> bool {
    matches!(t, SigTy::Real | SigTy::Int | SigTy::Bool)
}

/// Whether native code passes and calls a function value of type `t`.
pub(crate) fn lowered(t: &SigTy) -> bool {
    matches!(t, SigTy::Func { params, results }
        if params.iter().all(c_runtime::c_param) && results.iter().all(c_runtime::c_value) && results.len() <= 1)
}

/// A function value passed to a function: a local that points at its closure.
pub(super) fn emit_value(ctx: &mut FnCtx, e: &DAE::Exp) -> Result<u32> {
    note_decline(|| {
        format!(
            "function value {} of type {}",
            exp_variant_name(e),
            match e {
                DAE::Exp::CREF { ty, .. } | DAE::Exp::PARTEVALFUNCTION { ty, .. } => match &**ty {
                    DAE::Type::T_FUNCTION_REFERENCE_VAR { .. } => "variable",
                    DAE::Type::T_FUNCTION_REFERENCE_FUNC { .. } => "function",
                    _ => "other",
                },
                _ => "?",
            }
        )
    });
    match e {
        // A function variable of the function.
        DAE::Exp::CREF { componentRef, .. }
            if cref_ident(componentRef)
                .ok()
                .and_then(|n| ctx.locals.get(&n))
                .is_some_and(|(_, t)| matches!(t, SigTy::Func { .. })) =>
        {
            let name = cref_ident(componentRef)?;
            match ctx.locals.get(&name).cloned() {
                Some((local, t)) if lowered(&t) => Ok(local),
                _ => Err("CodegenNative: function value not lowered"),
            }
        }
        DAE::Exp::CREF { componentRef, ty } => match &**ty {
            DAE::Type::T_FUNCTION_REFERENCE_FUNC { .. } => {
                let path = openmodelica_frontend_base::ComponentReference::crefToPath(&metamodelica::Ref::new(
                    (**componentRef).clone(),
                ))?;
                emit_closure(ctx, &path, &[], ty, ty)
            }
            _ => Err("CodegenNative: function value not lowered"),
        },
        DAE::Exp::PARTEVALFUNCTION {
            path,
            expList,
            ty,
            origType,
        } => {
            let exps: Vec<&metamodelica::Ref<DAE::Exp>> = (&**expList).into_iter().collect();
            emit_closure(ctx, path, &exps, ty, origType)
        }
        _ => Err("CodegenNative: function value not lowered"),
    }
}

/// The size and alignment of a captured value in the environment.
fn env_member(t: &SigTy) -> Result<(u32, u32)> {
    match t {
        SigTy::Real => Ok((8, 8)),
        SigTy::Int | SigTy::Bool => Ok((4, 4)),
        SigTy::Ptr => Ok((c_layout::ptr_size(), c_layout::ptr_size())),
        _ if c_arrays::scalar_array(t).is_some() => Ok((c_arrays::base_array_size(), 8)),
        _ if flat_fields(t).is_some() => Ok((c_runtime::c_struct(flat_fields(t).ok_or("")?).size, 8)),
        _ => match c_records::struct_record(t) {
            Some(l) => Ok((l.size, 8)),
            None => Err("CodegenNative: captured value of this type not lowered"),
        },
    }
}

/// Whether the thunk passes a captured value of type `t` by the address of
/// its copy in the environment.
fn by_address(t: &SigTy) -> bool {
    c_arrays::scalar_array(t).is_some() || flat_fields(t).is_some() || c_records::struct_record(t).is_some()
}

/// `omc_closure` of `path` with `exps` applied; a function reference without
/// arguments applied is C's `boxvar_<f>`: the function itself, no environment.
fn emit_closure(
    ctx: &mut FnCtx,
    path: &Absyn::Path,
    exps: &[&metamodelica::Ref<DAE::Exp>],
    ty: &DAE::Type,
    orig: &DAE::Type,
) -> Result<u32> {
    let mangled = mangle(path)?;
    let functions = ctx
        .c_function(&mangled)
        .ok_or("CodegenNative: function value of a function that is not one of the C functions")?;
    let f = &functions[&mangled];
    if f.constructor
        || f.results.len() > 1
        || !f.params.iter().all(scalar_or_array)
        || !f.results.iter().all(c_runtime::c_value)
    {
        note_decline(|| format!("function value of {mangled}: its inputs or outputs"));
        return Err("CodegenNative: function value not lowered");
    }
    let call = f.call.clone();
    let clo = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(Op::CScratch(CLOSURE_SIZE));
    ctx.emit(I::LocalSet(clo));
    ctx.emit(I::LocalGet(clo));
    ctx.emit(Op::CSize(0));
    ctx.emit(Op::PtrStore(0));
    let t = closures::reference_sigty(ty)?;
    if !lowered(&t) {
        note_decline(|| format!("function value of {mangled}: its type"));
        return Err("CodegenNative: function value not lowered");
    }
    let SigTy::Func { params, .. } = t else {
        return Err("CodegenNative: function value not lowered");
    };
    if matches!(ty, DAE::Type::T_FUNCTION_REFERENCE_FUNC { .. }) {
        ctx.emit(I::LocalGet(clo));
        ctx.emit(Op::CFnAddr(call));
        ctx.emit(Op::PtrStore(FN));
        ctx.emit(I::LocalGet(clo));
        ctx.emit(Op::CSize(0));
        ctx.emit(Op::PtrStore(ENV));
        return Ok(clo);
    }
    // The applied arguments are the formals the type of the value dropped
    // (`setDifference(orig.funcArg, t.funcArg)`).
    let all = closures::func_arg_names(orig)?;
    let residual = closures::func_arg_names(ty)?;
    if all.len() != f.params.len() {
        return Err("CodegenNative: function value disagrees with the function");
    }
    let applied: Vec<usize> = (0..all.len()).filter(|i| !residual.contains(&all[*i])).collect();
    if applied.len() != exps.len() {
        return Err("CodegenNative: function value disagrees with the function");
    }
    let mut offs = Vec::new();
    let mut size = 0u32;
    for i in &applied {
        let (n, align) = env_member(&f.params[*i])?;
        size = size.next_multiple_of(align);
        offs.push(size);
        size += n;
    }
    let env = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(Op::CScratch(size.next_multiple_of(8).max(8)));
    ctx.emit(I::LocalSet(env));
    for ((i, e), off) in applied.iter().zip(exps).zip(&offs) {
        let t = &f.params[*i];
        // The environment holds the value in its C type.
        let e = match &***e {
            DAE::Exp::BOX { exp } => exp,
            _ => *e,
        };
        if let Some(fields) = flat_fields(t) {
            let fields = fields.clone();
            let vals = compile_flat(ctx, e, &fields)?;
            let layout = c_runtime::c_struct(&fields);
            for ((foff, vt), v) in layout.fields.iter().zip(&vals) {
                ctx.emit(I::LocalGet(env));
                ctx.emit(I::LocalGet(*v));
                ctx.emit(c_runtime::scalar_store(*vt, *off + foff));
            }
            continue;
        }
        if let Some(l) = c_records::struct_record(t) {
            // C builds a boxed record of a closure as a record value.
            let src = match &**e {
                DAE::Exp::METARECORDCALL { args, fieldNames, .. } => {
                    c_records::compile_record_exp(ctx, t, args, fieldNames)?
                }
                _ => c_records::compile_struct(ctx, e)?,
            };
            let dst = ctx.alloc_temp(VTy::Ptr);
            ctx.emit(I::LocalGet(env));
            ctx.emit(I::I32Const(*off as i32));
            ctx.emit(I::I32Add);
            ctx.emit(I::LocalSet(dst));
            c_records::copy_bytes(ctx, src, dst, l.size);
            continue;
        }
        if c_arrays::scalar_array(t).is_some() {
            let src = c_arrays::compile_array(ctx, e)?;
            let dst = ctx.alloc_temp(VTy::Ptr);
            ctx.emit(I::LocalGet(env));
            ctx.emit(I::I32Const(*off as i32));
            ctx.emit(I::I32Add);
            ctx.emit(I::LocalSet(dst));
            c_records::copy_bytes(ctx, src, dst, c_arrays::base_array_size());
            continue;
        }
        ctx.emit(I::LocalGet(env));
        let w = compile_exp(ctx, e)?;
        coerce(ctx, w, t.wty());
        ctx.emit(c_runtime::scalar_store(t.vty(), *off));
    }
    // `closure<N>_<f>([result,] threadData, env, <residual arguments>)`.
    let name = format!(
        "closure{}_{}",
        CLOSURES.fetch_add(1, Ordering::Relaxed),
        f.name.strip_prefix("omc_").unwrap_or(&f.name)
    );
    let sret = call.agg.as_ref().and_then(|a| a.result.clone());
    let td = sret.is_some() as u32;
    let mut thunk_params = vec![VTy::Ptr; td as usize + 2];
    thunk_params.extend(params.iter().map(SigTy::vty));
    let result = call.result;
    let mut ops: Vec<Op> = Vec::new();
    if sret.is_some() {
        ops.push(I::LocalGet(0).into());
    }
    ops.push(I::LocalGet(td).into());
    for (i, t) in f.params.iter().enumerate() {
        match applied.iter().position(|a| *a == i) {
            Some(k) if by_address(t) => {
                ops.push(I::LocalGet(td + 1).into());
                ops.push(I::I32Const(offs[k] as i32).into());
                ops.push(I::I32Add.into());
            }
            Some(k) => {
                ops.push(I::LocalGet(td + 1).into());
                ops.push(c_runtime::scalar_load(t.vty(), offs[k]));
            }
            None => {
                let r = residual
                    .iter()
                    .position(|n| *n == all[i])
                    .ok_or("CodegenNative: function value disagrees with the function")?;
                ops.push(I::LocalGet(td + 2 + r as u32).into());
            }
        }
    }
    ops.push(Op::CCall(call));
    ops.push(I::End.into());
    let agg = sret.map(|r| {
        Arc::new(CAggSig {
            params: vec![None; thunk_params.len()],
            result: Some(r),
            ..CAggSig::default()
        })
    });
    let thunk = Arc::new(CFn {
        name: name.clone().into(),
        params: thunk_params.clone().into(),
        result,
        agg: agg.clone(),
    });
    MADE.with(|m| {
        m.borrow_mut().push(NativeFunction {
            name,
            params: thunk_params,
            result,
            locals: Vec::new(),
            ops,
            agg,
        })
    });
    ctx.emit(I::LocalGet(clo));
    ctx.emit(Op::CFnAddr(thunk));
    ctx.emit(Op::PtrStore(FN));
    ctx.emit(I::LocalGet(clo));
    ctx.emit(I::LocalGet(env));
    ctx.emit(Op::PtrStore(ENV));
    Ok(clo)
}

/// An external object is captured as its pointer.
fn scalar_or_array(t: &SigTy) -> bool {
    scalar(t) || *t == SigTy::Ptr || by_address(t)
}

/// A call through the function value in the variable `name`, with outputs as
/// [`c_runtime::emit_function_call_values`] gives them, and their types.
pub(super) fn emit_call_values(
    ctx: &mut FnCtx,
    name: &str,
    args: &List<metamodelica::Ref<DAE::Exp>>,
    ty: &DAE::Type,
    used: &dyn Fn(usize) -> bool,
) -> Result<(Vec<Vec<u32>>, Vec<SigTy>)> {
    let Some((local, t @ SigTy::Func { .. })) = ctx.locals.get(name).cloned() else {
        return Err("CodegenNative: call of a function value not lowered");
    };
    let SigTy::Func { params, results } = &t else {
        return Err("CodegenNative: call of a function value not lowered");
    };
    if !lowered(&t) {
        return Err("CodegenNative: call of a function value not lowered");
    }
    let f = c_runtime::CFunction {
        name: String::new(),
        call: Arc::new(c_runtime::c_signature(String::new(), params, results)),
        params: params.to_vec(),
        results: results.to_vec(),
        constructor: false,
        index: -1,
    };
    let outs = c_runtime::emit_call_values(ctx, &f, args, ty, Some(local), used)?;
    Ok((outs, results.to_vec()))
}

/// A call through the function value in the variable `name` with scalar
/// outputs, which are left on the stack.
pub(super) fn emit_call(
    ctx: &mut FnCtx,
    name: &str,
    args: &List<metamodelica::Ref<DAE::Exp>>,
    ty: &DAE::Type,
) -> Result<Vec<SigTy>> {
    let (outs, results) = emit_call_values(ctx, name, args, ty, &|_| true)?;
    if !results
        .iter()
        .all(|r| scalar(r) || matches!(r, SigTy::Str | SigTy::Ptr))
    {
        return Err("CodegenNative: a record value is not lowered here");
    }
    for v in outs.into_iter().flatten() {
        ctx.emit(I::LocalGet(v));
    }
    Ok(results)
}

/// The call of `call`'s signature through the closure in `clo`: C's
/// `daeExpCallFunctionReference`, a closure without an environment is the
/// function itself. `dest` is where a struct result goes; `vals` are the
/// arguments after `threadData` (and the environment).
pub(super) fn emit_indirect(ctx: &mut FnCtx, clo: u32, call: &CFn, dest: Option<u32>, vals: &[u32]) {
    let (env, fnp) = (ctx.alloc_temp(VTy::Ptr), ctx.alloc_temp(VTy::Ptr));
    ctx.emit(I::LocalGet(clo));
    ctx.emit(Op::PtrLoad(ENV));
    ctx.emit(I::LocalSet(env));
    ctx.emit(I::LocalGet(clo));
    ctx.emit(Op::PtrLoad(FN));
    ctx.emit(I::LocalSet(fnp));
    let result = call.result.map(|vt| ctx.alloc_temp(vt));
    let emit = |ctx: &mut FnCtx, with_env: bool| {
        let mut params = call.params.to_vec();
        let mut agg = call.agg.as_deref().map(|a| (a.params.clone(), a.result.clone()));
        if with_env {
            let at = dest.is_some() as usize + 1;
            params.insert(at, VTy::Ptr);
            if let Some((p, _)) = agg.as_mut() {
                p.insert(at, None);
            }
        }
        if let Some(d) = dest {
            ctx.emit(I::LocalGet(d));
        }
        ctx.emit_thread_data();
        if with_env {
            ctx.emit(I::LocalGet(env));
        }
        for v in vals {
            ctx.emit(I::LocalGet(*v));
        }
        ctx.emit(I::LocalGet(fnp));
        ctx.emit(Op::CCallPtr(Arc::new(CFn {
            name: "".into(),
            params: params.into(),
            result: call.result,
            agg: agg.map(|(params, result)| {
                Arc::new(CAggSig {
                    params,
                    result,
                    ..CAggSig::default()
                })
            }),
        })));
        if let Some(t) = result {
            ctx.emit(I::LocalSet(t));
        }
    };
    ctx.emit(I::LocalGet(env));
    ctx.emit(Op::CSize(0));
    ctx.emit(I::I32Eq);
    ctx.emit(I::If(we::BlockType::Empty));
    emit(ctx, false);
    ctx.emit(I::Else);
    emit(ctx, true);
    ctx.emit(I::End);
    if let Some(t) = result {
        ctx.emit(I::LocalGet(t));
    }
}
