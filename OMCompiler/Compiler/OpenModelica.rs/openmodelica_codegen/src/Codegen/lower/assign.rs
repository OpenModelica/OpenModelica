//! Assignments: scalar, tuple, fresh-value stores into locals, fields,
//! elements and crefs.

use super::*;

pub(super) fn compile_stmts(ctx: &mut FnCtx, stmts: &List<metamodelica::Ref<DAE::Statement>>) -> Result<()> {
    for s in &**stmts {
        let from = ctx.instrs.len();
        compile_stmt(ctx, s)?;
        // C's `algStatement` checks after every statement of a function; only
        // a C call sets the error state.
        if ctx.native_fn.is_some() && ctx.calls_c_since(from) && !ctx.checked_since_call() {
            ctx.emit_error_check();
        }
    }
    Ok(())
}

/// Assign `rhs` to a lhs: a whole-variable (scalar / whole array / string) or a
/// subscripted array element (`a[i,...] := x`, written in place).
pub(super) fn compile_assign(ctx: &mut FnCtx, lhs: &DAE::Exp, rhs: &DAE::Exp) -> Result<()> {
    // `(l1, l2, …) = f(...)` in a when-equation (C's `whenOperators` ASSIGN-of-TUPLE).
    if let DAE::Exp::TUPLE { PR } = lhs {
        return compile_tuple_assign(ctx, PR, rhs);
    }
    let DAE::Exp::CREF { componentRef, ty } = lhs else {
        let lhs = dumped_exp(lhs)?;
        note_decline(|| format!("assignment to {lhs}"));
        crate::Codegen::record_error(format!("Codegen: assignment to non-cref lhs `{lhs}`"));
        return Err("Codegen: assignment to non-cref lhs not supported");
    };
    let copied;
    let rhs = match array_elem_type(ty) {
        DAE::Type::T_COMPLEX { .. } => {
            copied = openmodelica_codegen_util::SimCodeCodegenUtil::copySharedArrays(
                componentRef,
                metamodelica::Ref::new(rhs.clone()),
            )?;
            &*copied
        }
        _ => rhs,
    };
    // Simulation mode: assigning to a model variable writes into the shared
    // `SimData` block. Returns false for an ordinary wasm local handled below.
    if ctx.native_fn.is_none()
        && matches!(lhs, DAE::Exp::CREF { ty, .. } if matches!(&**ty, DAE::Type::T_ARRAY { .. }))
        && c_arrays::sim_assign(ctx, componentRef, rhs)?
    {
        return Ok(());
    }
    if ctx.native_fn.is_none()
        && matches!(lhs, DAE::Exp::CREF { ty, .. } if matches!(&**ty, DAE::Type::T_COMPLEX { .. }))
        && c_records::sim_assign(ctx, componentRef, rhs)?
    {
        return Ok(());
    }
    if compile_sim_cref_assign(ctx, componentRef, RhsSource::Exp(rhs))? {
        return Ok(());
    }
    if ctx.native_fn.is_some() && c_records::assign(ctx, componentRef, rhs)? {
        return Ok(());
    }
    if ctx.native_fn.is_some() && c_arrays::assign(ctx, componentRef, rhs)? {
        return Ok(());
    }
    // A String variable of a function takes the new value and drops the old.
    if ctx.native_fn.is_some()
        && let DAE::ComponentRef::CREF_IDENT {
            ident, subscriptLst, ..
        } = &**componentRef
        && subscriptLst.is_empty()
        && let Some((_local, SigTy::Str)) = ctx.locals.get(ident.as_str()).cloned()
    {
        let value = c_runtime::emit_string(ctx, rhs)?;
        return c_runtime::store_string(ctx, lhs, value);
    }
    if let Some(v) = flat_var_ref(ctx, lhs).cloned() {
        return assign_flat(ctx, &v, rhs);
    }
    if let Some((v, i)) = flat_field_ref(ctx, componentRef) {
        let w = compile_exp(ctx, rhs)?;
        coerce(ctx, w, v.fields[i].1.wty());
        ctx.emit(we::Instruction::LocalSet(v.locals[i]));
        return Ok(());
    }
    // A member of a record `c_records` does not hold.
    if let DAE::ComponentRef::CREF_QUAL { .. } = &**componentRef {
        return crate::Codegen::lower::unsupported("an assignment to this record member");
    }
    let DAE::ComponentRef::CREF_IDENT {
        ident, subscriptLst, ..
    } = &**componentRef
    else {
        return Err("Codegen: assignment to qualified/record lhs not supported");
    };
    let name = ident.to_string();
    let (idx, dst_sty) = ctx
        .locals
        .get(&name)
        .ok_or_else(|| {
            crate::Codegen::record_error(format!(
                "Codegen: assignment to unknown variable `{name}`{}",
                fn_context()
            ));
            "Codegen: assignment to unknown variable"
        })?
        .clone();

    if !subscriptLst.is_empty() {
        return crate::Codegen::lower::unsupported("an assignment to an element here");
    }
    if dst_sty.is_heap() {
        return crate::Codegen::lower::unsupported("a String, array or record assignment here");
    }
    let src_wty = compile_exp(ctx, rhs)?;
    coerce(ctx, src_wty, dst_sty.wty());
    ctx.emit(we::Instruction::LocalSet(idx));
    Ok(())
}

/// Store a freshly-owned value held in temp `vt` into simple local `idx` of type
/// `dst_sty`, releasing the local's previous value first (release-on-overwrite).
/// The value must already be privately owned (a call/constructor result), so no
/// value-semantics copy is made. Used by tuple assignment.
fn store_fresh_into_local(ctx: &mut FnCtx, idx: u32, dst_sty: &SigTy, vt: u32) -> Result<()> {
    if dst_sty.is_heap() {
        return crate::Codegen::lower::unsupported("a String, array or record output here");
    } else {
        ctx.emit(we::Instruction::LocalGet(vt));
        ctx.emit(we::Instruction::LocalSet(idx));
    }
    Ok(())
}

/// Store a freshly-owned value held in temp `vt` into an arbitrary cref target
/// (simple local, array element, or record field — possibly a subscripted
/// field). Used by tuple assignment, where each result is already computed.
fn store_fresh_into_cref(ctx: &mut FnCtx, cref: &DAE::ComponentRef, wty: WTy, vt: u32) -> Result<()> {
    // A target naming a model variable (not a wasm local) stores into SimData;
    // `false` means an ordinary local, handled below.
    if compile_sim_cref_assign(ctx, cref, RhsSource::Temp { local: vt, wty })? {
        return Ok(());
    }
    if ctx.native_fn.is_some() && c_arrays::store_element(ctx, cref, vt, wty)? {
        return Ok(());
    }
    if let Some((v, i)) = flat_field_ref(ctx, cref) {
        ctx.emit(we::Instruction::LocalGet(vt));
        coerce(ctx, wty, v.fields[i].1.wty());
        ctx.emit(we::Instruction::LocalSet(v.locals[i]));
        return Ok(());
    }
    if flat_cref(ctx, cref).is_some() {
        return crate::Codegen::lower::unsupported("a record output into this record here");
    }
    if let DAE::ComponentRef::CREF_QUAL { .. } = cref {
        return crate::Codegen::lower::unsupported("an assignment to this record member");
    }
    let DAE::ComponentRef::CREF_IDENT {
        ident, subscriptLst, ..
    } = cref
    else {
        return Err("Codegen: unsupported tuple-assignment target");
    };
    let name = ident.to_string();
    let (idx, dst_sty) = ctx
        .locals
        .get(&name)
        .ok_or_else(|| "Codegen: tuple assignment to unknown variable")?
        .clone();
    if subscriptLst.is_empty() {
        return store_fresh_into_local(ctx, idx, &dst_sty, vt);
    }
    crate::Codegen::lower::unsupported("an output into an element here")
}

/// Lower `(l1, l2, …) := f(args)` (`STMT_TUPLE_ASSIGN`): call the multi-output
/// generated function (which leaves its results on the stack, first result
/// deepest), then move each owned result into its target local. A `_` (wildcard)
/// target discards its value (releasing it if heap).
pub(super) fn compile_tuple_assign(
    ctx: &mut FnCtx,
    lhs: &List<metamodelica::Ref<DAE::Exp>>,
    call: &DAE::Exp,
) -> Result<()> {
    let call = openmodelica_codegen_util::SimCodeCodegenUtil::unboxFunctionReferenceCall(metamodelica::Ref::new(
        call.clone(),
    ))?;
    let mut call = &*call;
    let mut let_elems = None;
    if let DAE::Exp::LET { name, binding, body } = call
        && let DAE::Exp::TUPLE { PR } = &**body
    {
        let_elems = Some((name.as_str(), (&**PR).into_iter().collect::<Vec<_>>()));
        call = binding;
    }
    let DAE::Exp::CALL { path, expLst, attr } = call else {
        return Err("Codegen: tuple assignment rhs is not a function call");
    };
    let lhs_v: Vec<&metamodelica::Ref<DAE::Exp>> = (&**lhs).into_iter().collect();
    let used = |k: usize| lhs_v.get(k).is_some_and(|e| !is_wild(e));
    if let Some((outs, results)) = c_runtime::emit_tuple_call(ctx, path, expLst, attr, &used)? {
        if outs.len() < lhs_v.len() {
            return Err("Codegen: tuple assignment names more targets than the call returns");
        }
        for (i, ((lhs_exp, vals), r)) in lhs_v.iter().zip(&outs).zip(&results).enumerate() {
            if vals.is_empty() {
                continue;
            }
            if let Some((local, conv)) = tuple_let_conversion(&let_elems, i, lhs_exp)? {
                let [vt] = vals[..] else {
                    return crate::Codegen::lower::unsupported("a conversion of a record output");
                };
                assign_converted_output(ctx, lhs_exp, &local, &conv, vt, r)?;
                continue;
            }
            if c_records::assign_output(ctx, lhs_exp, r, vals)? {
                continue;
            }
            match flat_var_ref(ctx, lhs_exp).cloned() {
                Some(v) => {
                    for (src, dst) in vals.iter().zip(&v.locals) {
                        ctx.emit(we::Instruction::LocalGet(*src));
                        ctx.emit(we::Instruction::LocalSet(*dst));
                    }
                }
                None if c_arrays::base_array_type(r) => c_arrays::assign_from(ctx, lhs_exp, vals[0])?,
                None if *r == SigTy::Str => c_runtime::store_string(ctx, lhs_exp, vals[0])?,
                None if flat_fields(r).is_some() => match &***lhs_exp {
                    e if is_wild(e) => {}
                    DAE::Exp::CREF { componentRef, .. } if ctx.native_fn.is_none() && ctx.sim.is_some() => {
                        c_records::sim_store_flat(ctx, componentRef, vals)?
                    }
                    // `R(a, b) = f(...)` after alias elimination: each member
                    // into its argument, as `algStmtAssignWithRhsExpStr`.
                    DAE::Exp::CALL { expLst: targets, .. } | DAE::Exp::RECORD { exps: targets, .. }
                        if ctx.native_fn.is_none() && ctx.sim.is_some() =>
                    {
                        let fields = flat_fields(r).ok_or("Codegen: record output not lowered")?.clone();
                        let targets: Vec<&metamodelica::Ref<DAE::Exp>> = (&**targets).into_iter().collect();
                        if targets.len() != fields.len() {
                            return Err("Codegen: record output into this target is not lowered");
                        }
                        for ((target, (_, ft)), v) in targets.iter().zip(fields.iter()).zip(vals.iter()) {
                            let DAE::Exp::CREF { componentRef, .. } = &***target else {
                                return Err("Codegen: record output into this target is not lowered");
                            };
                            let rhs = RhsSource::Temp {
                                local: *v,
                                wty: ft.wty(),
                            };
                            if !compile_sim_cref_assign(ctx, componentRef, rhs)? {
                                return Err("Codegen: record output into this target is not lowered");
                            }
                        }
                    }
                    _ => return Err("Codegen: record output into this target is not lowered"),
                },
                None => store_fresh_into_tuple_target(ctx, lhs_exp, r, vals[0])?,
            }
        }
        return Ok(());
    }
    let results = compile_call(ctx, path, expLst, attr)?;
    // Trailing outputs the statement does not name are dropped, as in
    // `algStmtTupleAssign`.
    if results.len() < lhs_v.len() {
        return Err("Codegen: tuple assignment names more targets than the call returns");
    }
    // Pop the results into temps (the last result is on top of the stack).
    let mut temps = vec![0u32; results.len()];
    for i in (0..results.len()).rev() {
        let vt = ctx.alloc_temp(results[i].vty());
        ctx.emit(we::Instruction::LocalSet(vt));
        temps[i] = vt;
    }
    for i in lhs_v.len()..results.len() {
        if results[i].is_heap() {
            return crate::Codegen::lower::unsupported("a String, array or record output here");
        }
    }
    for (i, lhs_exp) in lhs_v.iter().enumerate() {
        match tuple_let_conversion(&let_elems, i, lhs_exp)? {
            Some((local, conv)) => assign_converted_output(ctx, lhs_exp, &local, &conv, temps[i], &results[i])?,
            None => store_fresh_into_tuple_target(ctx, lhs_exp, &results[i], temps[i])?,
        }
    }
    Ok(())
}

fn is_wild(target: &DAE::Exp) -> bool {
    matches!(target, DAE::Exp::CREF { componentRef, .. } if matches!(&**componentRef, DAE::ComponentRef::WILD))
}

type TupleLetElems<'a> = Option<(&'a str, Vec<&'a metamodelica::Ref<DAE::Exp>>)>;

/// Element `i` of a tuple let, `let t = f(…) in (t[1], Real(t[2]))`, with
/// `t[i]` replaced by a local `t$i`; `None` if the let does not convert
/// output `i` or the target is `_`.
fn tuple_let_conversion(let_elems: &TupleLetElems, i: usize, lhs: &DAE::Exp) -> Result<Option<(String, DAE::Exp)>> {
    let Some((name, elems)) = let_elems else {
        return Ok(None);
    };
    let Some(elem) = elems.get(i) else {
        return Ok(None);
    };
    if is_wild(lhs) || matches!(&***elem, DAE::Exp::TSUB { .. }) {
        return Ok(None);
    }
    let local = format!("{name}${}", i + 1);
    let conv = with_output_local(elem, &local)?;
    Ok(Some((local, conv)))
}

fn with_output_local(exp: &DAE::Exp, local: &str) -> Result<DAE::Exp> {
    match exp {
        DAE::Exp::TSUB { ty, .. } => Ok(DAE::Exp::CREF {
            componentRef: metamodelica::Ref::new(DAE::ComponentRef::CREF_IDENT {
                ident: arcstr::ArcStr::from(local),
                identType: ty.clone(),
                subscriptLst: metamodelica::nil(),
            }),
            ty: ty.clone(),
        }),
        DAE::Exp::CAST { ty, exp } => Ok(DAE::Exp::CAST {
            ty: ty.clone(),
            exp: metamodelica::Ref::new(with_output_local(exp, local)?),
        }),
        _ => crate::Codegen::lower::unsupported("this conversion of a function output"),
    }
}

/// Assign the output in `vt`, converted by `conv`, which names it `local`.
fn assign_converted_output(
    ctx: &mut FnCtx,
    lhs: &DAE::Exp,
    local: &str,
    conv: &DAE::Exp,
    vt: u32,
    sty: &SigTy,
) -> Result<()> {
    let prev = ctx.locals.insert(local.to_string(), (vt, sty.clone()));
    let res = compile_assign(ctx, lhs, conv);
    restore_local(ctx, local, prev);
    res
}

/// Leave only result `want` of a call on the stack (first result deepest),
/// releasing the discarded ones.
pub(super) fn keep_call_result(ctx: &mut FnCtx, results: &[SigTy], want: usize) -> Result<WTy> {
    if results.len() == 1 {
        return Ok(results[0].wty());
    }
    let mut temps = vec![0u32; results.len()];
    for i in (0..results.len()).rev() {
        let vt = ctx.alloc_temp(results[i].vty());
        ctx.emit(we::Instruction::LocalSet(vt));
        temps[i] = vt;
    }
    for (i, sty) in results.iter().enumerate() {
        if i == want {
            continue;
        }
        if sty.is_heap() {
            return crate::Codegen::lower::unsupported("a String, array or record output here");
        }
    }
    ctx.emit(we::Instruction::LocalGet(temps[want]));
    Ok(results[want].wty())
}

/// Store one freshly-owned tuple result into its target expression.
fn store_fresh_into_tuple_target(ctx: &mut FnCtx, target: &DAE::Exp, sty: &SigTy, vt: u32) -> Result<()> {
    use DAE::Exp as E;
    match target {
        E::CREF { componentRef, ty } => {
            // `_` output: discard (release a heap value).
            if let DAE::ComponentRef::WILD = &**componentRef {
                if sty.is_heap() {
                    return crate::Codegen::lower::unsupported("a String, array or record output here");
                }
                return Ok(());
            }
            // An `Integer` output can land in a `Real` target with no cast in the
            // statement (`Modelica.Math.Vectors.interpolate`'s `iNew`); C stores
            // through the target's own type, so convert to it here.
            let dst = sig_ty_quiet(ty).map(|s| s.wty()).unwrap_or_else(|_| sty.wty());
            let vt = if dst == sty.wty() {
                vt
            } else {
                let t = ctx.alloc_temp(dst);
                ctx.emit(we::Instruction::LocalGet(vt));
                coerce(ctx, sty.wty(), dst);
                ctx.emit(we::Instruction::LocalSet(t));
                t
            };
            store_fresh_into_cref(ctx, componentRef, dst, vt)
        }
        // Alias elimination replaces a record-valued target by its components, as a
        // constructor call or a `RECORD` (C's `tupleReturnVariableUpdates`).
        E::RECORD { .. } | E::CALL { .. } => {
            crate::Codegen::lower::unsupported("a record output into its components here")
        }
        _ => Err("Codegen: unsupported tuple-assignment target"),
    }
}
