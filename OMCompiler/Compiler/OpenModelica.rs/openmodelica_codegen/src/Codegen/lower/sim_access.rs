//! Reading/writing model variables: scalars, slices, array/record gather and
//! scatter, constant stores, start values.

use super::*;
use crate::Codegen::lower::c_layout::c_offset;
use openmodelica_sim_meta::Sz;

/// The value type of a component reference's leaf, after applying its final
/// subscripts (so `states[2]` of `states : ThermodynamicState[2]` yields the
/// record element type). Array dims are peeled one per index subscript.
pub(super) fn cref_leaf_value_type(cr: &DAE::ComponentRef) -> Result<metamodelica::Ref<DAE::Type>> {
    use DAE::ComponentRef as C;
    let (identType, nsubs) = match cr {
        C::CREF_QUAL { componentRef, .. } => return cref_leaf_value_type(componentRef),
        C::CREF_IDENT {
            identType,
            subscriptLst,
            ..
        } => (identType, (&**subscriptLst).into_iter().count()),
        _ => return Err("Codegen: unsupported component reference"),
    };
    let mut ty = identType.clone();
    let mut remaining = nsubs;
    while remaining > 0 {
        let DAE::Type::T_ARRAY { ty: inner, dims } = &*ty else {
            break;
        };
        let nd = (&**dims).into_iter().count();
        if remaining < nd {
            break;
        }
        remaining -= nd;
        ty = inner.clone();
    }
    Ok(ty)
}

/// Append `field` (of DAE type `field_ty`) to the leaf of `cr`, turning e.g.
/// `pipe.flowModel.states[2]` into `pipe.flowModel.states[2].field`.
pub(super) fn cref_append_field(
    cr: &DAE::ComponentRef,
    field: &DAE::Ident,
    field_ty: metamodelica::Ref<DAE::Type>,
) -> metamodelica::Ref<DAE::ComponentRef> {
    use DAE::ComponentRef as C;
    match cr {
        C::CREF_IDENT {
            ident,
            identType,
            subscriptLst,
        } => metamodelica::Ref::new(C::CREF_QUAL {
            ident: ident.clone(),
            identType: identType.clone(),
            subscriptLst: subscriptLst.clone(),
            componentRef: metamodelica::Ref::new(C::CREF_IDENT {
                ident: field.clone(),
                identType: field_ty,
                subscriptLst: metamodelica::nil(),
            }),
        }),
        C::CREF_QUAL {
            ident,
            identType,
            subscriptLst,
            componentRef,
        } => metamodelica::Ref::new(C::CREF_QUAL {
            ident: ident.clone(),
            identType: identType.clone(),
            subscriptLst: subscriptLst.clone(),
            componentRef: cref_append_field(componentRef, field, field_ty),
        }),
        other => metamodelica::Ref::new(other.clone()),
    }
}

/// Push the byte address of array element `base[e1,…,en]` within `SimData` onto
/// the stack, for a `group` whose scalarized elements are contiguous row-major
/// (verified in `finalize_array_groups`). The row-major linear index is built at
/// run time (Horner: `acc = acc*dims[k] + (e_k - 1)`), so the subscripts may be
/// non-constant. Returns the element value type.
pub(super) fn emit_sim_array_elem_addr(
    ctx: &mut FnCtx,
    group: &ArrayGroup,
    sub_exps: &[metamodelica::Ref<DAE::Exp>],
) -> Result<WTy> {
    if sub_exps.len() != group.dims.len() {
        return Err("error");
    }
    let stride = match is_pointer(ctx, group.base_off)? {
        true => c_layout::ptr_size(),
        false => sim_array_stride(group.wty),
    };
    emit_sim_flat_index(ctx, &group.dims, sub_exps)?;
    // addr = data + base_off + linear * stride
    ctx.emit(we::Instruction::I32Const(stride as i32));
    ctx.emit(we::Instruction::I32Mul);
    ctx.emit_sim_addr(group.base_off)?;
    ctx.emit(we::Instruction::I32Add);
    Ok(group.wty)
}

/// Whether the variable at `off` is a pointer in C, e.g. an external object.
pub(super) fn is_pointer(ctx: &FnCtx, off: SimOff) -> Result<bool> {
    Ok(ctx.sim()?.c_data.is_pointer_at(off))
}

/// Load the array element whose address is on the stack.
pub(super) fn emit_elem_load(ctx: &mut FnCtx, wty: WTy, pointer: bool) {
    ctx.emit(match wty {
        _ if pointer => Op::PtrLoad(0),
        WTy::F64 => we::Instruction::F64Load(mem_arg(0, 3)).into(),
        WTy::I32 => we::Instruction::I32Load(mem_arg(0, 2)).into(),
    });
}

/// Push the 0-based row-major index of element `[e1,…,en]` of an array shaped
/// `dims`, built at run time (Horner: `acc = acc*dims[k] + (e_k - 1)`).
pub(super) fn emit_sim_flat_index(
    ctx: &mut FnCtx,
    dims: &[Sz],
    sub_exps: &[metamodelica::Ref<DAE::Exp>],
) -> Result<()> {
    ctx.emit(we::Instruction::I32Const(0));
    for (k, exp) in sub_exps.iter().enumerate() {
        ctx.emit_size(&dims[k])?;
        ctx.emit(we::Instruction::I32Mul);
        emit_subscript_index(ctx, exp)?;
        ctx.emit(we::Instruction::I32Const(1));
        ctx.emit(we::Instruction::I32Sub); // e_k - 1 (1-based -> 0-based)
        ctx.emit(we::Instruction::I32Add);
    }
    Ok(())
}

/// Apply an alias negation to the value on the stack, as C's `crefToCStr` does.
fn emit_neg(ctx: &mut FnCtx, wty: WTy, neg: Neg) {
    match wty {
        WTy::F64 => {
            if neg != Neg::None {
                ctx.emit(we::Instruction::F64Neg);
            }
        }
        WTy::I32 => match neg {
            Neg::None => {}
            // wasm has no `i32.neg`.
            Neg::Arith => {
                ctx.emit(we::Instruction::I32Const(-1));
                ctx.emit(we::Instruction::I32Mul);
            }
            // A Boolean is stored as 0/1, so `!v` is `v == 0`.
            Neg::Not => ctx.emit(we::Instruction::I32Eqz),
        },
    }
}

/// Select element `[e1,…,en]` of a [`ScatterGroup`] with a chain of `select`s over
/// the run-time index, picking the element's offset — or its value, when the
/// elements carry different alias negations. Leaves the element's byte address on
/// the stack with `addr_only` (for a store), otherwise its value.
fn emit_sim_scatter_elem(
    ctx: &mut FnCtx,
    group: &ScatterGroup,
    sub_exps: &[metamodelica::Ref<DAE::Exp>],
    addr_only: bool,
) -> Result<WTy> {
    use we::Instruction as I;
    let negated = group.elems.iter().any(|(_, n)| *n != Neg::None);
    if addr_only && negated {
        return Err("Codegen: assignment to negated alias");
    }
    if group.heap {
        return Err("Codegen: String alias array with a subscript that is not constant not lowered");
    }
    let dims: Vec<Sz> = group.dims.iter().map(|&d| Sz::lit(d as i64)).collect();
    emit_sim_flat_index(ctx, &dims, sub_exps)?;
    let flat = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::LocalSet(flat));
    // `acc = flat != k ? acc : <element k>`: one value on the stack, no branches.
    for (k, &(off, neg)) in group.elems.iter().enumerate() {
        if negated {
            let rel = ctx.emit_sim_base(off)?;
            match group.wty {
                WTy::F64 => ctx.emit(I::F64Load(mem_arg(rel, 3))),
                WTy::I32 => ctx.emit(I::I32Load(mem_arg(rel, 2))),
            }
            emit_neg(ctx, group.wty, neg);
        } else {
            ctx.emit_sim_addr(off)?;
        }
        if k > 0 {
            ctx.emit(I::LocalGet(flat));
            ctx.emit(I::I32Const(k as i32));
            ctx.emit(I::I32Ne);
            ctx.emit(I::Select);
        }
    }
    if !negated && !addr_only {
        let pointer = is_pointer(ctx, group.elems[0].0)?;
        emit_elem_load(ctx, group.wty, pointer);
    }
    Ok(group.wty)
}

/// In simulation mode, try to read a model variable from the `SimData` block.
/// Returns `Some(wty)` when `cref` resolved to a model variable (state,
/// derivative, algebraic, parameter, `time`, or a `$START`/`$PRE` access), or
/// `None` when it is an ordinary wasm local (a lowering temporary / iterator)
/// that the normal cref path should handle.
pub(super) fn compile_sim_cref_read(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<Option<WTy>> {
    if ctx.sim.is_none() {
        return Ok(None);
    }
    // `time` lives at offset 0 of `SimData`; `__HOM_LAMBDA` is left behind by
    // differentiating `homotopy(a, s)` (C maps it to `simulationInfo->lambda`).
    if let DAE::ComponentRef::CREF_IDENT {
        ident, subscriptLst, ..
    } = cref
    {
        if subscriptLst.is_empty() {
            if ident.as_str() == "time" {
                emit_sim_time(ctx)?;
                return Ok(Some(WTy::F64));
            }
            if ident.as_str() == "$DAE_CJ" {
                if ctx.sim()?.c_context == super::c_data::CContext::Jacobian {
                    ctx.emit(we::Instruction::LocalGet(2));
                    ctx.emit(we::Instruction::F64Load(mem_arg(
                        c_offset!(super::c_data::abi::JACOBIAN, dae_cj) as u32,
                        3,
                    )));
                } else {
                    let dae_cj_off = ctx.sim()?.dae_cj_off;
                    let rel = ctx.emit_sim_base(dae_cj_off)?;
                    ctx.emit(we::Instruction::F64Load(mem_arg(rel, 3)));
                }
                return Ok(Some(WTy::F64));
            }
            if ident.as_str() == openmodelica_backend_types::BackendDAE::homotopyLambda {
                let lambda_off = ctx.sim()?.lambda_off;
                let rel = ctx.emit_sim_base(lambda_off)?;
                ctx.emit(we::Instruction::F64Load(mem_arg(rel, 3)));
                return Ok(Some(WTy::F64));
            }
            // A real wasm local (e.g. a `for` iterator) shadows model lookup.
            if ctx.locals.contains_key(ident.as_str()) {
                return Ok(None);
            }
        }
    }
    // `$START.<cref>`: read the variable's start-attribute expression (used by
    // the initial-equation system). `$PRE.<cref>`: the value at the last event,
    // read from the mirrored pre-slot the driver refreshes at every event.
    if let DAE::ComponentRef::CREF_QUAL {
        ident, componentRef, ..
    } = cref
    {
        match ident.as_str() {
            "$START" => return c_runtime::emit_start_read(ctx, componentRef).map(Some),
            "$PRE" => {
                // No pre-storage (e.g. `pre()` of a parameter): read the live value.
                if !sim_pre_is_stored(ctx, cref)? {
                    return compile_sim_cref_read(ctx, componentRef);
                }
            }
            _ => {}
        }
    }
    let subs = cref_subs(cref);
    // Array element with a non-constant subscript (e.g. a `for`-loop iterator):
    // resolve the element address at run time instead of via a static slot key.
    if let Some((base, sub_exps)) = if subs == CrefSubs::Other {
        array_ref_of(cref)?
    } else {
        None
    } {
        if sub_exps.iter().any(|e| const_index_value(e).is_none()) {
            if let Some(group) = ctx
                .sim()?
                .array_groups
                .get(&base)
                .filter(|g| g.dims.len() == sub_exps.len())
                .cloned()
            {
                let pointer = is_pointer(ctx, group.base_off)?;
                let wty = emit_sim_array_elem_addr(ctx, &group, &sub_exps)?;
                emit_elem_load(ctx, wty, pointer);
                emit_retain_top(group.heap)?;
                return Ok(Some(wty));
            }
            if let Some(group) = ctx
                .sim()?
                .scatter_groups
                .get(&base)
                .filter(|g| g.dims.len() == sub_exps.len())
                .cloned()
            {
                let wty = emit_sim_scatter_elem(ctx, &group, &sub_exps, false)?;
                emit_retain_top(group.heap)?;
                return Ok(Some(wty));
            }
        }
    }
    if subs == CrefSubs::None {
        return compile_sim_scalar_read(ctx, cref);
    }
    // Contiguous slice `base[i,…,:]`: gather the row-major block.
    for slice in [sim_slice_of(cref)?, flat_sim_slice_of(cref)?].into_iter().flatten() {
        let (base, leading) = slice;
        if let Some(_group) = ctx
            .sim()?
            .array_groups
            .get(&base)
            .filter(|g| leading.len() < g.dims.len())
            .cloned()
        {
            return model_array_unsupported("as a value", cref);
        }
    }
    // Any other slice (a column `[:,1]`, a strided range): gather the whole array
    // and let the runtime slice handle it.
    for selection in [sim_array_base_subs(cref)?, flat_sim_array_base_subs(cref)?]
        .into_iter()
        .flatten()
    {
        let (base, subs) = selection;
        if let Some(group) = ctx.sim()?.array_groups.get(&base).cloned() {
            if subs_select_array(&subs, &group) {
                return model_array_unsupported("as a value", cref);
            }
        }
    }
    compile_sim_scalar_read(ctx, cref)
}

/// In C mode, the group of `cref` when it is an element of an array of runtime
/// size: such an element has no slot of its own, also with constant indices.
fn dyn_elem_group(ctx: &FnCtx, cref: &DAE::ComponentRef) -> Result<Option<ArrayGroup>> {
    let Some((base, subs)) = array_ref_of(cref)? else {
        return Ok(None);
    };
    Ok(ctx
        .sim()?
        .array_groups
        .get(&base)
        .filter(|g| g.dims.len() == subs.len() && !g.heap && g.dims.iter().any(|d| !d.is_const()))
        .cloned())
}

/// The rest of [`compile_sim_cref_read`] once no array element or slice form applies.
fn compile_sim_scalar_read(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<Option<WTy>> {
    let key = match sim_var_key(ctx.sim()?, cref) {
        Ok(key) => key,
        Err(_) => {
            if let Some(wty) = try_emit_sim_array_box(cref)? {
                return Ok(Some(wty));
            }
            sim_cref_key_fatal(cref)?
        }
    };
    let slot = match ctx.sim()?.vars.get(&key) {
        Some(s) => s,
        None => {
            if let Some(_group) = ctx.sim()?.array_groups.get(&key).cloned() {
                return model_array_unsupported("as a value", cref);
            }
            if let Some(exp) = ctx.sim()?.consts.get(&key).cloned() {
                return compile_exp(ctx, &exp).map(Some);
            }
            if ctx.sim()?.const_groups.contains(&key) {
                return crate::Codegen::lower::unsupported("a constant array as a value here");
            }
            if try_emit_sim_record_gather(cref)? {
                return Ok(Some(WTy::I32));
            }
            if try_emit_empty_sim_array(cref)? {
                return Ok(Some(WTy::I32));
            }
            if let Some(wty) = try_emit_sim_array_box(cref)? {
                return Ok(Some(wty));
            }
            if let Some(wty) = emit_sim_const_index_error(ctx, cref, &key)? {
                return Ok(Some(wty));
            }
            if is_jac_column_elem_key(&key) {
                ctx.emit(we::Instruction::F64Const(0.0.into()));
                return Ok(Some(WTy::F64));
            }
            if let Some(group) = dyn_elem_group(ctx, cref)? {
                let (_, subs) = array_ref_of(cref)?.ok_or("Codegen: array element without subscripts")?;
                let pointer = is_pointer(ctx, group.base_off)?;
                let wty = emit_sim_array_elem_addr(ctx, &group, &subs)?;
                emit_elem_load(ctx, wty, pointer);
                return Ok(Some(wty));
            }
            crate::Codegen::record_error(format!(
                "Codegen: simulation reference to unknown variable `{key}`{}",
                fn_context()
            ));
            note_decline(|| format!("variable {key}"));
            return Err("Codegen: simulation reference to unknown variable");
        }
    };
    // An external object of a C model is a pointer.
    if ctx.sim()?.c_data.is_pointer_at(slot.off) {
        if slot.negate != Neg::None || slot.heap {
            return Err("Codegen: external object of this kind not lowered");
        }
        let rel = ctx.emit_sim_base(slot.off)?;
        ctx.emit(Op::PtrLoad(rel));
        return Ok(Some(WTy::I32));
    }
    if slot.heap {
        return crate::Codegen::lower::unsupported("a String slot as a value here");
    }
    let rel = ctx.emit_sim_base(slot.off)?;
    match slot.wty {
        WTy::F64 => ctx.emit(we::Instruction::F64Load(mem_arg(rel, 3))),
        WTy::I32 => ctx.emit(we::Instruction::I32Load(mem_arg(rel, 2))),
    }
    emit_neg(ctx, slot.wty, slot.negate);
    Ok(Some(slot.wty))
}

/// The value stored into a simulation variable: an expression to evaluate, or
/// an already-computed owned value in a temp (a tuple assignment's result).
pub(super) enum RhsSource<'a> {
    Exp(&'a DAE::Exp),
    Temp { local: u32, wty: WTy },
}

impl RhsSource<'_> {
    pub(super) fn push(&self, ctx: &mut FnCtx) -> Result<WTy> {
        match self {
            RhsSource::Exp(e) => compile_exp(ctx, e),
            RhsSource::Temp { local, wty } => {
                ctx.emit(we::Instruction::LocalGet(*local));
                Ok(*wty)
            }
        }
    }
}

/// In simulation mode, try to assign to a model variable in the `SimData`
/// block. Returns `true` when `cref` resolved to a writable model variable.
/// Aliases are never assigned (they are removed by the backend); `$START`/`time`
/// are not assignment targets in the equation systems handled here.
pub(super) fn compile_sim_cref_assign(ctx: &mut FnCtx, cref: &DAE::ComponentRef, rhs: RhsSource) -> Result<bool> {
    if ctx.sim.is_none() {
        return Ok(false);
    }
    // In a C model `__HOM_LAMBDA` is `simulationInfo->lambda`, also where it is
    // assigned: a nonlinear system has it as an iteration variable.
    if let DAE::ComponentRef::CREF_IDENT {
        ident, subscriptLst, ..
    } = cref
    {
        if subscriptLst.is_empty() && ident.as_str() == openmodelica_backend_types::BackendDAE::homotopyLambda {
            let lambda_off = ctx.sim()?.lambda_off;
            let rel = ctx.emit_sim_base(lambda_off)?;
            let w = rhs.push(ctx)?;
            coerce(ctx, w, WTy::F64);
            ctx.emit(we::Instruction::F64Store(mem_arg(rel, 3)));
            return Ok(true);
        }
    }
    // `$START.x := expr` in the initial system: the C target sets `x`'s start
    // attribute *and* the live value `realVars[x] = start` (see the
    // `$START.<cref>`-LHS pattern in `_06inz`), so write both: the slot is what a
    // solver reads for its initial guess and what `LOG_SOTI` prints.
    if let DAE::ComponentRef::CREF_QUAL {
        ident, componentRef, ..
    } = cref
    {
        if ident.as_str() == "$START" {
            // C's `skipStartEquations`: a global homotopy computes start values only at lambda = 0.
            let skip_off = ctx.sim()?.skip_start_off;
            let rel = ctx.emit_sim_base(skip_off)?;
            ctx.emit(we::Instruction::I32Load(mem_arg(rel, 2)));
            ctx.emit(we::Instruction::I32Eqz);
            ctx.emit(we::Instruction::If(we::BlockType::Empty));
            let assigned = compile_sim_start_assign(ctx, componentRef, rhs)?;
            ctx.emit(we::Instruction::End);
            return Ok(assigned);
        }
        // `$PRE.x := e` targets x's pre-slot when one is registered; otherwise
        // (no pre-slot, e.g. a parameter) fall back to the live slot.
        if ident.as_str() == "$PRE" && !sim_pre_is_stored(ctx, cref)? {
            return compile_sim_cref_assign(ctx, componentRef, rhs);
        }
    }
    // Plain idents that are wasm locals are handled by the normal path.
    if let DAE::ComponentRef::CREF_IDENT {
        ident, subscriptLst, ..
    } = cref
    {
        if subscriptLst.is_empty() && ctx.locals.contains_key(ident.as_str()) {
            return Ok(false);
        }
    }
    if emit_sim_string_elem_addr(ctx, cref)? {
        let addr = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(we::Instruction::LocalSet(addr));
        let RhsSource::Exp(e) = &rhs else {
            return Err("Codegen: String assignment of this form not lowered");
        };
        let e: &DAE::Exp = e;
        let value = c_runtime::emit_string(ctx, e)?;
        let old = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(we::Instruction::LocalGet(addr));
        ctx.emit(Op::PtrLoad(0));
        ctx.emit(we::Instruction::LocalSet(old));
        ctx.emit(we::Instruction::LocalGet(addr));
        ctx.emit(we::Instruction::LocalGet(value));
        ctx.emit(Op::PtrStore(0));
        c_runtime::release_string(ctx, old);
        return Ok(true);
    }
    if let RhsSource::Exp(e) = rhs
        && c_arrays::dyn_sim_assign(ctx, cref, e)?
    {
        return Ok(true);
    }
    let subs = cref_subs(cref);
    // Array element with a non-constant subscript: store to the run-time address.
    let dyn_elem = dyn_elem_group(ctx, cref)?.is_some();
    if let Some((base, sub_exps)) = if subs == CrefSubs::Other || dyn_elem {
        array_ref_of(cref)?
    } else {
        None
    } {
        if dyn_elem || sub_exps.iter().any(|e| const_index_value(e).is_none()) {
            // Either group leaves the element's address on the stack.
            let elem = match ctx
                .sim()?
                .array_groups
                .get(&base)
                .filter(|g| g.dims.len() == sub_exps.len())
                .cloned()
            {
                Some(group) => {
                    let pointer = is_pointer(ctx, group.base_off)?;
                    Some((emit_sim_array_elem_addr(ctx, &group, &sub_exps)?, pointer))
                }
                None => match ctx
                    .sim()?
                    .scatter_groups
                    .get(&base)
                    .filter(|g| g.dims.len() == sub_exps.len())
                    .cloned()
                {
                    Some(group) => {
                        let pointer = is_pointer(ctx, group.elems[0].0)?;
                        Some((emit_sim_scatter_elem(ctx, &group, &sub_exps, true)?, pointer))
                    }
                    None => None,
                },
            };
            if let Some((wty, pointer)) = elem {
                let rw = rhs.push(ctx)?;
                coerce(ctx, rw, wty);
                match wty {
                    _ if pointer => ctx.emit(Op::PtrStore(0)),
                    WTy::F64 => ctx.emit(we::Instruction::F64Store(mem_arg(0, 3))),
                    WTy::I32 => ctx.emit(we::Instruction::I32Store(mem_arg(0, 2))),
                }
                return Ok(true);
            }
        }
    }
    if subs != CrefSubs::None {
        // Contiguous slice `base[i,…,:] := arr`: scatter into the row-major block.
        for slice in [sim_slice_of(cref)?, flat_sim_slice_of(cref)?].into_iter().flatten() {
            let (base, leading) = slice;
            if let Some(_group) = ctx
                .sim()?
                .array_groups
                .get(&base)
                .filter(|g| leading.len() < g.dims.len())
                .cloned()
            {
                return model_array_unsupported("assigned", cref);
            }
        }
        // Any other selection (`base[lo:hi] := v`, a column, a partial index): apply it
        // to a gathered copy of the whole array and scatter that back.
        for selection in [sim_array_base_subs(cref)?, flat_sim_array_base_subs(cref)?]
            .into_iter()
            .flatten()
        {
            let (base, subs) = selection;
            if let Some(group) = ctx.sim()?.array_groups.get(&base).cloned() {
                if subs_select_array(&subs, &group) {
                    return model_array_unsupported("assigned", cref);
                }
            }
        }
    }
    let key = match sim_var_key(ctx.sim()?, cref) {
        Ok(key) => key,
        Err(_) => sim_cref_key_fatal(cref)?,
    };
    let slot = match ctx.sim()?.vars.get(&key) {
        Some(s) => s,
        None => {
            if let Some(_group) = ctx.sim()?.array_groups.get(&key).cloned() {
                return model_array_unsupported("assigned", cref);
            }
            // A zero-sized array has no variables (e.g. a `$cse` for an empty output).
            if let DAE::ComponentRef::CREF_IDENT {
                identType,
                subscriptLst,
                ..
            } = cref
            {
                if subscriptLst.is_empty() && static_dims(identType).is_some_and(|d| d.contains(&0)) {
                    return crate::Codegen::lower::unsupported("an empty model array assigned here");
                }
            }
            if try_emit_sim_record_scatter(cref)? {
                return Ok(true);
            }
            note_decline(|| format!("variable {key}"));
            return Err("Codegen: simulation assignment to unknown variable");
        }
    };
    if slot.negate != Neg::None {
        return Err("Codegen: assignment to negated alias");
    }
    // An array-valued rhs would `coerce` its handle into the slot: a pointer stored
    // as a Real. Reject only a type `exp_sigty` names: it is best-effort, and an
    // expression it cannot type is still one `compile_exp` lowers.
    if !slot.heap {
        if let RhsSource::Exp(e) = rhs {
            if matches!(exp_sigty(e), Ok(SigTy::Array { .. })) {
                crate::Codegen::record_error(format!(
                    "Codegen: array-valued expression assigned to the scalar slot `{key}`"
                ));
                return Err("Codegen: array-valued expression assigned to a scalar slot");
            }
        }
    }
    // An external object of a C model: `extObjs[i] = constructor(...)`, as an
    // equation of `updateBoundParameters` writes it.
    if ctx.sim()?.c_data.is_pointer_at(slot.off) {
        if slot.negate != Neg::None || slot.heap {
            if slot.heap && slot.negate == Neg::None {
                return compile_sim_string_assign(ctx, slot.off, rhs);
            }
            return Err("Codegen: external object of this kind not lowered");
        }
        let value = ctx.alloc_temp(VTy::Ptr);
        rhs.push(ctx)?;
        ctx.emit(we::Instruction::LocalSet(value));
        let rel = ctx.emit_sim_base(slot.off)?;
        ctx.emit(we::Instruction::LocalGet(value));
        ctx.emit(Op::PtrStore(rel));
        return Ok(true);
    }
    if slot.heap {
        return crate::Codegen::lower::unsupported("a String slot assigned here");
    }
    // The glue's `callExternalObjectConstructors` makes external objects.
    if ctx.sim()?.extobj_dtors.contains_key(&key) {
        return crate::Codegen::lower::unsupported("an external object constructed here");
    }
    // Stack order for a store is [addr, value]: push the base, evaluate the rhs,
    // coerce to the slot type, then store at the constant offset.
    let rel = ctx.emit_sim_base(slot.off)?;
    let rw = rhs.push(ctx)?;
    coerce(ctx, rw, slot.wty);
    match slot.wty {
        WTy::F64 => ctx.emit(we::Instruction::F64Store(mem_arg(rel, 3))),
        WTy::I32 => ctx.emit(we::Instruction::I32Store(mem_arg(rel, 2))),
    }
    Ok(true)
}

fn compile_sim_start_assign(ctx: &mut FnCtx, cref: &DAE::ComponentRef, rhs: RhsSource) -> Result<bool> {
    if let RhsSource::Exp(e) = &rhs
        && c_arrays::start_slice_assign(ctx, cref, e)?
    {
        return Ok(true);
    }
    c_runtime::emit_start_assign(ctx, cref, rhs)
}

/// The byte stride of an array of `wty` scalars.
pub(super) fn sim_array_stride(wty: WTy) -> u32 {
    match wty {
        WTy::F64 => 8,
        WTy::I32 => 4,
    }
}

/// A String, array or record slot read as a value: `c_runtime` and `c_arrays`
/// lower those where they reach them.
fn emit_retain_top(heap: bool) -> Result<()> {
    match heap {
        true => crate::Codegen::lower::unsupported("a String, array or record slot as a value here"),
        false => Ok(()),
    }
}

/// An array with a zero dimension, which scalarizes to nothing (C's
/// `hasZeroDimension` arm of `daeExpCrefRhs`).
fn try_emit_empty_sim_array(cref: &DAE::ComponentRef) -> Result<bool> {
    let ty = cref_leaf_value_type(cref)?;
    if !type_array_dims(&ty).iter().any(|d| dim_is_zero(d)) || !matches!(sig_ty(&ty)?, SigTy::Array { .. }) {
        return Ok(false);
    }
    crate::Codegen::lower::unsupported("an empty model array as a value here")
}

/// A whole array or slice of a model variable as a value (C's
/// `daeExpCrefRhsArrayBox`); a fully indexed one is a scalar.
fn try_emit_sim_array_box(cref: &DAE::ComponentRef) -> Result<Option<WTy>> {
    let Some((leaf_ty, leaf_subs)) = cref_leaf(cref) else {
        return Ok(None);
    };
    let Ok(dims) = const_dims(leaf_ty) else { return Ok(None) };
    if !matches!(
        sig_ty_quiet(array_elem_type(leaf_ty)),
        Ok(SigTy::Real | SigTy::Int | SigTy::Bool | SigTy::Str | SigTy::Record { .. })
    ) {
        return Ok(None);
    }
    let subs: Vec<&metamodelica::Ref<DAE::Subscript>> = (&**leaf_subs).into_iter().collect();
    if dims.is_empty() || subs.len() > dims.len() {
        return Ok(None);
    }
    let scalar = subs.len() == dims.len()
        && subs
            .iter()
            .all(|s| matches!(&***s, DAE::Subscript::INDEX { exp } if const_index_value(exp).is_some()));
    if scalar {
        return Ok(None);
    }
    model_array_unsupported("as a value", cref)
}

pub(super) fn cref_leaf(cr: &DAE::ComponentRef) -> Option<(&DAE::Type, &List<metamodelica::Ref<DAE::Subscript>>)> {
    use DAE::ComponentRef as C;
    match cr {
        C::CREF_QUAL { componentRef, .. } => cref_leaf(componentRef),
        C::CREF_IDENT {
            identType,
            subscriptLst,
            ..
        } => Some((identType, subscriptLst)),
        _ => None,
    }
}

pub(super) fn array_elem_type(ty: &DAE::Type) -> &DAE::Type {
    match ty {
        DAE::Type::T_ARRAY { ty, .. } => array_elem_type(ty),
        other => other,
    }
}

/// `cr` with its leaf subscripts replaced by the constant element index.
pub(super) fn cref_with_leaf_subs(cr: &DAE::ComponentRef, index: &[i32]) -> metamodelica::Ref<DAE::ComponentRef> {
    let subs = index.iter().map(|i| {
        metamodelica::Ref::new(DAE::Subscript::INDEX {
            exp: metamodelica::Ref::new(DAE::Exp::ICONST { integer: *i }),
        })
    });
    cref_with_leaf_subscripts(cr, subs.collect())
}

/// `cr` with its leaf subscripts replaced by `subs`.
pub(super) fn cref_with_leaf_subscripts(
    cr: &DAE::ComponentRef,
    subs: Vec<metamodelica::Ref<DAE::Subscript>>,
) -> metamodelica::Ref<DAE::ComponentRef> {
    use DAE::ComponentRef as C;
    match cr {
        C::CREF_IDENT { ident, identType, .. } => metamodelica::Ref::new(C::CREF_IDENT {
            ident: ident.clone(),
            identType: identType.clone(),
            subscriptLst: subs.into_iter().collect(),
        }),
        C::CREF_QUAL {
            ident,
            identType,
            subscriptLst,
            componentRef,
        } => metamodelica::Ref::new(C::CREF_QUAL {
            ident: ident.clone(),
            identType: identType.clone(),
            subscriptLst: subscriptLst.clone(),
            componentRef: cref_with_leaf_subscripts(componentRef, subs),
        }),
        other => metamodelica::Ref::new(other.clone()),
    }
}

/// The 1-based indices a constant `SLICE` subscript selects: `lo:hi`, `lo:s:hi`
/// or `{i, j, …}` of literals.
pub(super) fn const_index_list(exp: &DAE::Exp) -> Option<Vec<i32>> {
    match exp {
        DAE::Exp::RANGE { start, step, stop, .. } => {
            let lo = const_index_value(start)?;
            let hi = const_index_value(stop)?;
            let step = step.as_ref().map_or(Some(1), |e| const_index_value(e))?;
            if step == 0 {
                return None;
            }
            let mut out = Vec::new();
            let mut i = lo;
            while if step > 0 { i <= hi } else { i >= hi } {
                out.push(i);
                i += step;
            }
            Some(out)
        }
        DAE::Exp::ARRAY { array, .. } => (&**array).into_iter().map(|e| const_index_value(e)).collect(),
        DAE::Exp::SHARED_LITERAL { exp, .. } => const_index_list(exp),
        _ => None,
    }
}

/// C's `Expression.hasZeroDimension` for one dimension: a size known to be zero.
/// An unknown (`:`) dimension is not one — it says nothing about the shape.
fn dim_is_zero(dim: &DAE::Dimension) -> bool {
    match dim {
        DAE::Dimension::DIM_INTEGER { integer } => *integer == 0,
        DAE::Dimension::DIM_ENUM { size, .. } => *size == 0,
        DAE::Dimension::DIM_EXP { exp } => matches!(&**exp, DAE::Exp::ICONST { integer: 0 }),
        _ => false,
    }
}

/// A whole record model variable as a value: `c_records` reads one where it
/// reaches it.
fn try_emit_sim_record_gather(cref: &DAE::ComponentRef) -> Result<bool> {
    let leaf_ty = cref_leaf_value_type(cref)?;
    match record_fields(&leaf_ty)? {
        Some(_) => crate::Codegen::lower::unsupported("a model record as a value here"),
        None => Ok(false),
    }
}

/// A whole record model variable assigned from a value: `c_records` stores
/// one where it reaches it.
fn try_emit_sim_record_scatter(cref: &DAE::ComponentRef) -> Result<bool> {
    let leaf_ty = cref_leaf_value_type(cref)?;
    match record_fields(&leaf_ty)? {
        Some(_) => crate::Codegen::lower::unsupported("a model record assigned here"),
        None => Ok(false),
    }
}

/// `omc_string_store` into the String variable at `off` of a C model.
fn compile_sim_string_assign(ctx: &mut FnCtx, off: SimOff, rhs: RhsSource) -> Result<bool> {
    let RhsSource::Exp(e) = &rhs else {
        return Err("Codegen: String assignment of this form not lowered");
    };
    let e: &DAE::Exp = e;
    let value = c_runtime::emit_string(ctx, e)?;
    let old = ctx.alloc_temp(VTy::Ptr);
    let rel = ctx.emit_sim_base(off)?;
    ctx.emit(Op::PtrLoad(rel));
    ctx.emit(we::Instruction::LocalSet(old));
    let rel = ctx.emit_sim_base(off)?;
    ctx.emit(we::Instruction::LocalGet(value));
    ctx.emit(Op::PtrStore(rel));
    c_runtime::release_string(ctx, old);
    Ok(true)
}

/// `omc_string_store` of the String at `value` into the String variable
/// `cref` of a C model: it takes a reference of its own and drops the one
/// it held. `false` if `cref` is not such a variable.
pub(super) fn emit_sim_string_store(ctx: &mut FnCtx, cref: &DAE::ComponentRef, value: u32) -> Result<bool> {
    use we::Instruction as I;
    let addr = ctx.alloc_temp(VTy::Ptr);
    match sim_string_slot(ctx, cref)? {
        Some(off) => ctx.emit_sim_addr(off)?,
        None if emit_sim_string_elem_addr(ctx, cref)? => {}
        None => return Ok(false),
    }
    ctx.emit(I::LocalSet(addr));
    let old = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(addr));
    ctx.emit(Op::PtrLoad(0));
    ctx.emit(I::LocalSet(old));
    ctx.emit(I::LocalGet(addr));
    ctx.emit(I::LocalGet(value));
    ctx.emit(Op::CCall(Arc::new(CFn::runtime(
        "omc_rc_retain",
        &[VTy::Ptr],
        Some(VTy::Ptr),
    ))));
    ctx.emit(Op::PtrStore(0));
    c_runtime::release_string(ctx, old);
    Ok(true)
}

/// Push the address of `cref`, an element of a String array of a C model
/// with a subscript that is not constant; `false` if it is not one.
pub(super) fn emit_sim_string_elem_addr(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<bool> {
    if cref_subs(cref) != CrefSubs::Other {
        return Ok(false);
    }
    let Some((base, sub_exps)) = array_ref_of(cref)? else {
        return Ok(false);
    };
    if sub_exps.iter().all(|e| const_index_value(e).is_some()) {
        return Ok(false);
    }
    let sim = ctx.sim()?;
    let Some(group) = sim
        .array_groups
        .get(&base)
        .filter(|g| g.heap && g.dims.len() == sub_exps.len())
        .cloned()
    else {
        return Ok(false);
    };
    let pointer = sim.c_data.is_pointer_at(group.base_off);
    if !pointer {
        return Ok(false);
    }
    emit_sim_flat_index(ctx, &group.dims, &sub_exps)?;
    ctx.emit(we::Instruction::I32Const(super::c_layout::ptr_size() as i32));
    ctx.emit(we::Instruction::I32Mul);
    ctx.emit_sim_addr(group.base_off)?;
    ctx.emit(we::Instruction::I32Add);
    Ok(true)
}

/// The String variable of a C model that `cref` names.
pub(super) fn sim_string_slot(ctx: &FnCtx, cref: &DAE::ComponentRef) -> Result<Option<SimOff>> {
    let sim = ctx.sim()?;
    let c = &sim.c_data;
    let Some(slot) = sim_var_key(sim, cref).ok().and_then(|k| sim.vars.get(&k)) else {
        return Ok(None);
    };
    let pointer = c.is_pointer_at(slot.off);
    Ok((pointer && slot.heap && slot.negate == Neg::None).then_some(slot.off))
}

/// The decline of a model array `cref` used `how` here.
fn model_array_unsupported<T>(how: &str, cref: &DAE::ComponentRef) -> Result<T> {
    let shown = openmodelica_frontend_dump::ComponentReferenceBasics::printComponentRefStr(&metamodelica::Ref::new(
        cref.clone(),
    ))
    .map(|s| s.to_string())
    .unwrap_or_default();
    crate::Codegen::lower::unsupported(&format!("a model array {how} here: {shown}"))
}
