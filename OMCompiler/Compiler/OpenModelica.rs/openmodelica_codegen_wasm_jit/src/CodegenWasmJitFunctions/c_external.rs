//! External "C" functions as `functionBodyExternalFunction` writes them: the
//! part inside its `setjmp` is a native function of its own, which the runtime
//! function `omc_external_call` runs; the variables pass in a frame of 8 bytes
//! each.

use super::c_arrays::{A, call};
use super::*;
use std::collections::HashSet;

const NOT_LOWERED: &str = "CodegenNative: external function not lowered";

/// Whether native code passes this variable of an external function.
fn lowered(t: &SigTy) -> bool {
    matches!(t, SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Ptr | SigTy::Str)
        || c_arrays::value_array(t).is_some()
        || c_arrays::record_array(t).is_some()
        || c_records::layout(t).is_some()
}

/// An array argument: by pointer to its `base_array_t`.
fn is_array(t: &SigTy) -> bool {
    c_arrays::value_array(t).is_some() || c_arrays::record_array(t).is_some()
}

fn is_record(t: &SigTy) -> bool {
    matches!(t, SigTy::Record { .. })
}

/// The externals that native code calls through the wrappers of the unit that
/// compiles the `Include` code, as wasm-jit does.
#[derive(Default)]
pub(crate) struct IncludeUnit {
    /// The paths of the records whose C struct an `Include` defines.
    pub(crate) structs: HashSet<String>,
    /// Through `omc_ext_rec_<name>`: its records go in such a struct.
    pub(crate) rec: HashSet<String>,
    /// Through `omc_ext_call_<name>`: the `Include` code defines it, maybe
    /// `static` or as a macro.
    pub(crate) call: HashSet<String>,
}

/// Whether the C struct of `t` or of a record in it is in `included`.
fn included_struct(t: &SigTy, included: &HashSet<String>) -> bool {
    match t {
        SigTy::Record { path, fields } => {
            included.contains(path.as_str()) || fields.iter().any(|(_, ft)| included_struct(ft, included))
        }
        _ => false,
    }
}

/// Where an argument of the external call is: a local, or the address of a
/// member of a record.
#[derive(Clone, Copy)]
enum Place {
    Local(u32),
    Mem(u32),
}

impl Place {
    /// The address of a record or array.
    fn ptr(self) -> u32 {
        match self {
            Place::Local(l) | Place::Mem(l) => l,
        }
    }

    fn load(self, ctx: &mut FnCtx, vt: VTy) {
        match self {
            Place::Local(l) => ctx.emit(we::Instruction::LocalGet(l)),
            Place::Mem(a) => {
                ctx.emit(we::Instruction::LocalGet(a));
                ctx.emit(c_runtime::scalar_load(vt, 0));
            }
        }
    }

    fn store(self, ctx: &mut FnCtx, t: &SigTy, v: u32) {
        use we::Instruction as I;
        match self {
            Place::Local(l) => {
                ctx.emit(I::LocalGet(v));
                ctx.emit(I::LocalSet(l));
            }
            Place::Mem(a) if *t == SigTy::Str => c_runtime::emit_string_move(ctx, a, v),
            Place::Mem(a) => {
                ctx.emit(I::LocalGet(a));
                ctx.emit(I::LocalGet(v));
                ctx.emit(c_runtime::scalar_store(t.vty(), 0));
            }
        }
    }
}

/// The place and type of `cref`: a variable, or `r.m` of a record `r`.
fn place(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<(Place, SigTy)> {
    use we::Instruction as I;
    let DAE::ComponentRef::CREF_QUAL {
        ident,
        subscriptLst,
        componentRef,
        ..
    } = cref
    else {
        let (local, t) = ctx.locals.get(&arg_name(cref)?).cloned().ok_or(NOT_LOWERED)?;
        return Ok((Place::Local(local), t));
    };
    let (base, mut t) = ctx.locals.get(ident.as_str()).cloned().ok_or(NOT_LOWERED)?;
    if !subscriptLst.is_empty() {
        return Err(NOT_LOWERED);
    }
    let mut off = 0;
    let mut rest = componentRef;
    loop {
        let (name, subs, next) = match &**rest {
            DAE::ComponentRef::CREF_QUAL {
                ident,
                subscriptLst,
                componentRef,
                ..
            } => (ident, subscriptLst, Some(componentRef)),
            DAE::ComponentRef::CREF_IDENT {
                ident, subscriptLst, ..
            } => (ident, subscriptLst, None),
            _ => return Err(NOT_LOWERED),
        };
        let l = c_records::layout(&t).ok_or(NOT_LOWERED)?;
        let (_, mt, moff) = l
            .members
            .iter()
            .find(|(m, _, _)| m.as_str() == name.as_str())
            .ok_or(NOT_LOWERED)?;
        if !subs.is_empty() {
            return Err(NOT_LOWERED);
        }
        off += moff;
        t = mt.clone();
        match next {
            Some(n) => rest = n,
            None => break,
        }
    }
    let a = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(base));
    ctx.emit(I::I32Const(off as i32));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(a));
    Ok((Place::Mem(a), t))
}

fn zero(ctx: &mut FnCtx, p: u32, l: &c_records::Layout) {
    use we::Instruction as I;
    for (off, vt) in &l.scalars {
        ctx.emit(I::LocalGet(p));
        match vt {
            VTy::F64 => ctx.emit(I::F64Const(0.0f64.into())),
            VTy::I32 => ctx.emit(I::I32Const(0)),
            _ => ctx.emit(Op::CSize(0)),
        }
        ctx.emit(c_runtime::scalar_store(*vt, *off));
    }
}

/// `memcpy(dst, src, sizeof(R))` of the scalars of `l`.
fn move_struct(ctx: &mut FnCtx, src: u32, dst: u32, l: &c_records::Layout) {
    use we::Instruction as I;
    for (off, vt) in &l.scalars {
        ctx.emit(I::LocalGet(dst));
        ctx.emit(I::LocalGet(src));
        ctx.emit(c_runtime::scalar_load(*vt, *off));
        ctx.emit(c_runtime::scalar_store(*vt, *off));
    }
}

/// `extArg` of an array of records: their C structs, after the count of
/// elements that the wrapper of a struct an `Include` defines reads. Each is
/// a copy (`<R>_copy_to_external_p`) for an input, else zero.
/// Returns the allocation and the address of the first struct.
fn emit_struct_array(ctx: &mut FnCtx, arr: u32, rec: &SigTy, input: bool) -> Result<(u32, u32)> {
    use we::Instruction as I;
    let l = c_records::layout(rec).ok_or(NOT_LOWERED)?;
    let (n, base, ext) = (
        ctx.alloc_temp(WTy::I32),
        ctx.alloc_temp(VTy::Ptr),
        ctx.alloc_temp(VTy::Ptr),
    );
    ctx.emit(I::LocalGet(arr));
    ctx.emit(call("omc_array_nr_of_elements_p", &[A::P], Some(A::I)));
    ctx.emit(I::LocalSet(n));
    // calloc(1, 8 + n * size), with size_t arguments.
    ctx.emit(Op::CSize(1));
    ctx.emit(Op::CSize(8));
    ctx.emit(I::LocalGet(n));
    ctx.emit(I::I32Const(l.size as i32));
    ctx.emit(I::I32Mul);
    ctx.emit(I::I32Add);
    ctx.emit(call("calloc", &[A::P, A::P], Some(A::P)));
    ctx.emit(I::LocalSet(base));
    ctx.emit(I::LocalGet(base));
    ctx.emit(Op::CSize(0));
    ctx.emit(I::LocalGet(n));
    ctx.emit(I::I32Add);
    ctx.emit(Op::PtrStore(0));
    ctx.emit(I::LocalGet(base));
    ctx.emit(I::I32Const(8));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(ext));
    if input {
        let to = c_records::copy_external_fn(rec, true)?;
        emit_each_element(ctx, arr, ext, n, l.size, |ctx, src, dst| {
            ctx.emit(I::LocalGet(src));
            ctx.emit(I::LocalGet(dst));
            ctx.emit(call(to.clone(), &[A::P, A::P], None));
        });
    }
    Ok((base, ext))
}

/// `extArg` of a String array: `data_of_string_c89_array`'s `const char**`,
/// after the element count like [`emit_struct_array`], which a host that
/// copies the strings needs. Returns the allocation and the `const char**`.
fn emit_string_array(ctx: &mut FnCtx, arr: u32) -> (u32, u32) {
    use we::Instruction as I;
    let ptr = c_layout::ptr_size();
    let (n, base, ext, s) = (
        ctx.alloc_temp(WTy::I32),
        ctx.alloc_temp(VTy::Ptr),
        ctx.alloc_temp(VTy::Ptr),
        ctx.alloc_temp(VTy::Ptr),
    );
    ctx.emit(I::LocalGet(arr));
    ctx.emit(call("omc_array_nr_of_elements_p", &[A::P], Some(A::I)));
    ctx.emit(I::LocalSet(n));
    ctx.emit(Op::CSize(1));
    ctx.emit(Op::CSize(8));
    ctx.emit(I::LocalGet(n));
    ctx.emit(I::I32Const(ptr as i32));
    ctx.emit(I::I32Mul);
    ctx.emit(I::I32Add);
    ctx.emit(call("calloc", &[A::P, A::P], Some(A::P)));
    ctx.emit(I::LocalSet(base));
    ctx.emit(I::LocalGet(base));
    ctx.emit(Op::CSize(0));
    ctx.emit(I::LocalGet(n));
    ctx.emit(I::I32Add);
    ctx.emit(Op::PtrStore(0));
    ctx.emit(I::LocalGet(base));
    ctx.emit(I::I32Const(8));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(ext));
    // `omc_string_data`; an unset element stays NULL.
    emit_each_element(ctx, arr, ext, n, ptr, |ctx, elem, c| {
        ctx.emit(I::LocalGet(elem));
        ctx.emit(Op::PtrLoad(0));
        ctx.emit(I::LocalTee(s));
        ctx.emit(I::I32Eqz);
        ctx.emit(I::I32Eqz);
        ctx.emit(I::If(we::BlockType::Empty));
        ctx.emit(I::LocalGet(c));
        ctx.emit(I::LocalGet(s));
        ctx.emit(I::I32Const(ptr as i32));
        ctx.emit(I::I32Add);
        ctx.emit(Op::PtrStore(0));
        ctx.emit(I::End);
    });
    (base, ext)
}

/// `extFunCallVarcopy` of an array of records: each C struct back into its
/// element (`<R>_copy_from_external_p`).
fn emit_struct_array_back(ctx: &mut FnCtx, ext: u32, arr: u32, rec: &SigTy) -> Result<()> {
    use we::Instruction as I;
    let l = c_records::layout(rec).ok_or(NOT_LOWERED)?;
    let n = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::LocalGet(arr));
    ctx.emit(call("omc_array_nr_of_elements_p", &[A::P], Some(A::I)));
    ctx.emit(I::LocalSet(n));
    let from = c_records::copy_external_fn(rec, false)?;
    emit_each_element(ctx, arr, ext, n, l.size, |ctx, elem, c| {
        ctx.emit(I::LocalGet(c));
        ctx.emit(I::LocalGet(elem));
        ctx.emit(call(from.clone(), &[A::P, A::P], None));
    });
    Ok(())
}

/// `body(element of arr, struct of ext)` for each of the `n` elements of
/// `size` bytes.
fn emit_each_element(
    ctx: &mut FnCtx,
    arr: u32,
    ext: u32,
    n: u32,
    size: u32,
    mut body: impl FnMut(&mut FnCtx, u32, u32),
) {
    use we::Instruction as I;
    let (k, elem, c) = (
        ctx.alloc_temp(WTy::I32),
        ctx.alloc_temp(VTy::Ptr),
        ctx.alloc_temp(VTy::Ptr),
    );
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(k));
    ctx.emit(I::Block(we::BlockType::Empty));
    ctx.emit(I::Loop(we::BlockType::Empty));
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::LocalGet(n));
    ctx.emit(I::I32GeS);
    ctx.emit(I::BrIf(1));
    ctx.emit(I::LocalGet(arr));
    ctx.emit(Op::PtrLoad(c_arrays::data_off()));
    ctx.emit(I::LocalGet(k));
    ctx.emit(Op::PtrIndex(size));
    ctx.emit(I::LocalSet(elem));
    ctx.emit(I::LocalGet(ext));
    ctx.emit(I::LocalGet(k));
    ctx.emit(Op::PtrIndex(size));
    ctx.emit(I::LocalSet(c));
    body(ctx, elem, c);
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(k));
    ctx.emit(I::Br(0));
    ctx.emit(I::End);
    ctx.emit(I::End);
}

/// The return of the external call: a scalar, or a struct that goes to the
/// address `ext`, then into the record at `rec`.
enum Ret {
    Scalar(Place, SigTy, VTy),
    Record {
        ext: u32,
        rec: u32,
        t: SigTy,
        agg: Arc<CAgg>,
    },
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
    unit: &IncludeUnit,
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
    let named = |vars: &List<metamodelica::Ref<SimCodeFunction::Variable::Variable>>| {
        (&**vars)
            .into_iter()
            .map(|v| var_name_ty(v))
            .collect::<Result<Vec<_>>>()
    };
    let ins = named(funArgs)?;
    let outs = named(outVars)?;
    let bis = named(biVars)?;
    let all = || ins.iter().chain(&outs).chain(&bis);
    if !all().all(|(_, t)| lowered(t)) || (f77 && all().any(|(_, t)| is_record(t))) {
        return Err(NOT_LOWERED);
    }
    let target = match (
        unit.rec.contains(extName.as_str()),
        unit.call.contains(extName.as_str()),
    ) {
        (true, _) => format!("{}{extName}", openmodelica_wasm_jit::model::EXT_REC_PREFIX),
        (false, true) => format!("{}{extName}", openmodelica_wasm_jit::model::EXT_CALL_PREFIX),
        (false, false) => extName.to_string(),
    };
    if !unit.rec.contains(extName.as_str()) && all().any(|(_, t)| included_struct(t, &unit.structs)) {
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
        for (n, t) in outs.iter().chain(&bis).filter(|(_, t)| !is_record(t)) {
            c_functions::variable(n, t, n_params, &mut extra_locals, &mut locals, &mut flat, &mut arrays)?;
        }
        let mut ctx = c_functions::native_ctx(locals, extra_locals, n_params, flat, thread_data);
        ctx.native_fn = Some(c_functions::NativeFn {
            return_level: 0,
            functions: functions.clone(),
            stack_arrays: HashMap::default(),
        });
        ctx.c_slots = arrays.clone();
        // A record output is zeroed memory: the result of the call for the
        // first output.
        for (n, t) in outs.iter().chain(&bis) {
            if !is_record(t) || ctx.locals.contains_key(n) {
                continue;
            }
            let l = c_records::layout(t).ok_or(NOT_LOWERED)?;
            let p = match outs.first() {
                Some((first, _)) if first == n && dest => 0,
                Some((first, _)) if first == n => return Err(NOT_LOWERED),
                _ => {
                    let p = ctx.alloc_temp(VTy::Ptr);
                    ctx.emit(Op::CScratch(l.size.max(8)));
                    ctx.emit(I::LocalSet(p));
                    p
                }
            };
            zero(&mut ctx, p, &l);
            ctx.locals.insert(n.clone(), (p, t.clone()));
        }
        let frame = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(Op::CScratch(frame_size.max(8)));
        ctx.emit(I::LocalSet(frame));
        for (n, t) in &frame_vars {
            let (local, _) = ctx.locals[n].clone();
            let by_ptr = is_array(t) || is_record(t);
            ctx.emit(I::LocalGet(frame));
            if is_input(n) || by_ptr {
                ctx.emit(I::LocalGet(local));
                ctx.emit(c_runtime::scalar_store(
                    if by_ptr { VTy::Ptr } else { t.vty() },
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
            match (is_array(t), dest) {
                (true, true) => c_arrays::move_to(&mut ctx, local, 0),
                (false, true) if is_record(t) => {}
                (false, false) => {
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
        let mut ctx = c_functions::native_ctx(locals, extra_locals, n_params, HashMap::default(), 0);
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
            stack_arrays: HashMap::default(),
        });
        // `outputAlloc`: the variables in initialization order.
        let mut done = Vec::new();
        let no_body: List<metamodelica::Ref<DAE::Statement>> = List::default();
        for v in &**variableDeclarations {
            let (n, t) = var_name_ty(v)?;
            let (local, _) = ctx.locals.get(&n).cloned().ok_or(NOT_LOWERED)?;
            match c_arrays::value_array(&t) {
                Some(_) => c_arrays::init_var(&mut ctx, v, local, false, false)?,
                None if c_arrays::record_array(&t).is_some() => c_arrays::init_record_array(&mut ctx, v, local)?,
                None if is_record(&t) => {
                    if is_input(&n) {
                        continue;
                    }
                    if matches!(
                        &**v,
                        SimCodeFunction::Variable::Variable::VARIABLE { value: Some(_), .. }
                    ) {
                        return Err(NOT_LOWERED);
                    }
                    c_records::init_var(&mut ctx, v, local)?;
                }
                None => init_var(&mut ctx, v, &mut done, &no_body)?,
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
                    let n = sim_cref_key(cref)?;
                    if packed.contains_key(&n) {
                        continue;
                    }
                    let local = place(&mut ctx, cref)?.0.ptr();
                    let slot = c_arrays::array_slot(&mut ctx)?;
                    ctx.emit(I::LocalGet(local));
                    ctx.emit(I::LocalGet(slot));
                    ctx.emit(call("pack_alloc_integer_array", &[A::P, A::P], None));
                    packed.insert(n, slot);
                }
            }
            // A struct result goes to the address of parameter 0.
            let mut kinds = Vec::new();
            let ret = match &**extReturn {
                X::SIMEXTARG { cref, type_, .. } => {
                    let (p, t) = place(&mut ctx, cref)?;
                    match c_records::layout(&t) {
                        // C returns nothing for a struct without members.
                        Some(l) if is_record(&t) && l.size == 0 => None,
                        Some(l) if is_record(&t) => {
                            let ext = ctx.alloc_temp(VTy::Ptr);
                            ctx.emit(Op::CScratch(l.size.max(8)));
                            ctx.emit(I::LocalTee(ext));
                            kinds.push(VTy::Ptr);
                            let agg = Arc::new(CAgg {
                                size: l.size,
                                fields: l.scalars.clone(),
                            });
                            Some(Ret::Record {
                                ext,
                                rec: p.ptr(),
                                t,
                                agg,
                            })
                        }
                        _ => {
                            let t = sig_ty_quiet(type_)?;
                            let vt = ext_vty(&t)?;
                            Some(Ret::Scalar(p, t, vt))
                        }
                    }
                }
                X::SIMNOEXTARG => None,
                _ => return Err(NOT_LOWERED),
            };
            // `extArg` of each argument; an output scalar goes through a slot,
            // a record through its C struct.
            let mut copies: Vec<(Place, SigTy, u32)> = Vec::new();
            // (array, allocation, C structs, record, output)
            let mut struct_arrays: Vec<(u32, u32, u32, SigTy, bool)> = Vec::new();
            let mut strings = Vec::new();
            let mut string_arrays: Vec<(u32, u32, u32, bool)> = Vec::new();
            for a in &**extArgs {
                match &**a {
                    X::SIMEXTARG {
                        cref,
                        isInput,
                        outputIndex,
                        isArray: true,
                        type_,
                        ..
                    } => {
                        let t = sig_ty_quiet(type_)?;
                        let src = match packed.get(&sim_cref_key(cref)?) {
                            Some(p) => *p,
                            None => place(&mut ctx, cref)?.0.ptr(),
                        };
                        // An array of records: the array of their C structs.
                        if let Some((rec, _)) = c_arrays::record_array(&t) {
                            let (base, ext) = emit_struct_array(&mut ctx, src, rec, *isInput || *outputIndex == 0)?;
                            struct_arrays.push((src, base, ext, rec.clone(), *outputIndex > 0));
                            ctx.emit(I::LocalGet(ext));
                            kinds.push(VTy::Ptr);
                            continue;
                        }
                        let (elem, _) = c_arrays::value_array(&t).ok_or(NOT_LOWERED)?;
                        if *elem == SigTy::Str {
                            let (base, ext) = emit_string_array(&mut ctx, src);
                            string_arrays.push((src, base, ext, *outputIndex > 0));
                            ctx.emit(I::LocalGet(ext));
                            kinds.push(VTy::Ptr);
                            continue;
                        }
                        let _ = (outputIndex, c_arrays::short(elem)?);
                        // `data_of_<t>_c89_array` is `(arr).data`.
                        ctx.emit(I::LocalGet(src));
                        ctx.emit(Op::PtrLoad(c_arrays::data_off()));
                        kinds.push(VTy::Ptr);
                    }
                    X::SIMEXTARG {
                        cref,
                        isInput,
                        outputIndex,
                        type_,
                        ..
                    } => {
                        let (p, pt) = place(&mut ctx, cref)?;
                        if let (true, Some(l)) = (is_record(&pt), c_records::layout(&pt)) {
                            let ext = ctx.alloc_temp(VTy::Ptr);
                            ctx.emit(Op::CScratch(l.size.max(8)));
                            ctx.emit(I::LocalSet(ext));
                            if *isInput || *outputIndex == 0 {
                                ctx.emit(I::LocalGet(p.ptr()));
                                ctx.emit(I::LocalGet(ext));
                                ctx.emit(call(c_records::copy_external_fn(&pt, true)?, &[A::P, A::P], None));
                            } else {
                                zero(&mut ctx, ext, &l);
                            }
                            if *outputIndex > 0 {
                                copies.push((p, pt, ext));
                            }
                            ctx.emit(I::LocalGet(ext));
                            kinds.push(VTy::Ptr);
                            continue;
                        }
                        let t = sig_ty_quiet(type_)?;
                        let vt = ext_vty(&t)?;
                        let by_pointer = *outputIndex > 0 || (!*isInput && t != SigTy::Ptr && t != SigTy::Str);
                        if t == SigTy::Str && !by_pointer {
                            // `omc_string_data`: the bytes follow the length.
                            p.load(&mut ctx, VTy::Ptr);
                            ctx.emit(I::I32Const(c_layout::ptr_size() as i32));
                            ctx.emit(I::I32Add);
                            kinds.push(VTy::Ptr);
                        } else if by_pointer {
                            let slot = ctx.alloc_temp(VTy::Ptr);
                            ctx.emit(Op::CScratch(8));
                            ctx.emit(I::LocalTee(slot));
                            if *outputIndex == 0 {
                                // A protected variable: its value in, nothing back.
                                ctx.emit(I::LocalGet(slot));
                                p.load(&mut ctx, vt);
                                ctx.emit(c_runtime::scalar_store(vt, 0));
                            } else {
                                copies.push((p, t, slot));
                            }
                            kinds.push(VTy::Ptr);
                        } else {
                            p.load(&mut ctx, vt);
                            kinds.push(vt);
                        }
                    }
                    X::SIMEXTARGEXP { exp, type_ } => {
                        let t = sig_ty_quiet(type_)?;
                        let vt = ext_vty(&t)?;
                        if t == SigTy::Str {
                            let s = c_runtime::emit_string(&mut ctx, exp)?;
                            ctx.emit(I::LocalGet(s));
                            ctx.emit(I::I32Const(c_layout::ptr_size() as i32));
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
                        let local = place(&mut ctx, cref)?.0.ptr();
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
            // `ModelicaError` fails an assertion (#9681).
            if extName.as_str() == "ModelicaError" {
                if ret.is_some() || kinds.as_slice() != [VTy::Ptr] {
                    return Err(NOT_LOWERED);
                }
                let msg = ctx.alloc_temp(VTy::Ptr);
                ctx.emit(I::LocalSet(msg));
                emit_assert_text(&mut ctx, info, |ctx| ctx.emit(I::LocalGet(msg)))?;
            } else {
                let (result, agg) = match &ret {
                    Some(Ret::Scalar(_, _, vt)) => (Some(*vt), None),
                    Some(Ret::Record { agg, .. }) => (
                        None,
                        Some(Arc::new(CAggSig {
                            params: vec![None; kinds.len()],
                            result: Some(agg.clone()),
                            ..CAggSig::default()
                        })),
                    ),
                    None => (None, None),
                };
                ctx.emit(Op::CCall(Arc::new(CFn {
                    name: target.clone().into(),
                    params: kinds.into(),
                    result,
                    agg,
                })));
            }
            let result = match &ret {
                Some(Ret::Scalar(_, _, vt)) => {
                    let r = ctx.alloc_temp(*vt);
                    ctx.emit(I::LocalSet(r));
                    Some(r)
                }
                _ => None,
            };
            // `extFunCallVarcopy`, then the result; a String output is
            // `omc_string_new` of the bytes.
            let assign = |ctx: &mut FnCtx, p: Place, t: &SigTy, v: u32| {
                if *t == SigTy::Str {
                    ctx.emit(I::LocalGet(v));
                    ctx.emit(call("omc_string_new", &[A::P], Some(A::P)));
                    ctx.emit(I::LocalSet(v));
                }
                p.store(ctx, t, v);
            };
            for (p, t, slot) in &copies {
                if is_record(t) {
                    ctx.emit(I::LocalGet(*slot));
                    ctx.emit(I::LocalGet(p.ptr()));
                    ctx.emit(call(c_records::copy_external_fn(t, false)?, &[A::P, A::P], None));
                    continue;
                }
                let v = ctx.alloc_temp(t.vty());
                ctx.emit(I::LocalGet(*slot));
                ctx.emit(c_runtime::scalar_load(ext_vty(t)?, 0));
                ctx.emit(I::LocalSet(v));
                assign(&mut ctx, *p, t, v);
            }
            match (&ret, result) {
                (Some(Ret::Scalar(p, t, _)), Some(r)) => assign(&mut ctx, *p, t, r),
                (Some(Ret::Record { ext, rec, t, .. }), _) => {
                    ctx.emit(I::LocalGet(*ext));
                    ctx.emit(I::LocalGet(*rec));
                    ctx.emit(call(c_records::copy_external_fn(t, false)?, &[A::P, A::P], None));
                }
                _ => {}
            }
            for (arr, base, ext, rec, output) in struct_arrays {
                if output {
                    emit_struct_array_back(&mut ctx, ext, arr, &rec)?;
                }
                ctx.emit(I::LocalGet(base));
                ctx.emit(call("free", &[A::P], None));
            }
            for s in strings {
                c_runtime::release_string(&mut ctx, s);
            }
            for (arr, base, ext, output) in string_arrays {
                if output {
                    ctx.emit(I::LocalGet(arr));
                    ctx.emit(I::LocalGet(ext));
                    ctx.emit(call("unpack_string_array", &[A::P, A::P], None));
                }
                ctx.emit(I::LocalGet(base));
                ctx.emit(call("free", &[A::P], None));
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
                    let n = sim_cref_key(cref)?;
                    let local = place(&mut ctx, cref)?.0.ptr();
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
            if is_array(t) {
                c_arrays::store_output(&mut ctx, local, *ptr, t)?;
                continue;
            }
            if *t == SigTy::Str {
                c_functions::store_string_output(&mut ctx, local, *ptr);
                continue;
            }
            if let (true, Some(l)) = (is_record(t), c_records::layout(t)) {
                ctx.emit(I::LocalGet(*ptr));
                ctx.emit(I::I32Eqz);
                ctx.emit(I::I32Eqz);
                ctx.emit(I::If(we::BlockType::Empty));
                move_struct(&mut ctx, local, *ptr, &l);
                ctx.emit(I::End);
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
            && !is_array(t)
            && !is_record(t)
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
            name: body_name.clone(),
            params: vec![VTy::Ptr, VTy::Ptr],
            result: None,
            locals,
            ops,
            agg: None,
        }
    };
    if !c_layout::is_wasm32() {
        return Ok(vec![outer, body]);
    }
    let inner = format!("{body_name}_body");
    let guard = exception_guard(body_name, &inner, extName);
    Ok(vec![outer, guard, c_functions::NativeFunction { name: inner, ..body }])
}

/// In wasm a C++ exception the external function does not catch would unwind
/// through the runtime: `omc_ext_try` runs the body `inner(threadData, frame)`
/// and stops one, which then fails the call as a `ModelicaError`.
fn exception_guard(name: String, inner: &str, ext_name: &str) -> c_functions::NativeFunction {
    use we::Instruction as I;
    let ops = vec![
        Op::CFnAddr(Arc::new(CFn {
            name: inner.to_string().into(),
            params: (&[VTy::Ptr, VTy::Ptr][..]).into(),
            result: None,
            agg: None,
        })),
        I::LocalGet(0).into(),
        I::LocalGet(1).into(),
        call("omc_ext_try", &[A::P, A::P, A::P], Some(A::I)),
        I::If(we::BlockType::Empty).into(),
        Op::CStr(format!("external function `{ext_name}` ended with an exception it did not catch").into()),
        call("ModelicaError", &[A::P], None),
        I::End.into(),
        I::End.into(),
    ];
    c_functions::NativeFunction {
        name,
        params: vec![VTy::Ptr, VTy::Ptr],
        result: None,
        locals: Vec::new(),
        ops,
        agg: None,
    }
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
                ctx.emit(Op::PtrLoad(c_arrays::data_off()));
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
                let (value, _) = local(ctx, &n)?;
                if t == SigTy::Str {
                    if !*isInput {
                        // Writable (MLS 3.7, section 12.9.1): the value may be a shared literal.
                        let old = ctx.alloc_temp(VTy::Ptr);
                        ctx.emit(I::LocalGet(value));
                        ctx.emit(I::LocalSet(old));
                        ctx.emit(I::LocalGet(old));
                        ctx.emit(I::I32Const(c_layout::ptr_size() as i32));
                        ctx.emit(I::I32Add);
                        ctx.emit(I::LocalGet(old));
                        ctx.emit(Op::PtrLoad(0));
                        ctx.emit(call("omc_string_new_len", &[A::P, A::P], Some(A::P)));
                        ctx.emit(I::LocalSet(value));
                        c_runtime::release_string(ctx, old);
                    }
                    ctx.emit(I::LocalGet(value));
                    ctx.emit(I::I32Const(c_layout::ptr_size() as i32));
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
                    ctx.emit(I::I32Const(c_layout::ptr_size() as i32));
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
