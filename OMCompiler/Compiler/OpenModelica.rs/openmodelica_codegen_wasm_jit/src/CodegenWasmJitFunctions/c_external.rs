//! External "C" functions as `functionBodyExternalFunction` writes them: the
//! part inside its `setjmp` is a native function of its own, which the runtime
//! function `omc_external_call` runs; the variables pass in a frame of 8 bytes
//! each.

use super::c_arrays::{A, call};
use super::*;

const NOT_LOWERED: &str = "CodegenNative: external function not lowered";

/// Whether native code passes this variable of an external function.
fn lowered(t: &SigTy) -> bool {
    matches!(t, SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Ptr | SigTy::Str) || c_arrays::scalar_array(t).is_some()
}

/// `extType` of a scalar.
fn ext_vty(t: &SigTy) -> Result<VTy> {
    match t {
        SigTy::Real => Ok(VTy::F64),
        SigTy::Int | SigTy::Bool => Ok(VTy::I32),
        SigTy::Ptr | SigTy::Str => Ok(VTy::Ptr),
        _ => Err(NOT_LOWERED),
    }
}

fn arg_name(cref: &DAE::ComponentRef) -> Result<String> {
    cref_ident(cref)
}

pub(crate) fn compile_native_external(
    f: &SimCodeFunction::Function::Function,
    functions: &Arc<HashMap<String, c_runtime::CFunction>>,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Result<Vec<c_functions::NativeFunction>> {
    use SimCodeFunction::SimExtArg::SimExtArg as X;
    use we::Instruction as I;
    let SimCodeFunction::Function::Function::EXTERNAL_FUNCTION {
        name,
        extName,
        funArgs,
        extArgs,
        extReturn,
        outVars,
        biVars,
        variableDeclarations,
        includes,
        language,
        info,
        dynamicLoad,
        ..
    } = f
    else {
        return Err(NOT_LOWERED);
    };
    if *dynamicLoad || !matches!(language.as_str(), "C" | "BUILTIN") || extName.as_str() == "ModelicaError" {
        return Err(NOT_LOWERED);
    }
    // Code in an `Include` annotation is compiled with the C files, where it
    // can be static.
    let code = |inc: &ArcStr| {
        inc.lines()
            .any(|l| !l.trim().is_empty() && !l.trim_start().starts_with("#include"))
    };
    if (&**includes).into_iter().any(code) {
        return Err(NOT_LOWERED);
    }
    let named = |vars: &List<metamodelica::Ref<SimCodeFunction::Variable::Variable>>| {
        (&**vars)
            .into_iter()
            .map(|v| var_name_ty(v))
            .collect::<Result<Vec<_>>>()
    };
    let ins = named(funArgs)?;
    let outs = named(outVars)?;
    let bis = named(biVars)?;
    if !ins.iter().chain(&outs).chain(&bis).all(|(_, t)| lowered(t)) {
        return Err(NOT_LOWERED);
    }
    let mut c_name = String::from("omc_");
    c_runtime::underscore_path(name, &mut c_name);
    let body_name = format!("omcext_{}", &c_name[4..]);
    let in_tys: Vec<SigTy> = ins.iter().map(|(_, t)| t.clone()).collect();
    let out_tys: Vec<SigTy> = outs.iter().map(|(_, t)| t.clone()).collect();
    let sig = c_runtime::c_signature(c_name.clone(), &in_tys, &out_tys);

    // The frame: the variables, then the pointers to the outputs after the
    // first.
    let mut frame_vars: Vec<(String, SigTy)> = Vec::new();
    for (n, t) in ins.iter().chain(&outs).chain(&bis) {
        if !frame_vars.iter().any(|(m, _)| m == n) {
            frame_vars.push((n.clone(), t.clone()));
        }
    }
    let n_out_ptrs = outs.len().saturating_sub(1);
    let frame_size = 8 * (frame_vars.len() + n_out_ptrs) as u32;
    let frame_off = |n: &str| 8 * frame_vars.iter().position(|(m, _)| m == n).unwrap_or(0) as u32;
    let is_input = |n: &str| ins.iter().any(|(m, _)| m == n);

    // The function `omc_<path>`.
    let outer = {
        let dest = sig.agg.as_ref().is_some_and(|a| a.result.is_some());
        let thread_data = dest as u32;
        let first_in = thread_data + 1;
        let n_params = sig.params.len() as u32;
        let mut extra_locals = Vec::new();
        let mut locals: HashMap<String, (u32, SigTy)> = HashMap::default();
        let mut flat = HashMap::default();
        let mut arrays = Vec::new();
        for (k, (n, t)) in ins.iter().enumerate() {
            locals.insert(n.clone(), (first_in + k as u32, t.clone()));
        }
        for (n, t) in outs.iter().chain(&bis) {
            c_functions::variable(n, t, n_params, &mut extra_locals, &mut locals, &mut flat, &mut arrays)?;
        }
        let mut ctx = c_functions::native_ctx(locals, extra_locals, n_params, by_name, literals, flat, thread_data);
        ctx.native_fn = Some(c_functions::NativeFn {
            return_level: 0,
            functions: functions.clone(),
            arrays: arrays.clone(),
        });
        let frame = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(Op::CScratch(frame_size.max(8)));
        ctx.emit(I::LocalSet(frame));
        for (n, t) in &frame_vars {
            let (local, _) = ctx.locals[n].clone();
            let array = c_arrays::scalar_array(t).is_some();
            if is_input(n) || array {
                ctx.emit(I::LocalGet(frame));
                ctx.emit(I::LocalGet(local));
                ctx.emit(c_runtime::scalar_store(
                    if array { VTy::Ptr } else { t.vty() },
                    frame_off(n),
                ));
            }
        }
        for j in 0..n_out_ptrs {
            ctx.emit(I::LocalGet(frame));
            ctx.emit(I::LocalGet(first_in + ins.len() as u32 + j as u32));
            ctx.emit(Op::PtrStore(8 * (frame_vars.len() + j) as u32));
        }
        ctx.emit_thread_data();
        ctx.emit(Op::CFnAddr(Arc::new(CFn {
            name: body_name.clone().into(),
            params: (&[VTy::Ptr, VTy::Ptr][..]).into(),
            result: None,
            agg: None,
        })));
        ctx.emit(I::LocalGet(frame));
        ctx.emit(call("omc_external_call", &[A::P, A::P, A::P], Some(A::I)));
        ctx.emit(I::Drop);
        // `omc_ret_`, and the check of an external object's constructor.
        let mut result = None;
        if let Some((n, t)) = outs.first() {
            let (local, _) = ctx.locals[n].clone();
            match (c_arrays::scalar_array(t), dest) {
                (Some(_), true) => c_arrays::move_to(&mut ctx, local, 0),
                (None, false) => {
                    ctx.emit(I::LocalGet(frame));
                    ctx.emit(c_runtime::scalar_load(t.vty(), frame_off(n)));
                    ctx.emit(I::LocalSet(local));
                    result = Some(local);
                }
                _ => return Err(NOT_LOWERED),
            }
            let out_var = (&**outVars).into_iter().next();
            if let (Some(out_var), [_]) = (out_var, outs.as_slice())
                && let SimCodeFunction::Variable::Variable::VARIABLE { ty, .. } = &**out_var
                && let DAE::Type::T_COMPLEX {
                    complexClassType: ClassInf::State::EXTERNAL_OBJ { path },
                    ..
                } = &**ty
            {
                let class = AbsynUtil::pathString(path.clone(), arcstr::literal!("."), true, false)?;
                ctx.emit(I::LocalGet(local));
                ctx.emit(I::I32Eqz);
                ctx.emit(I::If(we::BlockType::Empty));
                emit_message_assert(
                    &mut ctx,
                    info,
                    &format!("The constructor of external object {class} failed."),
                )?;
                ctx.emit(I::End);
            }
        }
        let slots = ctx.native_fn.as_ref().map(|f| f.arrays.clone()).unwrap_or_default();
        c_arrays::release_slots(&mut ctx, &slots);
        if let Some(local) = result {
            ctx.emit(I::LocalGet(local));
        }
        let (locals, mut ops) = ctx.finish_native();
        ops.splice(0..0, c_arrays::slot_prologue(&slots));
        c_functions::NativeFunction {
            name: c_name.clone(),
            params: sig.params.to_vec(),
            result: sig.result,
            locals,
            ops,
            agg: sig.agg.clone(),
        }
    };

    // The function `omcext_<path>(threadData, frame)`: inside the `setjmp`.
    let body = {
        let n_params = 2;
        let mut extra_locals = Vec::new();
        let mut locals: HashMap<String, (u32, SigTy)> = HashMap::default();
        for (n, t) in &frame_vars {
            extra_locals.push(t.vty());
            locals.insert(n.clone(), (n_params + extra_locals.len() as u32 - 1, t.clone()));
        }
        let out_ptrs: Vec<u32> = (0..n_out_ptrs)
            .map(|_| {
                extra_locals.push(VTy::Ptr);
                n_params + extra_locals.len() as u32 - 1
            })
            .collect();
        let mut ctx = c_functions::native_ctx(locals, extra_locals, n_params, by_name, literals, HashMap::default(), 0);
        for (n, t) in &frame_vars {
            let (local, _) = ctx.locals[n].clone();
            let vt = t.vty();
            ctx.emit(I::LocalGet(1));
            ctx.emit(c_runtime::scalar_load(vt, frame_off(n)));
            ctx.emit(I::LocalSet(local));
        }
        for (j, local) in out_ptrs.iter().enumerate() {
            ctx.emit(I::LocalGet(1));
            ctx.emit(Op::PtrLoad(8 * (frame_vars.len() + j) as u32));
            ctx.emit(I::LocalSet(*local));
        }
        ctx.emit(I::Block(we::BlockType::Empty));
        ctx.native_fn = Some(c_functions::NativeFn {
            return_level: ctx.ctrl_depth,
            functions: functions.clone(),
            arrays: Vec::new(),
        });
        // `outputAlloc`: the variables in initialization order.
        let mut array_allocs = Vec::new();
        let mut done = Vec::new();
        let no_body: List<metamodelica::Ref<DAE::Statement>> = List::default();
        for v in &**variableDeclarations {
            let (n, t) = var_name_ty(v)?;
            let (local, _) = ctx.locals.get(&n).cloned().ok_or(NOT_LOWERED)?;
            match c_arrays::scalar_array(&t) {
                Some(_) => c_arrays::init_var(&mut ctx, v, local)?,
                None => init_var(&mut ctx, v, &mut array_allocs, &mut done, &no_body)?,
            }
        }
        // `extFunCallVardecl`: an Integer input array is packed.
        let mut packed: HashMap<String, u32> = HashMap::default();
        for a in &**extArgs {
            if let X::SIMEXTARG {
                cref,
                isInput: true,
                isArray: true,
                type_,
                ..
            } = &**a
                && matches!(c_arrays::scalar_array(&sig_ty_quiet(type_)?), Some((SigTy::Int, _)))
            {
                let n = arg_name(cref)?;
                if packed.contains_key(&n) {
                    continue;
                }
                let (local, _) = ctx.locals.get(&n).cloned().ok_or(NOT_LOWERED)?;
                let slot = c_arrays::array_slot(&mut ctx)?;
                ctx.emit(I::LocalGet(local));
                ctx.emit(I::LocalGet(slot));
                ctx.emit(call("pack_alloc_integer_array", &[A::P, A::P], None));
                packed.insert(n, slot);
            }
        }
        // `extArg` of each argument; an output scalar goes through a slot.
        let mut kinds = Vec::new();
        let mut copies: Vec<(String, u32, VTy)> = Vec::new();
        let mut strings = Vec::new();
        for a in &**extArgs {
            match &**a {
                X::SIMEXTARG {
                    cref,
                    outputIndex,
                    isArray: true,
                    type_,
                    ..
                } => {
                    let n = arg_name(cref)?;
                    let t = sig_ty_quiet(type_)?;
                    let (elem, _) = c_arrays::scalar_array(&t).ok_or(NOT_LOWERED)?;
                    let src = match packed.get(&n) {
                        Some(p) => *p,
                        None => ctx.locals.get(&n).ok_or(NOT_LOWERED)?.0,
                    };
                    let _ = (outputIndex, c_arrays::short(elem)?);
                    // `data_of_<t>_c89_array` is `(arr).data`.
                    ctx.emit(I::LocalGet(src));
                    ctx.emit(Op::PtrLoad(c_arrays::DATA));
                    kinds.push(VTy::Ptr);
                }
                X::SIMEXTARG {
                    cref,
                    isInput,
                    outputIndex,
                    type_,
                    ..
                } => {
                    let n = arg_name(cref)?;
                    let t = sig_ty_quiet(type_)?;
                    let vt = ext_vty(&t)?;
                    let (local, _) = ctx.locals.get(&n).cloned().ok_or(NOT_LOWERED)?;
                    let by_pointer = *outputIndex > 0 || (!*isInput && t != SigTy::Ptr && t != SigTy::Str);
                    if t == SigTy::Str && !by_pointer {
                        // `omc_string_data`: the bytes follow the length.
                        ctx.emit(I::LocalGet(local));
                        ctx.emit(I::I32Const(core::mem::size_of::<usize>() as i32));
                        ctx.emit(I::I32Add);
                        kinds.push(VTy::Ptr);
                    } else if by_pointer {
                        let slot = ctx.alloc_temp(VTy::Ptr);
                        ctx.emit(Op::CScratch(8));
                        ctx.emit(I::LocalTee(slot));
                        if *outputIndex == 0 {
                            // A protected variable: its value in, nothing back.
                            ctx.emit(I::LocalGet(slot));
                            ctx.emit(I::LocalGet(local));
                            ctx.emit(c_runtime::scalar_store(vt, 0));
                        } else {
                            copies.push((n, slot, vt));
                        }
                        kinds.push(VTy::Ptr);
                    } else {
                        ctx.emit(I::LocalGet(local));
                        kinds.push(vt);
                    }
                }
                X::SIMEXTARGEXP { exp, type_ } => {
                    let t = sig_ty_quiet(type_)?;
                    let vt = ext_vty(&t)?;
                    if t == SigTy::Str {
                        let s = c_runtime::emit_string(&mut ctx, exp)?;
                        ctx.emit(I::LocalGet(s));
                        ctx.emit(I::I32Const(core::mem::size_of::<usize>() as i32));
                        ctx.emit(I::I32Add);
                        strings.push(s);
                        kinds.push(VTy::Ptr);
                        continue;
                    }
                    if vt == VTy::Ptr {
                        return Err(NOT_LOWERED);
                    }
                    let w = compile_exp(&mut ctx, exp)?;
                    coerce(&mut ctx, w, t.wty());
                    kinds.push(vt);
                }
                X::SIMEXTARGSIZE { cref, exp, .. } => {
                    let n = arg_name(cref)?;
                    let (local, _) = ctx.locals.get(&n).cloned().ok_or(NOT_LOWERED)?;
                    ctx.emit(I::LocalGet(local));
                    let w = compile_exp(&mut ctx, exp)?;
                    coerce(&mut ctx, w, WTy::I32);
                    ctx.emit(call("size_of_dimension_base_array", &[A::Arr, A::I], Some(A::I)));
                    kinds.push(VTy::I32);
                }
                X::SIMNOEXTARG => return Err(NOT_LOWERED),
            }
        }
        let ret = match &**extReturn {
            X::SIMEXTARG { cref, type_, .. } => {
                let t = sig_ty_quiet(type_)?;
                Some((arg_name(cref)?, ext_vty(&t)?))
            }
            X::SIMNOEXTARG => None,
            _ => return Err(NOT_LOWERED),
        };
        ctx.emit(Op::CCall(Arc::new(CFn {
            name: extName.to_string().into(),
            params: kinds.into(),
            result: ret.as_ref().map(|(_, vt)| *vt),
            agg: None,
        })));
        // `extFunCallVarcopy`; a String output is `omc_string_new` of the
        // bytes.
        let new_string = |ctx: &mut FnCtx, t: &SigTy| {
            if *t == SigTy::Str {
                ctx.emit(call("omc_string_new", &[A::P], Some(A::P)));
            }
        };
        if let Some((n, _)) = &ret {
            let (local, t) = ctx.locals.get(n).cloned().ok_or(NOT_LOWERED)?;
            new_string(&mut ctx, &t);
            ctx.emit(I::LocalSet(local));
        }
        for (n, slot, vt) in &copies {
            let (local, t) = ctx.locals.get(n).cloned().ok_or(NOT_LOWERED)?;
            ctx.emit(I::LocalGet(*slot));
            ctx.emit(c_runtime::scalar_load(*vt, 0));
            new_string(&mut ctx, &t);
            ctx.emit(I::LocalSet(local));
        }
        for s in strings {
            c_runtime::release_string(&mut ctx, s);
        }
        for a in &**extArgs {
            if let X::SIMEXTARG {
                cref,
                isInput,
                outputIndex,
                isArray: true,
                type_,
                ..
            } = &**a
                && *outputIndex > 0
                && matches!(c_arrays::scalar_array(&sig_ty_quiet(type_)?), Some((SigTy::Int, _)))
            {
                let n = arg_name(cref)?;
                let (local, _) = ctx.locals.get(&n).cloned().ok_or(NOT_LOWERED)?;
                match (*isInput, packed.get(&n)) {
                    (true, Some(p)) => {
                        ctx.emit(I::LocalGet(*p));
                        ctx.emit(I::LocalGet(local));
                        ctx.emit(call("unpack_copy_integer_array", &[A::P, A::P], None));
                    }
                    _ => {
                        ctx.emit(I::LocalGet(local));
                        ctx.emit(call("unpack_integer_array", &[A::P], None));
                    }
                }
            }
        }
        // `varOutput` of the outputs after the first.
        for (k, ptr) in out_ptrs.iter().enumerate() {
            let (n, t) = &outs[k + 1];
            let (local, _) = ctx.locals[n].clone();
            if c_arrays::scalar_array(t).is_some() {
                c_arrays::store_output(&mut ctx, local, *ptr, t)?;
                continue;
            }
            if *t == SigTy::Str {
                c_functions::store_string_output(&mut ctx, local, *ptr);
                continue;
            }
            ctx.emit(I::LocalGet(*ptr));
            ctx.emit(I::I32Eqz);
            ctx.emit(I::I32Eqz);
            ctx.emit(I::If(we::BlockType::Empty));
            ctx.emit(I::LocalGet(*ptr));
            ctx.emit(I::LocalGet(local));
            ctx.emit(c_runtime::scalar_store(t.vty(), 0));
            ctx.emit(I::End);
        }
        ctx.emit(I::End);
        // The first output, for `omc_ret_`.
        if let Some((n, t)) = outs.first()
            && c_arrays::scalar_array(t).is_none()
        {
            let (local, _) = ctx.locals[n].clone();
            ctx.emit(I::LocalGet(1));
            ctx.emit(I::LocalGet(local));
            ctx.emit(c_runtime::scalar_store(t.vty(), frame_off(n)));
        }
        let slots = ctx.native_fn.as_ref().map(|f| f.arrays.clone()).unwrap_or_default();
        c_arrays::release_slots(&mut ctx, &slots);
        let (locals, mut ops) = ctx.finish_native();
        ops.splice(0..0, c_arrays::slot_prologue(&slots));
        c_functions::NativeFunction {
            name: body_name,
            params: vec![VTy::Ptr, VTy::Ptr],
            result: None,
            locals,
            ops,
            agg: None,
        }
    };
    Ok(vec![outer, body])
}

/// `omc_assert(threadData, info, "%s", message)`.
fn emit_message_assert(ctx: &mut FnCtx, info: &metamodelica::SourceInfo, message: &str) -> Result<()> {
    use we::Instruction as I;
    let file = openmodelica_util::Testsuite::friendly(info.fileName.clone())?;
    ctx.emit_thread_data();
    ctx.emit(Op::CStr(file.as_str().into()));
    for n in [
        info.lineNumberStart,
        info.columnNumberStart,
        info.lineNumberEnd,
        info.columnNumberEnd,
        info.isReadOnly as i32,
    ] {
        ctx.emit(I::I32Const(n));
    }
    ctx.emit(I::I32Const(0));
    ctx.emit(I::I32Const(0));
    ctx.emit(Op::CStr("".into()));
    ctx.emit(Op::CStr("".into()));
    ctx.emit(Op::CSize(0));
    ctx.emit(Op::CStr(message.into()));
    ctx.emit(call(
        "omc_assert_in_function",
        &[
            A::P,
            A::P,
            A::I,
            A::I,
            A::I,
            A::I,
            A::I,
            A::I,
            A::I,
            A::P,
            A::P,
            A::P,
            A::P,
        ],
        None,
    ));
    Ok(())
}
