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
        if params.iter().all(scalar) && results.iter().all(scalar) && results.len() <= 1)
}

fn block_type(results: &[SigTy]) -> we::BlockType {
    match results.first() {
        Some(SigTy::Real) => we::BlockType::Result(we::ValType::F64),
        Some(_) => we::BlockType::Result(we::ValType::I32),
        None => we::BlockType::Empty,
    }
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
        SigTy::Ptr => Ok((8, 8)),
        _ if c_arrays::scalar_array(t).is_some() => Ok((c_arrays::BASE_ARRAY_SIZE, 8)),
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
    if f.constructor || f.results.len() > 1 || !f.params.iter().chain(&f.results).all(closure_value) {
        return Err("CodegenNative: function value not lowered");
    }
    let call = f.call.clone();
    let clo = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(Op::CScratch(CLOSURE_SIZE));
    ctx.emit(I::LocalSet(clo));
    ctx.emit(I::LocalGet(clo));
    ctx.emit(Op::CSize(0));
    ctx.emit(Op::PtrStore(0));
    let SigTy::Func { params, results } = closures::reference_sigty(ty)? else {
        return Err("CodegenNative: function value not lowered");
    };
    if !params.iter().chain(results.iter()).all(scalar) {
        return Err("CodegenNative: function value not lowered");
    }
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
            c_records::copy_bytes(ctx, src, dst, c_arrays::BASE_ARRAY_SIZE);
            continue;
        }
        ctx.emit(I::LocalGet(env));
        let w = compile_exp(ctx, e)?;
        coerce(ctx, w, t.wty());
        ctx.emit(c_runtime::scalar_store(t.vty(), *off));
    }
    // `closure<N>_<f>(threadData, env, <residual arguments>)`.
    let name = format!(
        "closure{}_{}",
        CLOSURES.fetch_add(1, Ordering::Relaxed),
        f.name.strip_prefix("omc_").unwrap_or(&f.name)
    );
    let mut thunk_params = vec![VTy::Ptr, VTy::Ptr];
    thunk_params.extend(params.iter().map(SigTy::vty));
    let result = results.first().map(SigTy::vty);
    let mut ops: Vec<Op> = vec![I::LocalGet(0).into()];
    for (i, t) in f.params.iter().enumerate() {
        match applied.iter().position(|a| *a == i) {
            Some(k) if by_address(t) => {
                ops.push(I::LocalGet(1).into());
                ops.push(I::I32Const(offs[k] as i32).into());
                ops.push(I::I32Add.into());
            }
            Some(k) => {
                ops.push(I::LocalGet(1).into());
                ops.push(c_runtime::scalar_load(t.vty(), offs[k]));
            }
            None => {
                let r = residual
                    .iter()
                    .position(|n| *n == all[i])
                    .ok_or("CodegenNative: function value disagrees with the function")?;
                ops.push(I::LocalGet(2 + r as u32).into());
            }
        }
    }
    ops.push(Op::CCall(call));
    ops.push(I::End.into());
    let thunk = Arc::new(CFn {
        name: name.clone().into(),
        params: thunk_params.clone().into(),
        result,
        agg: None,
    });
    MADE.with(|m| {
        m.borrow_mut().push(NativeFunction {
            name,
            params: thunk_params,
            result,
            locals: Vec::new(),
            ops,
            agg: None,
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

fn closure_value(t: &SigTy) -> bool {
    scalar(t) || *t == SigTy::Ptr || by_address(t)
}

/// A call through the function value in the variable `name`: a closure takes
/// its environment after `threadData`.
pub(super) fn emit_call(ctx: &mut FnCtx, name: &str, args: &List<metamodelica::Ref<DAE::Exp>>) -> Result<Vec<SigTy>> {
    let Some((local, SigTy::Func { params, results })) = ctx.locals.get(name).cloned() else {
        return Err("CodegenNative: call of a function value not lowered");
    };
    if !lowered(&SigTy::Func {
        params: params.clone(),
        results: results.clone(),
    }) {
        return Err("CodegenNative: call of a function value not lowered");
    }
    let argv: Vec<&metamodelica::Ref<DAE::Exp>> = (&**args).into_iter().collect();
    if argv.len() != params.len() {
        return Err("CodegenNative: call of a function value not lowered");
    }
    let mut temps = Vec::new();
    for (a, p) in argv.iter().zip(params.iter()) {
        let w = compile_exp(ctx, a)?;
        coerce(ctx, w, p.wty());
        let t = ctx.alloc_temp(p.vty());
        ctx.emit(I::LocalSet(t));
        temps.push(t);
    }
    let (env, fnp) = (ctx.alloc_temp(VTy::Ptr), ctx.alloc_temp(VTy::Ptr));
    ctx.emit(I::LocalGet(local));
    ctx.emit(Op::PtrLoad(ENV));
    ctx.emit(I::LocalSet(env));
    ctx.emit(I::LocalGet(local));
    ctx.emit(Op::PtrLoad(FN));
    ctx.emit(I::LocalSet(fnp));
    let result = results.first().map(SigTy::vty);
    let call = |ctx: &mut FnCtx, with_env: bool| {
        let mut vtys = vec![VTy::Ptr];
        ctx.emit_thread_data();
        if with_env {
            vtys.push(VTy::Ptr);
            ctx.emit(I::LocalGet(env));
        }
        for (t, p) in temps.iter().zip(params.iter()) {
            vtys.push(p.vty());
            ctx.emit(I::LocalGet(*t));
        }
        ctx.emit(I::LocalGet(fnp));
        ctx.emit(Op::CCallPtr(Arc::new(CFn {
            name: "".into(),
            params: vtys.into(),
            result,
            agg: None,
        })));
    };
    ctx.emit(I::LocalGet(env));
    ctx.emit(Op::CSize(0));
    ctx.emit(I::I32Eq);
    ctx.emit(I::If(block_type(&results)));
    call(ctx, false);
    ctx.emit(I::Else);
    call(ctx, true);
    ctx.emit(I::End);
    if let Some(vt) = result {
        let t = ctx.alloc_temp(vt);
        ctx.emit(I::LocalSet(t));
        ctx.emit_error_check();
        ctx.emit(I::LocalGet(t));
    } else {
        ctx.emit_error_check();
    }
    Ok((*results).clone())
}
