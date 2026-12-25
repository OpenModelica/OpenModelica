//! Modelica functions with the ABI of `_functions.c`: `omc_<path>(threadData,
//! inputs, pointers to the outputs after the first)` returns the first output.

use super::*;

/// What the body of a function of `_functions.c` needs.
pub(crate) struct NativeFn {
    /// The level of the block whose end is C's `_return:`.
    pub(super) return_level: u32,
    /// The generated functions a call can reach.
    pub(super) functions: Arc<HashMap<String, c_runtime::CFunction>>,
    /// The array locals on the stack or of constants: their sizes and the local
    /// with their data.
    pub(super) fixed_arrays: HashMap<u32, (Vec<i32>, u32)>,
}

pub(crate) struct NativeFunction {
    pub(crate) name: String,
    pub(crate) params: Vec<VTy>,
    pub(crate) result: Option<VTy>,
    pub(crate) locals: Vec<VTy>,
    pub(crate) ops: Vec<Op>,
    pub(crate) agg: Option<Arc<CAggSig>>,
}

const NOT_LOWERED: &str = "Codegen: function with a variable of a type that is not lowered";

/// A variable of the function: a local, or one local per field of a record.
pub(super) fn variable(
    name: &str,
    t: &SigTy,
    n_params: u32,
    extra_locals: &mut Vec<VTy>,
    locals: &mut HashMap<String, (u32, SigTy)>,
    flat: &mut HashMap<String, FlatVar>,
    arrays: &mut Vec<c_arrays::CSlot>,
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
            if let Some((elem, _)) = c_arrays::value_array(t) {
                arrays.push(c_arrays::CSlot::array_of(slot, elem));
            }
            if c_arrays::record_array(t).is_some() {
                arrays.push(c_arrays::CSlot::array(slot));
            }
            if c_records::struct_record(t).is_some() {
                arrays.push(c_records::slot(t, slot)?);
            }
            locals.insert(name.to_string(), (slot, t.clone()));
            Ok(vec![slot])
        }
        None if let Some((elem, _)) = c_arrays::struct_record_array(t) => {
            let slot = alloc(VTy::Ptr);
            arrays.push(c_arrays::record_array_slot(slot, t, elem)?);
            locals.insert(name.to_string(), (slot, t.clone()));
            Ok(vec![slot])
        }
        None => {
            note_type(t);
            Err(NOT_LOWERED)
        }
    }
}

/// `functionBodyRecordConstructor`: a zeroed record that takes a reference to
/// each input (`rcAssignRetain`); the other members are not set.
fn compile_native_constructor(
    name: &Absyn::Path,
    fun_args: &List<metamodelica::Ref<SimCodeFunction::Variable::Variable>>,
) -> Result<NativeFunction> {
    use we::Instruction as I;
    let path = AbsynUtil::pathString(metamodelica::Ref::new(name.clone()), arcstr::literal!("."), true, false)?;
    let decl = record_decl_fields(&path).ok_or("Codegen: record without a declaration")?;
    let fields = decl
        .iter()
        .map(|f| Ok((f.name.clone(), sig_ty_quiet(&f.ty)?)))
        .collect::<Result<Vec<_>>>()?;
    let record = SigTy::Record {
        path: path.as_str().into(),
        fields: Arc::new(fields.clone()),
    };
    let layout = c_records::layout(&record).ok_or(NOT_LOWERED)?;
    let ins = (&**fun_args)
        .into_iter()
        .map(|v| var_name_ty(v))
        .collect::<Result<Vec<_>>>()?;
    let input = |t: &SigTy| c_runtime::c_value(t) || c_arrays::struct_record_array(t).is_some();
    if !ins.iter().all(|(_, t)| input(t) && *t != SigTy::Ptr) {
        return Err(NOT_LOWERED);
    }
    let mut c_name = String::from("omc_");
    c_runtime::underscore_path(name, &mut c_name);
    let in_tys: Vec<SigTy> = ins.iter().map(|(_, t)| t.clone()).collect();
    let sig = c_runtime::c_signature(c_name.clone(), &in_tys, &[record]);
    let n_params = sig.params.len() as u32;
    let mut ctx = native_ctx(HashMap::default(), Vec::new(), n_params, HashMap::default(), 1);
    for off in (0..layout.size).step_by(4) {
        ctx.emit(I::LocalGet(0));
        ctx.emit(I::I32Const(0));
        ctx.emit(I::I32Store(mem_arg(off, 2)));
    }
    for (k, (n, t)) in ins.iter().enumerate() {
        let (_, ft, off) = layout
            .members
            .iter()
            .find(|(f, ..)| f.as_str() == n)
            .ok_or("Codegen: constructor input is not a field")?;
        if ft != t {
            return Err("Codegen: constructor input of another type than its field");
        }
        let input = 2 + k as u32;
        let dst = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(I::LocalGet(0));
        ctx.emit(I::I32Const(*off as i32));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(dst));
        match t {
            SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Str => {
                ctx.emit(I::LocalGet(dst));
                ctx.emit(I::LocalGet(input));
                ctx.emit(c_runtime::scalar_store(t.vty(), 0));
                if *t == SigTy::Str {
                    ctx.emit(I::LocalGet(input));
                    ctx.emit(c_arrays::call("omc_rc_retain", &[c_arrays::A::P], Some(c_arrays::A::P)));
                    ctx.emit(I::Drop);
                }
            }
            _ => {
                let size = c_records::layout(t).map_or(c_arrays::base_array_size(), |l| l.size);
                c_records::copy_bytes(&mut ctx, input, dst, size);
                match c_arrays::value_array(t).is_some()
                    || c_arrays::record_array(t).is_some()
                    || c_arrays::struct_record_array(t).is_some()
                {
                    true => {
                        ctx.emit(I::LocalGet(dst));
                        ctx.emit(c_arrays::call("omc_array_retain", &[c_arrays::A::P], None));
                    }
                    false => c_records::emit_rc(&mut ctx, t, "retain", dst)?,
                }
            }
        }
    }
    let (locals, ops) = ctx.finish_native();
    Ok(NativeFunction {
        name: c_name,
        params: sig.params.to_vec(),
        result: sig.result,
        locals,
        ops,
        agg: sig.agg.clone(),
    })
}

pub(crate) fn compile_native_function(
    f: &SimCodeFunction::Function::Function,
    functions: &Arc<HashMap<String, c_runtime::CFunction>>,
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
        _ => return Err("Codegen: only a function with an algorithm is lowered"),
    };
    let ins = (&**functionArguments)
        .into_iter()
        .map(|v| var_name_ty(v))
        .collect::<Result<Vec<_>>>()?;
    let outs = (&**outVars)
        .into_iter()
        .map(|v| var_name_ty(v))
        .collect::<Result<Vec<_>>>()?;
    if let Some((_, t)) = ins
        .iter()
        .find(|(_, t)| !c_runtime::c_param(t))
        .or_else(|| outs.iter().find(|(_, t)| !c_runtime::c_value(t)))
    {
        note_type(t);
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
    let mut ctx = native_ctx(locals, extra_locals, n_params, flat, thread_data);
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
        fixed_arrays: HashMap::default(),
    });
    ctx.c_slots = arrays;
    // C's `varInitLocal`, in the order of the declarations.
    let mut written = Some(HashSet::default());
    if !written_vars(body, written.get_or_insert_default()) {
        written = None;
    }
    let mut done = Vec::new();
    let mut borrowed = HashSet::default();
    for v in &**variableDeclarations {
        let (n, t) = var_name_ty(v)?;
        match ctx.locals.get(&n) {
            Some((slot, _)) if c_arrays::value_array(&t).is_some() => {
                let slot = *slot;
                let output = outs.iter().any(|(o, _)| *o == n);
                let borrow = written.as_ref().is_some_and(|w| !w.contains(n.as_str())) && !output;
                if borrow && c_arrays::borrow_literal(&mut ctx, v, slot) {
                    borrowed.insert(slot);
                } else {
                    c_arrays::init_var(&mut ctx, v, slot, !output)?;
                }
            }
            Some((slot, _)) if c_arrays::record_array(&t).is_some() || c_arrays::struct_record_array(&t).is_some() => {
                let slot = *slot;
                c_arrays::init_record_array(&mut ctx, v, slot)?;
            }
            Some((slot, _)) if c_records::struct_record(&t).is_some() => {
                let slot = *slot;
                c_records::init_var(&mut ctx, v, slot)?;
            }
            _ => init_var(&mut ctx, v, &mut done, body)?,
        }
    }
    ctx.c_slots.retain(|s| !borrowed.contains(&s.local));
    compile_stmts(&mut ctx, body)?;
    ctx.emit(I::End);
    // `_return:`
    for (k, ptr) in out_ptrs.iter().enumerate() {
        if c_arrays::value_array(&out_tys[k + 1]).is_some() || c_arrays::record_array(&out_tys[k + 1]).is_some() {
            c_arrays::store_output(&mut ctx, out_vals[k + 1][0], *ptr, &out_tys[k + 1])?;
            continue;
        }
        if out_tys[k + 1] == SigTy::Str {
            store_string_output(&mut ctx, out_vals[k + 1][0], *ptr);
            continue;
        }
        if c_records::struct_record(&out_tys[k + 1]).is_some() {
            c_records::store_output(&mut ctx, &out_tys[k + 1], out_vals[k + 1][0], *ptr)?;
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
        (Some(t), true) if c_arrays::value_array(t).is_some() || c_arrays::record_array(t).is_some() => {
            c_arrays::move_to(&mut ctx, out_vals[0][0], 0)
        }
        (Some(t), true) if c_records::struct_record(t).is_some() => c_records::move_to(&mut ctx, t, out_vals[0][0], 0)?,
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
    let slots = ctx.c_slots.clone();
    c_arrays::release_slots(&mut ctx, &slots);
    for s in &strings {
        c_runtime::release_string(&mut ctx, *s);
    }
    let (locals, ops) = ctx.finish_native();
    let mut agg = sig.agg.as_deref().map_or_else(CAggSig::default, |a| CAggSig {
        params: a.params.clone(),
        result: a.result.clone(),
        ..CAggSig::default()
    });
    agg.inputs = ins
        .iter()
        .enumerate()
        .filter_map(|(k, (_, t))| Some((first_in as usize + k, input_size(t)?)))
        .collect();
    let by_value = sig.agg.is_some() || !agg.inputs.is_empty();
    Ok(NativeFunction {
        name: c_name,
        params: sig.params.to_vec(),
        result: sig.result,
        locals,
        ops,
        agg: by_value.then(|| Arc::new(agg)),
    })
}

fn input_size(t: &SigTy) -> Option<u32> {
    if c_arrays::value_array(t).is_some()
        || c_arrays::record_array(t).is_some()
        || c_arrays::struct_record_array(t).is_some()
    {
        return Some(c_arrays::base_array_size());
    }
    c_records::struct_record(t)?;
    Some(c_records::layout(t)?.size)
}

/// The context of a function body of `_functions.c` before its `_return:` block.
pub(super) fn native_ctx(
    locals: HashMap<String, (u32, SigTy)>,
    extra_locals: Vec<VTy>,
    n_params: u32,
    flat: HashMap<String, FlatVar>,
    thread_data: u32,
) -> FnCtx {
    FnCtx {
        locals,
        extra_locals,
        n_params,
        instrs: Vec::new(),
        ctrl_depth: 0,
        checks: Default::default(),
        loops: Vec::new(),
        src_loc: None,
        eq: 0,
        sim: None,
        assert_fn: None,
        dt_local_cons: false,
        flat,
        size_locals: Default::default(),
        thread_data,
        native_fn: None,
        c_slots: Vec::new(),
        c_return: None,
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

/// For the statistics: the type of a variable that is not lowered.
fn note_type(t: &SigTy) {
    note_decline(|| match t {
        SigTy::Array { elem, rank } => format!("array of rank {rank} of {}", short_type(elem)),
        other => short_type(other),
    });
}

fn short_type(t: &SigTy) -> String {
    match t {
        SigTy::Record { path, .. } => format!("record {path}"),
        SigTy::Array { .. } => "array".to_string(),
        SigTy::Func { .. } => "function".to_string(),
        other => format!("{other:?}"),
    }
}

/// Add the local variables that `stmts` assign, also in part, to `out`; false
/// when a statement writes in a way not known here.
fn written_vars(stmts: &List<metamodelica::Ref<DAE::Statement>>, out: &mut HashSet<String>) -> bool {
    use DAE::Statement as S;
    let root = |e: &DAE::Exp, out: &mut HashSet<String>| match e {
        DAE::Exp::CREF { componentRef, .. } => match &**componentRef {
            DAE::ComponentRef::CREF_IDENT { ident, .. } | DAE::ComponentRef::CREF_QUAL { ident, .. } => {
                out.insert(ident.to_string());
                true
            }
            _ => false,
        },
        _ => false,
    };
    let branches = |mut e: &DAE::Else, out: &mut HashSet<String>| loop {
        match e {
            DAE::Else::NOELSE => return true,
            DAE::Else::ELSE { statementLst } => return written_vars(statementLst, out),
            DAE::Else::ELSEIF {
                statementLst, else_, ..
            } => {
                if !written_vars(statementLst, out) {
                    return false;
                }
                e = else_;
            }
        }
    };
    (&**stmts).into_iter().all(|s| match &**s {
        S::STMT_ASSIGN { exp1, .. } => root(exp1, out),
        S::STMT_ASSIGN_ARR { lhs, .. } => root(lhs, out),
        S::STMT_TUPLE_ASSIGN { expExpLst, .. } => (&**expExpLst).into_iter().all(|e| {
            matches!(&**e, DAE::Exp::CREF { componentRef, .. } if matches!(&**componentRef, DAE::ComponentRef::WILD))
                || root(e, out)
        }),
        S::STMT_IF {
            statementLst, else_, ..
        } => written_vars(statementLst, out) && branches(else_, out),
        S::STMT_FOR { statementLst, iter, .. } | S::STMT_PARFOR { statementLst, iter, .. } => {
            out.insert(iter.to_string());
            written_vars(statementLst, out)
        }
        S::STMT_WHILE { statementLst, .. } => written_vars(statementLst, out),
        S::STMT_ARRAY_INIT { name, .. } => {
            out.insert(name.to_string());
            true
        }
        S::STMT_ASSERT { .. }
        | S::STMT_TERMINATE { .. }
        | S::STMT_NORETCALL { .. }
        | S::STMT_RETURN { .. }
        | S::STMT_BREAK { .. } => true,
        _ => false,
    })
}
