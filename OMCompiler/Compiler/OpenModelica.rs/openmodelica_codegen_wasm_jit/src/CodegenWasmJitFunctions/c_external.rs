//! External "C" functions as `functionBodyExternalFunction` writes them: the
//! part inside its `setjmp` is a native function of its own, which the runtime
//! function `omc_external_call` runs; the variables pass in a frame of 8 bytes
//! each.

use super::c_arrays::{A, call};
use super::*;

const NOT_LOWERED: &str = "CodegenNative: external function not lowered";

/// Whether native code passes this variable of an external function.
fn lowered(t: &SigTy) -> bool {
    matches!(t, SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Ptr | SigTy::Str) || c_arrays::value_array(t).is_some()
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
    let f77 = language.as_str() == "FORTRAN 77";
    if *dynamicLoad || !(f77 || matches!(language.as_str(), "C" | "BUILTIN")) {
        return Err(NOT_LOWERED);
    }
    // The code of an `Include` annotation, also a header it includes, can
    // define the function static: the C body is compiled with it.
    if !(&**includes).into_iter().all(|inc| declares_only(inc)) {
        return Err(INCLUDE_KEEPS_C);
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
        });
        ctx.c_slots = arrays.clone();
        let frame = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(Op::CScratch(frame_size.max(8)));
        ctx.emit(I::LocalSet(frame));
        for (n, t) in &frame_vars {
            let (local, _) = ctx.locals[n].clone();
            let array = c_arrays::value_array(t).is_some();
            ctx.emit(I::LocalGet(frame));
            if is_input(n) || array {
                ctx.emit(I::LocalGet(local));
                ctx.emit(c_runtime::scalar_store(
                    if array { VTy::Ptr } else { t.vty() },
                    frame_off(n),
                ));
            } else {
                // A String the body assigns releases what it held.
                ctx.emit(Op::CSize(0));
                ctx.emit(Op::PtrStore(frame_off(n)));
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
            match (c_arrays::value_array(t), dest) {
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
        let slots = ctx.c_slots.clone();
        c_arrays::release_slots(&mut ctx, &slots);
        if let Some(local) = result {
            ctx.emit(I::LocalGet(local));
        }
        let (locals, ops) = ctx.finish_native();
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
        });
        // `outputAlloc`: the variables in initialization order.
        let mut array_allocs = Vec::new();
        let mut done = Vec::new();
        let no_body: List<metamodelica::Ref<DAE::Statement>> = List::default();
        for v in &**variableDeclarations {
            let (n, t) = var_name_ty(v)?;
            let (local, _) = ctx.locals.get(&n).cloned().ok_or(NOT_LOWERED)?;
            match c_arrays::value_array(&t) {
                Some(_) => c_arrays::init_var(&mut ctx, v, local)?,
                None => init_var(&mut ctx, v, &mut array_allocs, &mut done, &no_body)?,
            }
        }
        if f77 {
            emit_f77_call(&mut ctx, extName, extArgs, extReturn, &bis)?;
        } else {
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
            let mut string_arrays: Vec<(u32, u32, bool)> = Vec::new();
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
                        let (elem, _) = c_arrays::value_array(&t).ok_or(NOT_LOWERED)?;
                        let src = match packed.get(&n) {
                            Some(p) => *p,
                            None => ctx.locals.get(&n).ok_or(NOT_LOWERED)?.0,
                        };
                        // `data_of_string_c89_array`: the `char*` of the elements.
                        if *elem == SigTy::Str {
                            let c89 = ctx.alloc_temp(VTy::Ptr);
                            ctx.emit(I::LocalGet(src));
                            ctx.emit(call("data_of_string_c89_array", &[A::Arr], Some(A::P)));
                            ctx.emit(I::LocalTee(c89));
                            string_arrays.push((src, c89, *outputIndex > 0));
                            kinds.push(VTy::Ptr);
                            continue;
                        }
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
                    // A `size_t`: the size, sign-extended.
                    X::SIMEXTARGSIZE { cref, exp, .. } => {
                        let n = arg_name(cref)?;
                        let (local, _) = ctx.locals.get(&n).cloned().ok_or(NOT_LOWERED)?;
                        ctx.emit(Op::CSize(0));
                        ctx.emit(I::LocalGet(local));
                        let w = compile_exp(&mut ctx, exp)?;
                        coerce(&mut ctx, w, WTy::I32);
                        ctx.emit(call("omc_array_size_p", &[A::P, A::I], Some(A::I)));
                        ctx.emit(I::I32Add);
                        kinds.push(VTy::Ptr);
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
            // `ModelicaError` fails an assertion (#9681).
            if extName.as_str() == "ModelicaError" {
                if ret.is_some() || kinds.as_slice() != [VTy::Ptr] {
                    return Err(NOT_LOWERED);
                }
                let msg = ctx.alloc_temp(VTy::Ptr);
                ctx.emit(I::LocalSet(msg));
                emit_assert_text(&mut ctx, info, |ctx| ctx.emit(I::LocalGet(msg)))?;
            } else {
                ctx.emit(Op::CCall(Arc::new(CFn {
                    name: extName.to_string().into(),
                    params: kinds.into(),
                    result: ret.as_ref().map(|(_, vt)| *vt),
                    agg: None,
                })));
            }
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
            // `unpack_string_array` of an output, then `extFunCallFree`.
            for (arr, c89, output) in string_arrays {
                if output {
                    ctx.emit(I::LocalGet(arr));
                    ctx.emit(I::LocalGet(c89));
                    ctx.emit(call("unpack_string_array", &[A::P, A::P], None));
                }
                ctx.emit(I::LocalGet(c89));
                ctx.emit(call("omc_rc_release", &[A::P], None));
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
        }
        // `varOutput` of the outputs after the first.
        for (k, ptr) in out_ptrs.iter().enumerate() {
            let (n, t) = &outs[k + 1];
            let (local, _) = ctx.locals[n].clone();
            if c_arrays::value_array(t).is_some() {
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
            && c_arrays::value_array(t).is_none()
        {
            let (local, _) = ctx.locals[n].clone();
            ctx.emit(I::LocalGet(1));
            ctx.emit(I::LocalGet(local));
            ctx.emit(c_runtime::scalar_store(t.vty(), frame_off(n)));
        }
        let slots = ctx.c_slots.clone();
        c_arrays::release_slots(&mut ctx, &slots);
        let (locals, ops) = ctx.finish_native();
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

/// `extFunCallF77`: arrays in Fortran order in `_ext` copies, every other
/// argument by address.
fn emit_f77_call(
    ctx: &mut FnCtx,
    ext_name: &ArcStr,
    ext_args: &List<metamodelica::Ref<SimCodeFunction::SimExtArg::SimExtArg>>,
    ext_return: &SimCodeFunction::SimExtArg::SimExtArg,
    bis: &[(String, SigTy)],
) -> Result<()> {
    use SimCodeFunction::SimExtArg::SimExtArg as X;
    use we::Instruction as I;
    let local = |ctx: &FnCtx, n: &str| ctx.locals.get(n).cloned().ok_or(NOT_LOWERED);
    let scratch = |ctx: &mut FnCtx| {
        let slot = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(Op::CScratch(8));
        ctx.emit(I::LocalSet(slot));
        slot
    };
    let store = |ctx: &mut FnCtx, slot: u32, vt: VTy| {
        let value = ctx.alloc_temp(vt);
        ctx.emit(I::LocalSet(value));
        ctx.emit(I::LocalGet(slot));
        ctx.emit(I::LocalGet(value));
        ctx.emit(c_runtime::scalar_store(vt, 0));
    };
    // `extFunCallVardeclF77` and `extFunCallBiVarF77`: the Fortran copies of
    // the arrays, and a slot for each scalar output.
    let mut ext: HashMap<String, u32> = HashMap::default();
    let mut to_f77 = |ctx: &mut FnCtx, n: &str, t: &SigTy| -> Result<()> {
        if ext.contains_key(n) {
            return Ok(());
        }
        let (src, _) = local(ctx, n)?;
        let (elem, _) = c_arrays::scalar_array(t).ok_or(NOT_LOWERED)?;
        let slot = c_arrays::array_slot(ctx)?;
        ctx.emit(I::LocalGet(src));
        ctx.emit(I::LocalGet(slot));
        ctx.emit(call(
            format!("convert_alloc_{}_array_to_f77", c_arrays::short(elem)?),
            &[A::P, A::P],
            None,
        ));
        ext.insert(n.to_string(), slot);
        Ok(())
    };
    let mut outputs: Vec<(String, u32, SigTy)> = Vec::new();
    for a in &**ext_args {
        let X::SIMEXTARG {
            cref,
            isInput,
            outputIndex,
            isArray,
            type_,
            ..
        } = &**a
        else {
            continue;
        };
        let n = arg_name(cref)?;
        let t = sig_ty_quiet(type_)?;
        if *isArray && (*isInput || *outputIndex > 0) {
            to_f77(ctx, &n, &t)?;
        } else if *outputIndex > 0 && !outputs.iter().any(|(m, ..)| *m == n) {
            let vt = ext_vty(&t)?;
            let slot = scratch(ctx);
            ctx.emit(match vt {
                VTy::F64 => I::F64Const(0.0.into()),
                _ => I::I32Const(0),
            });
            store(ctx, slot, vt);
            outputs.push((n, slot, t));
        }
    }
    for (n, t) in bis {
        if c_arrays::scalar_array(t).is_some() {
            to_f77(ctx, n, t)?;
        }
    }
    // `extArgF77`.
    let mut kinds = Vec::new();
    let mut strings = Vec::new();
    for a in &**ext_args {
        match &**a {
            X::SIMEXTARG {
                cref, isArray: true, ..
            } => {
                let slot = *ext.get(&arg_name(cref)?).ok_or(NOT_LOWERED)?;
                ctx.emit(I::LocalGet(slot));
                ctx.emit(Op::PtrLoad(c_arrays::DATA));
            }
            X::SIMEXTARG {
                cref,
                outputIndex,
                type_,
                ..
            } => {
                let n = arg_name(cref)?;
                let t = sig_ty_quiet(type_)?;
                let (value, _) = local(ctx, &n)?;
                if t == SigTy::Str {
                    ctx.emit(I::LocalGet(value));
                    ctx.emit(I::I32Const(core::mem::size_of::<usize>() as i32));
                    ctx.emit(I::I32Add);
                } else if *outputIndex > 0 {
                    let (_, slot, _) = outputs.iter().find(|(m, ..)| *m == n).ok_or(NOT_LOWERED)?;
                    ctx.emit(I::LocalGet(*slot));
                } else {
                    let slot = scratch(ctx);
                    ctx.emit(I::LocalGet(value));
                    store(ctx, slot, ext_vty(&t)?);
                    ctx.emit(I::LocalGet(slot));
                }
            }
            X::SIMEXTARGEXP { exp, type_ } => {
                let t = sig_ty_quiet(type_)?;
                if t == SigTy::Str {
                    let s = c_runtime::emit_string(ctx, exp)?;
                    ctx.emit(I::LocalGet(s));
                    ctx.emit(I::I32Const(core::mem::size_of::<usize>() as i32));
                    ctx.emit(I::I32Add);
                    strings.push(s);
                } else {
                    let vt = ext_vty(&t)?;
                    if vt == VTy::Ptr {
                        return Err(NOT_LOWERED);
                    }
                    let slot = scratch(ctx);
                    let w = compile_exp(ctx, exp)?;
                    coerce(ctx, w, t.wty());
                    store(ctx, slot, vt);
                    ctx.emit(I::LocalGet(slot));
                }
            }
            X::SIMEXTARGSIZE { cref, exp, .. } => {
                let (array, _) = local(ctx, &arg_name(cref)?)?;
                let slot = scratch(ctx);
                ctx.emit(I::LocalGet(array));
                let w = compile_exp(ctx, exp)?;
                coerce(ctx, w, WTy::I32);
                ctx.emit(call("omc_array_size_p", &[A::P, A::I], Some(A::I)));
                store(ctx, slot, VTy::I32);
                ctx.emit(I::LocalGet(slot));
            }
            X::SIMNOEXTARG => return Err(NOT_LOWERED),
        }
        kinds.push(VTy::Ptr);
    }
    let ret = match ext_return {
        X::SIMEXTARG { cref, type_, .. } => {
            let t = sig_ty_quiet(type_)?;
            if c_arrays::scalar_array(&t).is_some() || t == SigTy::Str {
                return Err(NOT_LOWERED);
            }
            Some((arg_name(cref)?, ext_vty(&t)?))
        }
        X::SIMNOEXTARG => None,
        _ => return Err(NOT_LOWERED),
    };
    ctx.emit(Op::CCall(Arc::new(CFn {
        name: format!("{ext_name}_").into(),
        params: kinds.into(),
        result: ret.as_ref().map(|(_, vt)| *vt),
        agg: None,
    })));
    if let Some((n, _)) = &ret {
        let (value, _) = local(ctx, n)?;
        ctx.emit(I::LocalSet(value));
    }
    for s in strings {
        c_runtime::release_string(ctx, s);
    }
    // `extFunCallVarcopyF77`.
    for (n, slot, t) in &outputs {
        let (value, _) = local(ctx, n)?;
        ctx.emit(I::LocalGet(*slot));
        ctx.emit(c_runtime::scalar_load(ext_vty(t)?, 0));
        ctx.emit(I::LocalSet(value));
    }
    let mut copied = Vec::new();
    for a in &**ext_args {
        if let X::SIMEXTARG {
            cref,
            outputIndex,
            isArray: true,
            type_,
            ..
        } = &**a
            && *outputIndex > 0
        {
            let n = arg_name(cref)?;
            if copied.contains(&n) {
                continue;
            }
            let t = sig_ty_quiet(type_)?;
            let (elem, _) = c_arrays::scalar_array(&t).ok_or(NOT_LOWERED)?;
            let (out, _) = local(ctx, &n)?;
            ctx.emit(I::LocalGet(out));
            ctx.emit(call("omc_array_release", &[A::P], None));
            ctx.emit(I::LocalGet(*ext.get(&n).ok_or(NOT_LOWERED)?));
            ctx.emit(I::LocalGet(out));
            ctx.emit(call(
                format!("convert_alloc_{}_array_from_f77", c_arrays::short(elem)?),
                &[A::P, A::P],
                None,
            ));
            copied.push(n);
        }
    }
    Ok(())
}

/// Whether `include` only includes headers of ModelicaExternalC, which
/// declare the functions of the libraries that OpenModelica links.
/// Why an external function with the code of an `Include` annotation stays C:
/// that code is the user's C.
pub(crate) const INCLUDE_KEEPS_C: &str = "CodegenNative: external function with C code in an Include annotation";

pub(crate) fn declares_only(include: &str) -> bool {
    const HEADERS: [&str; 8] = [
        "ModelicaFFT.h",
        "ModelicaIO.h",
        "ModelicaInternal.h",
        "ModelicaMatIO.h",
        "ModelicaRandom.h",
        "ModelicaStandardTables.h",
        "ModelicaStrings.h",
        "ModelicaUtilities.h",
    ];
    include.lines().map(str::trim).filter(|l| !l.is_empty()).all(|l| {
        l.strip_prefix("#include")
            .map(|h| h.trim().trim_matches(|c| matches!(c, '"' | '<' | '>')))
            .is_some_and(|h| HEADERS.contains(&h))
    })
}

/// `omc_assert(threadData, info, "%s", message)`.
fn emit_message_assert(ctx: &mut FnCtx, info: &metamodelica::SourceInfo, message: &str) -> Result<()> {
    emit_assert_text(ctx, info, |ctx| ctx.emit(Op::CStr(message.into())))
}

/// [`emit_message_assert`] with the message that `message` pushes.
fn emit_assert_text(ctx: &mut FnCtx, info: &metamodelica::SourceInfo, message: impl FnOnce(&mut FnCtx)) -> Result<()> {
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
    // Not a warning; no head: the message alone.
    ctx.emit(I::I32Const(0));
    ctx.emit(Op::CSize(0));
    ctx.emit(Op::CStr("".into()));
    ctx.emit(Op::CStr("".into()));
    ctx.emit(Op::CSize(0));
    message(ctx);
    const PARAMS: &[A] = &[
        A::P,
        A::P,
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
        A::P,
    ];
    ctx.emit(call("omc_assert_in_function", PARAMS, None));
    Ok(())
}
