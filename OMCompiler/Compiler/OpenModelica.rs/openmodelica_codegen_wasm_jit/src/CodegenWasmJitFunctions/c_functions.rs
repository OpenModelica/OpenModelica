//! Modelica functions with the ABI of `_functions.c`: `omc_<path>(threadData,
//! inputs, pointers to the outputs after the first)` returns the first output.

use super::*;

/// What the body of a function of `_functions.c` needs.
pub(crate) struct NativeFn {
    /// The level of the block whose end is C's `_return:`.
    pub(super) return_level: u32,
    /// The generated functions a call can reach.
    pub(super) functions: Arc<HashMap<String, c_runtime::CFunction>>,
    /// The locals that point at the `base_array_t`s of the function.
    pub(super) arrays: Vec<u32>,
}

pub(crate) struct NativeFunction {
    pub(crate) name: String,
    pub(crate) params: Vec<VTy>,
    pub(crate) result: Option<VTy>,
    pub(crate) locals: Vec<VTy>,
    pub(crate) ops: Vec<Op>,
    pub(crate) agg: Option<Arc<CAggSig>>,
}

const NOT_LOWERED: &str = "CodegenNative: function with a variable of a type that is not lowered";

/// A variable of the function: a local, or one local per field of a record.
pub(super) fn variable(
    name: &str,
    t: &SigTy,
    n_params: u32,
    extra_locals: &mut Vec<VTy>,
    locals: &mut HashMap<String, (u32, SigTy)>,
    flat: &mut HashMap<String, FlatVar>,
    arrays: &mut Vec<u32>,
) -> Result<Vec<u32>> {
    if let Some((slot, _)) = locals.get(name) {
        return Ok(vec![*slot]);
    }
    if let Some(v) = flat.get(name) {
        return Ok(v.locals.clone());
    }
    let mut alloc = |vt: VTy| {
        extra_locals.push(vt);
        n_params + extra_locals.len() as u32 - 1
    };
    match flat_fields(t) {
        Some(fields) => {
            let vars: Vec<u32> = fields.iter().map(|(_, ft)| alloc(ft.vty())).collect();
            flat.insert(
                name.to_string(),
                FlatVar {
                    fields: fields.clone(),
                    locals: vars.clone(),
                },
            );
            Ok(vars)
        }
        None if c_runtime::c_value(t) => {
            let slot = alloc(t.vty());
            if c_arrays::scalar_array(t).is_some() {
                arrays.push(slot);
            }
            locals.insert(name.to_string(), (slot, t.clone()));
            Ok(vec![slot])
        }
        None => Err(NOT_LOWERED),
    }
}

/// `functionBodyRecordConstructor`: the inputs into the fields of the record;
/// the other fields are not set.
fn compile_native_constructor(
    name: &Absyn::Path,
    fun_args: &List<metamodelica::Ref<SimCodeFunction::Variable::Variable>>,
) -> Result<NativeFunction> {
    use we::Instruction as I;
    let path = AbsynUtil::pathString(metamodelica::Ref::new(name.clone()), arcstr::literal!("."), true, false)?;
    let decl = record_decl_fields(&path).ok_or("CodegenNative: record without a declaration")?;
    let fields = decl
        .iter()
        .map(|f| Ok((f.name.clone(), sig_ty_quiet(&f.ty)?)))
        .collect::<Result<Vec<_>>>()?;
    let record = SigTy::Record {
        path: path.as_str().into(),
        fields: Arc::new(fields.clone()),
    };
    let Some(flat) = flat_fields(&record).cloned() else {
        return Err(NOT_LOWERED);
    };
    let layout = c_runtime::c_struct(&flat);
    let ins = (&**fun_args)
        .into_iter()
        .map(|v| var_name_ty(v))
        .collect::<Result<Vec<_>>>()?;
    if !ins
        .iter()
        .all(|(_, t)| matches!(t, SigTy::Real | SigTy::Int | SigTy::Bool))
    {
        return Err(NOT_LOWERED);
    }
    let mut c_name = String::from("omc_");
    c_runtime::underscore_path(name, &mut c_name);
    let in_tys: Vec<SigTy> = ins.iter().map(|(_, t)| t.clone()).collect();
    let sig = c_runtime::c_signature(c_name.clone(), &in_tys, &[record]);
    let mut ops: Vec<Op> = Vec::new();
    for (k, (n, t)) in ins.iter().enumerate() {
        let i = flat
            .iter()
            .position(|(f, _)| f.as_str() == n)
            .ok_or("CodegenNative: constructor input is not a field")?;
        let (off, vt) = layout.fields[i];
        if vt != t.vty() {
            return Err("CodegenNative: constructor input of another type than its field");
        }
        ops.push(I::LocalGet(0).into());
        ops.push(I::LocalGet(2 + k as u32).into());
        ops.push(c_runtime::scalar_store(vt, off));
    }
    ops.push(I::End.into());
    Ok(NativeFunction {
        name: c_name,
        params: sig.params.to_vec(),
        result: sig.result,
        locals: Vec::new(),
        ops,
        agg: sig.agg.clone(),
    })
}

pub(crate) fn compile_native_function(
    f: &SimCodeFunction::Function::Function,
    functions: &Arc<HashMap<String, c_runtime::CFunction>>,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Result<NativeFunction> {
    use we::Instruction as I;
    let (name, outVars, functionArguments, variableDeclarations, body) = match f {
        SimCodeFunction::Function::Function::FUNCTION {
            name,
            outVars,
            functionArguments,
            variableDeclarations,
            body,
            ..
        } => (name, outVars, functionArguments, variableDeclarations, body),
        SimCodeFunction::Function::Function::RECORD_CONSTRUCTOR { name, funArgs, .. } => {
            return compile_native_constructor(name, funArgs);
        }
        _ => return Err("CodegenNative: only a function with an algorithm is lowered"),
    };
    let ins = (&**functionArguments)
        .into_iter()
        .map(|v| var_name_ty(v))
        .collect::<Result<Vec<_>>>()?;
    let outs = (&**outVars)
        .into_iter()
        .map(|v| var_name_ty(v))
        .collect::<Result<Vec<_>>>()?;
    if !ins.iter().chain(&outs).all(|(_, t)| c_runtime::c_value(t)) {
        return Err(NOT_LOWERED);
    }
    let mut c_name = String::from("omc_");
    c_runtime::underscore_path(name, &mut c_name);
    let in_tys: Vec<SigTy> = ins.iter().map(|(_, t)| t.clone()).collect();
    let out_tys: Vec<SigTy> = outs.iter().map(|(_, t)| t.clone()).collect();
    let sig = c_runtime::c_signature(c_name.clone(), &in_tys, &out_tys);
    let dest = sig.agg.as_ref().is_some_and(|a| a.result.is_some());
    let thread_data = dest as u32;
    let first_in = thread_data + 1;
    let n_params = sig.params.len() as u32;
    let out_ptrs: Vec<u32> = (1..outs.len() as u32)
        .map(|k| first_in + ins.len() as u32 + k - 1)
        .collect();

    let mut extra_locals = Vec::new();
    let mut locals: HashMap<String, (u32, SigTy)> = HashMap::default();
    let mut flat: HashMap<String, FlatVar> = HashMap::default();
    let mut struct_ins = Vec::new();
    let mut arrays = Vec::new();
    for (k, (n, t)) in ins.iter().enumerate() {
        let p = first_in + k as u32;
        match flat_fields(t) {
            Some(_) => struct_ins.push((
                p,
                t.clone(),
                variable(n, t, n_params, &mut extra_locals, &mut locals, &mut flat, &mut arrays)?,
            )),
            None => {
                locals.insert(n.clone(), (p, t.clone()));
            }
        }
    }
    let mut out_vals = Vec::new();
    for (n, t) in &outs {
        out_vals.push(variable(
            n,
            t,
            n_params,
            &mut extra_locals,
            &mut locals,
            &mut flat,
            &mut arrays,
        )?);
    }
    for v in &**variableDeclarations {
        let (n, t) = var_name_ty(v)?;
        variable(&n, &t, n_params, &mut extra_locals, &mut locals, &mut flat, &mut arrays)?;
    }
    // The String variables, which `_return:` releases.
    let strings: Vec<u32> = locals
        .values()
        .filter(|(i, t)| *i >= n_params && *t == SigTy::Str)
        .map(|(i, _)| *i)
        .collect();
    let mut ctx = native_ctx(locals, extra_locals, n_params, by_name, literals, flat, thread_data);
    ctx.assert_fn = Some((function_path(f), assert_inputs(functionArguments)));
    // A record input passes by value: its fields into the locals.
    for (p, t, vars) in &struct_ins {
        let loaded = c_runtime::load_value(&mut ctx, *p, t);
        for (src, dst) in loaded.iter().zip(vars) {
            ctx.emit(I::LocalGet(*src));
            ctx.emit(I::LocalSet(*dst));
        }
    }
    ctx.emit(I::Block(we::BlockType::Empty));
    ctx.native_fn = Some(NativeFn {
        return_level: ctx.ctrl_depth,
        functions: functions.clone(),
        arrays,
    });
    // C's `varInitLocal`, in the order of the declarations.
    let mut array_allocs = Vec::new();
    let mut done = Vec::new();
    for v in &**variableDeclarations {
        let (n, t) = var_name_ty(v)?;
        match ctx.locals.get(&n) {
            Some((slot, _)) if c_arrays::scalar_array(&t).is_some() => {
                let slot = *slot;
                c_arrays::init_var(&mut ctx, v, slot)?;
            }
            _ => init_var(&mut ctx, v, &mut array_allocs, &mut done, body)?,
        }
    }
    compile_stmts(&mut ctx, body)?;
    ctx.emit(I::End);
    // `_return:`
    for (k, ptr) in out_ptrs.iter().enumerate() {
        if c_arrays::scalar_array(&out_tys[k + 1]).is_some() {
            c_arrays::store_output(&mut ctx, out_vals[k + 1][0], *ptr, &out_tys[k + 1])?;
            continue;
        }
        if out_tys[k + 1] == SigTy::Str {
            store_string_output(&mut ctx, out_vals[k + 1][0], *ptr);
            continue;
        }
        ctx.emit(I::LocalGet(*ptr));
        ctx.emit(I::I32Eqz);
        ctx.emit(I::I32Eqz);
        ctx.emit(I::If(we::BlockType::Empty));
        c_runtime::store_value(&mut ctx, *ptr, &out_tys[k + 1], &out_vals[k + 1]);
        ctx.emit(I::End);
    }
    match (out_tys.first(), dest) {
        (Some(t), true) if c_arrays::scalar_array(t).is_some() => c_arrays::move_to(&mut ctx, out_vals[0][0], 0),
        (Some(t), true) => c_runtime::store_value(&mut ctx, 0, t, &out_vals[0]),
        (Some(t), false) => {
            ctx.emit(I::LocalGet(out_vals[0][0]));
            // `omc_string_disown`: the caller owns the result.
            if *t == SigTy::Str {
                ctx.emit(Op::CSize(0));
                ctx.emit(I::LocalSet(out_vals[0][0]));
            }
        }
        (None, _) => {}
    }
    let slots = ctx.native_fn.as_ref().map(|f| f.arrays.clone()).unwrap_or_default();
    c_arrays::release_slots(&mut ctx, &slots);
    for s in &strings {
        c_runtime::release_string(&mut ctx, *s);
    }
    let (locals, mut ops) = ctx.finish_native();
    ops.splice(0..0, c_arrays::slot_prologue(&slots));
    Ok(NativeFunction {
        name: c_name,
        params: sig.params.to_vec(),
        result: sig.result,
        locals,
        ops,
        agg: sig.agg.clone(),
    })
}

/// The context of a function body of `_functions.c` before its `_return:` block.
pub(super) fn native_ctx<'a>(
    locals: HashMap<String, (u32, SigTy)>,
    extra_locals: Vec<VTy>,
    n_params: u32,
    by_name: &'a HashMap<String, FnInfo>,
    literals: &'a mut Literals,
    flat: HashMap<String, FlatVar>,
    thread_data: u32,
) -> FnCtx<'a> {
    FnCtx {
        locals,
        extra_locals,
        n_params,
        outputs: Vec::new(),
        by_name,
        literals,
        instrs: Vec::new(),
        ctrl_depth: 0,
        loops: Vec::new(),
        borrowed_locals: Vec::new(),
        null_locals: Vec::new(),
        elem_ptr_tmp: None,
        src_loc: None,
        eq: 0,
        sim: None,
        assert_fn: None,
        dt_local_cons: false,
        dt_fallback: None,
        flat,
        flat_outs: Vec::new(),
        flat_results: false,
        size_locals: Default::default(),
        thread_data,
        native_fn: None,
    }
}

/// `varOutput` of a String output after the first: `omc_string_move(out, s);
/// omc_string_disown(s);` if `out` is not NULL.
pub(super) fn store_string_output(ctx: &mut FnCtx, value: u32, out: u32) {
    use we::Instruction as I;
    let old = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(out));
    ctx.emit(I::I32Eqz);
    ctx.emit(I::I32Eqz);
    ctx.emit(I::If(we::BlockType::Empty));
    ctx.emit(I::LocalGet(out));
    ctx.emit(Op::PtrLoad(0));
    ctx.emit(I::LocalSet(old));
    ctx.emit(I::LocalGet(out));
    ctx.emit(I::LocalGet(value));
    ctx.emit(Op::PtrStore(0));
    ctx.emit(I::LocalGet(old));
    ctx.emit(I::LocalGet(value));
    ctx.emit(I::I32Ne);
    ctx.emit(I::If(we::BlockType::Empty));
    c_runtime::release_string(ctx, old);
    ctx.emit(I::End);
    ctx.emit(Op::CSize(0));
    ctx.emit(I::LocalSet(value));
    ctx.emit(I::End);
}
