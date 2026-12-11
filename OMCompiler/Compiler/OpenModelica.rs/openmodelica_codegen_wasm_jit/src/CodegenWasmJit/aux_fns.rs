//! The model's auxiliary exported functions: init/sample, synchronous,
//! bound attributes, zero crossings, relations, delay and spatialDistribution.

use super::*;

/// The initial equations the backend removed as redundant, kept as `0 = <exp>`
/// checks. A `SCONST` residual is C's `res = 0`, never inconsistent.
pub(super) fn removed_init_residuals(sim_code: &SimCode::SimCode) -> Vec<&metamodelica::Ref<DAE::Exp>> {
    lst(&sim_code.removedInitialEquations)
        .filter_map(|eq| match &**eq {
            SimCode::SimEqSystem::SES_RESIDUAL { exp, .. } => Some(exp),
            _ => None,
        })
        .filter(|exp| !matches!(&***exp, DAE::Exp::SCONST { .. }))
        .collect()
}

/// Build `functionRemovedInitialEquations(SimData*)`. The first residual off zero
/// stops the function; a non-residual entry is an ordinary equation.
pub(super) fn build_removed_init_eqs_fn(
    sim_code: &SimCode::SimCode,
    layout: &SimLayout,
    var_map: &SimVarMap,
    eq_index: &HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>>,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Result<we::Function> {
    let mut ctx = FnCtx::new_sim(sim_ctx(var_map), by_name, literals);
    ctx.emit_removed_init_reset(layout.removed_init_idx_off)?;
    let mut pending: BTreeMap<SimOff, Vec<u8>> = BTreeMap::new();
    let mut index = 0u32;
    for eq in lst(&sim_code.removedInitialEquations) {
        match &**eq {
            SimCode::SimEqSystem::SES_RESIDUAL { exp, .. } => {
                if matches!(&**exp, DAE::Exp::SCONST { .. }) {
                    continue;
                }
                emit_sim_const_stores(&mut ctx, &core::mem::take(&mut pending))?;
                ctx.emit_removed_init_residual(index, exp, layout.removed_init_res_off, layout.removed_init_idx_off)?;
                index += 1;
            }
            _ => lower_unit(&mut ctx, &EqUnit::Eq(eq, None), eq_index, &mut pending)?,
        }
    }
    emit_sim_const_stores(&mut ctx, &pending)?;
    Ok(finish_fn(ctx))
}

/// Build `functionInitSynchronous(SimData*)` — C's `function_initSynchronous`.
pub(super) fn build_init_synchronous_fn(
    clocks: &[ClockInfo],
    layout: &SimLayout,
    var_map: &SimVarMap,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Result<we::Function> {
    let mut ctx = FnCtx::new_sim(sim_ctx(var_map), by_name, literals);
    let inits: Vec<ClockInit> = clocks
        .iter()
        .enumerate()
        .map(|(i, c)| ClockInit {
            off: layout.base_clock_off(i as u32),
            resolution: match &*c.kind {
                DAE::ClockKind::RATIONAL_CLOCK { resolution, .. } => Some(resolution.clone()),
                _ => None,
            },
            start_interval: match &*c.kind {
                DAE::ClockKind::EVENT_CLOCK { startInterval, .. } => Some(startInterval.clone()),
                _ => None,
            },
            sub_offs: (0..c.meta.sub.len() as u32)
                .map(|k| layout.sub_clock_off(c.meta.sub_base + k))
                .collect(),
        })
        .collect();
    ctx.emit_init_synchronous(&inits)?;
    let (locals, instrs) = ctx.finish_sim();
    let mut func = we::Function::new(locals.into_iter().map(|t| (1u32, t)));
    for i in &instrs {
        func.instruction(i);
    }
    Ok(func)
}

/// Build `functionUpdateSynchronous(SimData*, base_idx)` — C's
/// `function_updateSynchronous`, whose `switch` becomes one `if` per base clock.
pub(super) fn build_update_synchronous_fn(
    clocks: &[ClockInfo],
    layout: &SimLayout,
    var_map: &SimVarMap,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Result<we::Function> {
    let mut ctx = FnCtx::new_sim_params(sim_ctx(var_map), by_name, literals, 2);
    for (i, c) in clocks.iter().enumerate() {
        let update = match &*c.kind {
            DAE::ClockKind::RATIONAL_CLOCK { intervalCounter, .. } => ClockUpdate::Rational(intervalCounter.clone()),
            DAE::ClockKind::REAL_CLOCK { interval } => ClockUpdate::Real(interval.clone()),
            DAE::ClockKind::INFERRED_CLOCK => ClockUpdate::Inferred,
            DAE::ClockKind::EVENT_CLOCK { .. } | DAE::ClockKind::SOLVER_CLOCK { .. } => ClockUpdate::Nothing,
        };
        if matches!(update, ClockUpdate::Nothing) {
            continue;
        }
        ctx.sim_index_guard(i as u32);
        ctx.emit_update_synchronous(layout.base_clock_off(i as u32), &update)?;
        ctx.sim_end_block();
    }
    let (locals, instrs) = ctx.finish_sim();
    let mut func = we::Function::new(locals.into_iter().map(|t| (1u32, t)));
    for i in &instrs {
        func.instruction(i);
    }
    Ok(func)
}

/// Build `functionEquationsSynchronous(SimData*, sub_idx)` — C's
/// `function_equationsSynchronous`, with the (base, sub) pair flattened to the
/// sub-clock's index in the `SimData` sub-clock region.
pub(super) fn build_equations_synchronous_fn(
    clocks: &[ClockInfo],
    layout: &SimLayout,
    var_map: &SimVarMap,
    eq_index: &HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>>,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Result<we::Function> {
    let mut ctx = FnCtx::new_sim_params(sim_ctx(var_map), by_name, literals, 2);
    for c in clocks {
        for (k, eqs) in c.sub_eqs.iter().enumerate() {
            let flat = c.meta.sub_base + k as u32;
            ctx.sim_index_guard(flat);
            ctx.set_sub_clock(Some(layout.sub_clock_off(flat)));
            for eq in eqs {
                lower_equation(&mut ctx, eq, eq_index)?;
            }
            ctx.set_sub_clock(None);
            ctx.sim_end_block();
        }
    }
    let (locals, instrs) = ctx.finish_sim();
    let mut func = we::Function::new(locals.into_iter().map(|t| (1u32, t)));
    for i in &instrs {
        func.instruction(i);
    }
    Ok(func)
}

/// Build `functionInitStartValues(SimData*)`: every real variable's `start`
/// attribute slot, in real-variable index order — the values C's `_init.bin`
/// carries. The driver copies the slots over the live region afterwards (C's
/// `setAllVarsToStart`), so `-iif`/`-override` land in between. Literals only, as
/// in C's `SerializeInitBin.literalElements`: evaluating a parameter-bound start here
/// would put it on the wrong side of the `pre`-value snapshot.
pub(super) fn build_init_start_values_fn(
    reals: &[&SimCodeVar::SimVar],
    pos: &RealPositions,
    lz: &openmodelica_sim_meta::Layout<Sz>,
    var_map: &SimVarMap,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Result<we::Function> {
    let mut ctx = FnCtx::new_sim(sim_ctx(var_map), by_name, literals);
    let starts: Vec<(f64, SimOff)> = reals
        .iter()
        .enumerate()
        .map(|(i, sv)| {
            Ok((
                literal_value(&sv.initialValue).unwrap_or(0.0),
                at_real(&lz.start_off, &pos.fixed(i))?,
            ))
        })
        .collect::<Result<_>>()?;
    let fills: Vec<(SimOff, Sz, f64)> = pos
        .dyn_reals
        .iter()
        .map(|(dv, idx)| {
            Ok((
                at_real(&lz.start_off, idx)?,
                dv.len(),
                literal_value(&dv.sv.initialValue).unwrap_or(0.0),
            ))
        })
        .collect::<Result<_>>()?;
    ctx.emit_init_start_values(&starts, &fills)?;
    let (locals, instrs) = ctx.finish_sim();
    let mut func = we::Function::new(locals.into_iter().map(|t| (1u32, t)));
    for i in &instrs {
        func.instruction(i);
    }
    Ok(func)
}

/// The attribute equations in C's `min`, `max`, `nominal`, `start` group order.
/// A start equation assigns `$START.<var>`, i.e. that variable's `start` attribute.
pub(super) fn bound_attr_equations(
    sim_code: &SimCode::SimCode,
) -> Vec<(
    Attr,
    &metamodelica::Ref<DAE::ComponentRef>,
    &metamodelica::Ref<DAE::Exp>,
)> {
    let mut out = Vec::new();
    for (attr, eqs) in [
        (Attr::Min, &sim_code.minValueEquations),
        (Attr::Max, &sim_code.maxValueEquations),
        (Attr::Nominal, &sim_code.nominalValueEquations),
        (Attr::Start, &sim_code.startValueEquations),
    ] {
        for eq in lst(eqs) {
            if let SimCode::SimEqSystem::SES_SIMPLE_ASSIGN { cref, exp, .. } = &**eq {
                out.push((attr, cref, exp));
            }
        }
    }
    out
}

/// What C's `_init.bin` records for an attribute, i.e. what
/// `SerializeInitBin.literalElements` serializes: a literal, and nothing else.
pub(super) fn literal_value(exp: &Option<metamodelica::Ref<DAE::Exp>>) -> Option<f64> {
    fn eval(e: &DAE::Exp) -> Option<f64> {
        use DAE::Exp as E;
        match e {
            E::ICONST { integer } => Some(*integer as f64),
            E::RCONST { real } => Some(real.into_inner()),
            E::BCONST { bool } => Some(*bool as u8 as f64),
            E::ENUM_LITERAL { index, .. } => Some(*index as f64),
            E::REDUCTION { expr, .. } => eval(expr),
            _ => None,
        }
    }
    exp.as_deref().and_then(eval)
}

/// Build `functionUpdateBoundVariableAttributes(SimData*)`. An attribute bound to a
/// parameter is not a constant, so the backend hands it over as an equation; only
/// here, after `functionParameters`, does it have a value. Every attribute is
/// evaluated (as C does) and left in the log region, whatever else it feeds.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_update_bound_attrs_fn(
    sim_code: &SimCode::SimCode,
    layout: &SimLayout,
    defaults: &[(SimOff, ConstSlot)],
    dyn_defaults: &[(SimOff, Sz, ConstSlot, u32)],
    attr_targets: &AttrTargetMap,
    var_map: &SimVarMap,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
    ty: u32,
    bodies: &mut Vec<we::Function>,
    pool: &mut ChunkPool,
) -> Result<SplitFn> {
    let mut attrs: Vec<AttrEq> = Vec::new();
    for (i, (attr, cref, exp)) in bound_attr_equations(sim_code).into_iter().enumerate() {
        let key = sim_cref_key(cref)
            .ok()
            .map(|k| k.strip_prefix("$START.").unwrap_or(&k).to_string());
        let targets = key
            .as_deref()
            .and_then(|k| attr_targets.get(k))
            .cloned()
            .unwrap_or_default();
        let var = match attr {
            Attr::Start => key.as_deref().and_then(|k| var_map.vars.get(k)),
            _ => None,
        };
        attrs.push((
            attr,
            exp.clone(),
            targets,
            layout.attr_log_off + SimOff::from(i as u32 * 8),
            var,
        ));
    }
    let chunks = build_attr_chunks(
        "functionUpdateBoundVariableAttributes",
        defaults,
        dyn_defaults,
        &attrs,
        &[],
        1,
        ty,
        var_map,
        by_name,
        literals,
        pool,
    )?;
    let slot = bodies.len();
    bodies.push(empty_eqfn());
    Ok(SplitFn {
        slot,
        chunks,
        n_params: 1,
        pre_calls: Vec::new(),
    })
}

type AttrEq = (Attr, metamodelica::Ref<DAE::Exp>, AttrTargets, SimOff, Option<SimSlot>);

/// Lower `attrs` into chunk functions in `pool`, `defaults` heading the first: one
/// function for all of them can exceed wasm's limit on locals.
#[allow(clippy::too_many_arguments)]
fn build_attr_chunks(
    name: &str,
    defaults: &[(SimOff, ConstSlot)],
    dyn_defaults: &[(SimOff, Sz, ConstSlot, u32)],
    attrs: &[AttrEq],
    masks: &[Option<u32>],
    n_params: u32,
    ty: u32,
    var_map: &SimVarMap,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
    pool: &mut ChunkPool,
) -> Result<Vec<usize>> {
    let first = pool.len();
    let mut i = 0;
    while i < attrs.len() || pool.len() == first {
        let mut ctx = FnCtx::new_sim_params(sim_ctx(var_map), by_name, &mut *literals, n_params);
        let (d, dd) = if pool.len() == first {
            (defaults, dyn_defaults)
        } else {
            (&[][..], &[][..])
        };
        i += ctx.emit_update_bound_attrs(d, dd, &attrs[i..], masks.get(i..).unwrap_or(&[]), chunk_instrs())?;
        pool.push(finish_fn(ctx), ty, format!("{name}${}", pool.len() - first));
    }
    Ok((first..pool.len()).collect())
}

/// The chunks of `functionUpdateTunableParameters(SimData*, mask)` for its
/// attribute equations: each one `mask_of` names, under its byte of the mask.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_tunable_attrs_fn(
    sim_code: &SimCode::SimCode,
    layout: &SimLayout,
    attr_targets: &AttrTargetMap,
    var_map: &SimVarMap,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
    mask_of: &HashMap<i32, u32>,
    ty: u32,
    pool: &mut ChunkPool,
) -> Result<Vec<usize>> {
    let mut attrs: Vec<AttrEq> = Vec::new();
    let mut masks = Vec::new();
    let mut i = 0u32;
    for (attr, eqs) in [
        (Attr::Min, &sim_code.minValueEquations),
        (Attr::Max, &sim_code.maxValueEquations),
        (Attr::Nominal, &sim_code.nominalValueEquations),
        (Attr::Start, &sim_code.startValueEquations),
    ] {
        for eq in lst(eqs) {
            let SimCode::SimEqSystem::SES_SIMPLE_ASSIGN { index, cref, exp, .. } = &**eq else {
                continue;
            };
            let log_off = layout.attr_log_off + SimOff::from(i * 8);
            i += 1;
            let Some(&k) = mask_of.get(index).filter(|_| attr != Attr::Start) else {
                continue;
            };
            let targets = sim_cref_key(cref)
                .ok()
                .and_then(|key| attr_targets.get(&key).cloned())
                .unwrap_or_default();
            attrs.push((attr, exp.clone(), targets, log_off, None));
            masks.push(Some(k));
        }
    }
    if attrs.is_empty() {
        return Ok(Vec::new());
    }
    build_attr_chunks(
        "functionUpdateTunableParameters$attrs",
        &[],
        &[],
        &attrs,
        &masks,
        2,
        ty,
        var_map,
        by_name,
        literals,
        pool,
    )
}

/// Build `functionAttrDefaults(SimData*)`: the constant attribute defaults only, for
/// a solver built before initialization.
pub(super) fn build_attr_defaults_fn(
    defaults: &[(SimOff, ConstSlot)],
    dyn_defaults: &[(SimOff, Sz, ConstSlot, u32)],
    var_map: &SimVarMap,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Result<we::Function> {
    let mut ctx = FnCtx::new_sim(sim_ctx(var_map), by_name, literals);
    ctx.emit_update_bound_attrs(defaults, dyn_defaults, &[], &[], usize::MAX)?;
    let (locals, instrs) = ctx.finish_sim();
    let mut func = we::Function::new(locals.into_iter().map(|t| (1u32, t)));
    for i in &instrs {
        func.instruction(i);
    }
    Ok(func)
}

/// Build `functionZeroCrossings(SimData*, gout)`: evaluate each crossing into
/// `gout` (see [`FnCtx::emit_zero_crossings`]).
pub(super) fn build_zero_crossings_fn(
    crossings: &[ZcInfo],
    var_map: &SimVarMap,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Result<we::Function> {
    let sim = SimCtx {
        zc_context: true,
        ..sim_ctx(var_map)
    };
    let mut ctx = FnCtx::new_sim_params(sim, by_name, literals, 2);
    ctx.emit_zero_crossings(crossings, 1)?;
    let (locals, instrs) = ctx.finish_sim();
    let mut func = we::Function::new(locals.into_iter().map(|t| (1u32, t)));
    for i in &instrs {
        func.instruction(i);
    }
    Ok(func)
}

/// Build `functionUpdateRelations(SimData*)`: C's `function_updateRelations(data,
/// 0)`, the exact recomputation of every `relations[]` entry.
pub(super) fn build_update_relations_fn(
    relations: &[Option<metamodelica::Ref<DAE::Exp>>],
    var_map: &SimVarMap,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Result<we::Function> {
    let sim = SimCtx {
        zc_context: true,
        ..sim_ctx(var_map)
    };
    let mut ctx = FnCtx::new_sim(sim, by_name, literals);
    ctx.emit_update_relations(relations, var_map.relations_off)?;
    let (locals, instrs) = ctx.finish_sim();
    let mut func = we::Function::new(locals.into_iter().map(|t| (1u32, t)));
    for i in &instrs {
        func.instruction(i);
    }
    Ok(func)
}

/// Build `functionNextTimeEvent(SimData*)` (C's `function_nextTimeEvent`).
pub(super) fn build_next_time_event_fn(
    triggers: &[(metamodelica::Ref<DAE::Exp>, bool)],
    var_map: &SimVarMap,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Result<we::Function> {
    let mut ctx = FnCtx::new_sim(sim_ctx(var_map), by_name, literals);
    ctx.emit_next_time_event(triggers)?;
    let (locals, instrs) = ctx.finish_sim();
    let mut func = we::Function::new(locals.into_iter().map(|t| (1u32, t)));
    for i in &instrs {
        func.instruction(i);
    }
    Ok(func)
}

/// Build `functionStoreDelayed(SimData*)` (C's `function_storeDelayed`): append
/// each `delay(...)` expression's current value to its ring buffer. The delays of
/// for-loops are unrolled, one buffer per iteration.
pub(super) fn build_store_delayed_fn(
    sim_code: &SimCode::SimCode,
    var_map: &SimVarMap,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Result<we::Function> {
    let delayed = delayed_exps(sim_code)?;
    let sim = sim_ctx(var_map);
    let mut ctx = FnCtx::new_sim(sim, by_name, literals);
    ctx.emit_store_delayed(&delayed)?;
    let (locals, instrs) = ctx.finish_sim();
    let mut func = we::Function::new(locals.into_iter().map(|t| (1u32, t)));
    for i in &instrs {
        func.instruction(i);
    }
    Ok(func)
}

/// The `delay(...)` expressions as `(index, expression, delay, delayMax)`, the
/// delays of for-loops unrolled.
pub(super) fn delayed_exps(sim_code: &SimCode::SimCode) -> Result<Vec<DelayedExp>> {
    let mut delayed: Vec<DelayedExp> = lst(&sim_code.delayedExps.delayedExps)
        .map(|(i, (e, d, dmax))| (*i, e.clone(), d.clone(), dmax.clone()))
        .collect();
    for (idx, (e, d, dmax), iters) in lst(&sim_code.delayedExps.delayedLoops) {
        let mut combos: Vec<Vec<(String, metamodelica::Ref<DAE::Exp>)>> = vec![Vec::new()];
        for iter in lst(iters) {
            let (name, values, sub_iters) = iterator_bindings(iter)?;
            let mut next = Vec::with_capacity(combos.len() * values.len());
            for (pos, value) in values.iter().enumerate() {
                for combo in &combos {
                    let mut combo = combo.clone();
                    combo.push((name.clone(), value.clone()));
                    for (sub_name, table) in &sub_iters {
                        let v = table
                            .get(pos)
                            .ok_or("CodegenWasmJit: dependent iterator range is too short")?;
                        combo.push((sub_name.clone(), v.clone()));
                    }
                    next.push(combo);
                }
            }
            combos = next;
        }
        for combo in &combos {
            let bind = |x: &metamodelica::Ref<DAE::Exp>| -> Result<metamodelica::Ref<DAE::Exp>> {
                let mut x = x.clone();
                for (name, value) in combo {
                    x = subst_iterator(&x, name, value)?;
                }
                Ok(x)
            };
            let Some(i) = crate::CodegenWasmJitFunctions::fold_int(&bind(idx)?) else {
                return Err("CodegenWasmJit: `delay` index of a for-loop is not constant");
            };
            delayed.push((i, bind(e)?, bind(d)?, bind(dmax)?));
        }
    }
    Ok(delayed)
}

pub(super) type DelayedExp = (
    i32,
    metamodelica::Ref<DAE::Exp>,
    metamodelica::Ref<DAE::Exp>,
    metamodelica::Ref<DAE::Exp>,
);

/// Build `functionInitDelay(SimData*)`: `rt_delay_init(n_delays, time)`, called at
/// init with `time == startTime`.
pub(super) fn build_init_delay_fn(n_delays: u32) -> we::Function {
    use we::Instruction as I;
    let mut f = we::Function::new([]);
    f.instruction(&I::I32Const(n_delays as i32));
    f.instruction(&I::LocalGet(0)); // SimData*
    f.instruction(&I::F64Load(crate::CodegenWasmJitFunctions::mem_arg(0, 3))); // time (TIME_OFF)
    f.instruction(&I::Call(
        rt_index("rt_delay_init").expect("rt_delay_init is a runtime builtin"),
    ));
    f.instruction(&I::End);
    f
}

/// The model's `spatialDistribution(...)` operators, lowest index first (the
/// backend collects them in reverse).
pub(super) fn spatial_ops(sim_code: &SimCode::SimCode) -> Vec<SimCode::SpatialDistribution> {
    let mut ops: Vec<SimCode::SpatialDistribution> = lst(&sim_code.spatialInfo.spatialDistributions).cloned().collect();
    ops.sort_by_key(|sd| sd.index);
    ops
}

/// Build `functionStoreSpatialDistribution(SimData*)`; see [`FnCtx::emit_store_spatial`].
pub(super) fn build_store_spatial_fn(
    sim_code: &SimCode::SimCode,
    var_map: &SimVarMap,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Result<we::Function> {
    let sim = sim_ctx(var_map);
    let mut ctx = FnCtx::new_sim(sim, by_name, literals);
    ctx.emit_store_spatial(&spatial_ops(sim_code))?;
    let (locals, instrs) = ctx.finish_sim();
    let mut func = we::Function::new(locals.into_iter().map(|t| (1u32, t)));
    for i in &instrs {
        func.instruction(i);
    }
    Ok(func)
}

/// Build `functionInitSpatialDistribution(SimData*)`; see [`FnCtx::emit_init_spatial`].
pub(super) fn build_init_spatial_fn(
    sim_code: &SimCode::SimCode,
    var_map: &SimVarMap,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
) -> Result<we::Function> {
    let sim = sim_ctx(var_map);
    let mut ctx = FnCtx::new_sim(sim, by_name, literals);
    ctx.emit_init_spatial(var_map.n_spatial, &spatial_ops(sim_code))?;
    let (locals, instrs) = ctx.finish_sim();
    let mut func = we::Function::new(locals.into_iter().map(|t| (1u32, t)));
    for i in &instrs {
        func.instruction(i);
    }
    Ok(func)
}

/// Lower a single `SimEqSystem` into the current equation function.
pub(crate) fn lower_equation(
    ctx: &mut FnCtx,
    eq: &SimCode::SimEqSystem,
    eq_index: &HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>>,
) -> Result<()> {
    // C's `SIM_PROF_TICK_EQ` / `SIM_PROF_ACC_EQ` around a profiled block: every
    // equation under `all`, the linear and nonlinear systems under `blocks` — where
    // C's tick counts one call, its nonlinear block takes it back (the residual
    // calls count) and its linear one adds the setup call.
    let prof = ctx.sim.as_ref().and_then(|s| s.prof.clone());
    let clock = prof.as_ref().and_then(|p| p.block_clock(eq_index_of(eq)));
    if let Some(c) = clock {
        crate::CodegenWasmJitFunctions::emit_prof(ctx, clock, "rt_prof_tick")?;
        let all = prof.as_ref().is_some_and(|p| p.all());
        let ncall = match eq {
            SimCode::SimEqSystem::SES_NONLINEAR { .. } if !all => -1,
            SimCode::SimEqSystem::SES_LINEAR { .. } if !all => 1,
            _ => 0,
        };
        if ncall != 0 {
            ctx.emit(we::Instruction::I32Const(c as i32));
            ctx.emit(we::Instruction::I32Const(ncall));
            ctx.emit(we::Instruction::Call(rt_index("rt_prof_add_ncall")?));
        }
    }
    let _g = crate::CodegenWasmJitFunctions::PartGuard::new(format!("equation {}", eq_index_of(eq)));
    let outer = ctx.eq;
    if eq_index_of(eq) > 0 {
        ctx.eq = eq_index_of(eq);
    }
    let r = lower_equation_inner(ctx, eq, eq_index);
    ctx.eq = outer;
    r?;
    crate::CodegenWasmJitFunctions::emit_prof(ctx, clock, "rt_prof_acc")
}
