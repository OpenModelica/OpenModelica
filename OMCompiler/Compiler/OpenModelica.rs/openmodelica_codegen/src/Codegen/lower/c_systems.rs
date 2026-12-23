//! The functions of an equation system of a C model, as the C templates emit
//! them: `equationNonlinear`, `generateNonLinearResidualFunction` and
//! `getIterationVars`.

use super::c_data::abi::{DATA, NONLINEAR_SYSTEM_DATA, RESIDUAL_USERDATA, SIMULATION_INFO, threadData_t};
use super::c_data::error_state;
use super::*;
use crate::Codegen::lower::c_layout::{c_offset, c_size};
use openmodelica_codegen_util::SimCodeCodegenUtil::ColumnGroup;

fn runtime_call(name: &'static str, params: &'static [VTy], result: Option<VTy>) -> Op {
    Op::CCall(Arc::new(CFn::runtime(name, params, result)))
}

/// Ops past which [`Split::emit`] moves code into functions of its own: the
/// memory of Cranelift grows with the variables times the blocks of a function.
/// `OMC_NATIVE_SPLIT_OPS` overrides it.
pub(crate) fn split_ops() -> usize {
    static N: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *N.get_or_init(|| {
        std::env::var("OMC_NATIVE_SPLIT_OPS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1 << 15)
    })
}

/// The functions that [`Split::emit`] moved code of a native function into, with
/// its pointer parameters: name, locals and ops.
pub(crate) struct Split {
    name: String,
    pub(crate) made: Vec<(String, Vec<VTy>, Vec<Op>)>,
}

impl Split {
    pub(crate) fn new(name: String) -> Self {
        Split { name, made: Vec::new() }
    }

    /// `piece` for each of `items` in `ctx` until it holds [`split_ops`] ops, the
    /// rest in functions `<name>_split<k>` that `ctx` calls in order. The pieces
    /// share only the parameters and what `setup` makes in each function. With
    /// `release`, a split function releases the slots of its pieces at its end.
    pub(crate) fn emit<S, T>(
        &mut self,
        ctx: &mut FnCtx,
        release: bool,
        items: impl IntoIterator<Item = T>,
        mut setup: impl FnMut(&mut FnCtx) -> S,
        mut piece: impl FnMut(&mut FnCtx, &S, T) -> Result<()>,
    ) -> Result<()> {
        use we::Instruction as I;
        let limit = split_ops();
        let mut items = items.into_iter().peekable();
        if items.peek().is_some() && ctx.instr_len() < limit {
            let state = setup(ctx);
            while ctx.instr_len() < limit {
                let Some(item) = items.next() else {
                    return Ok(());
                };
                piece(ctx, &state, item)?;
            }
        }
        while items.peek().is_some() {
            let name = format!("{}_split{}", self.name, self.made.len());
            let sim = ctx.sim()?.clone();
            let mut c = FnCtx::new_native_params(sim, ctx.n_params);
            c.eq = ctx.eq;
            c.emit(I::Block(we::BlockType::Empty));
            c.c_return = Some(c.ctrl_depth());
            let state = setup(&mut c);
            while c.instr_len() < limit {
                let Some(item) = items.next() else {
                    break;
                };
                piece(&mut c, &state, item)?;
            }
            c.emit(I::End);
            c.c_return = None;
            if release {
                let slots = c.c_slots.clone();
                super::c_arrays::release_slots(&mut c, &slots);
            }
            let (locals, ops) = c.finish_native();
            for param in 0..ctx.n_params {
                ctx.emit(I::LocalGet(param));
            }
            ctx.emit(Op::CCall(Arc::new(CFn {
                name: name.clone().into(),
                params: vec![VTy::Ptr; ctx.n_params as usize].into(),
                result: None,
                agg: None,
            })));
            ctx.emit_error_check();
            self.made.push((name, locals, ops));
        }
        Ok(())
    }
}

fn emit_error_check(ctx: &mut FnCtx) {
    use we::Instruction as I;
    ctx.emit(I::LocalGet(1));
    ctx.emit(I::I32Load(mem_arg(error_state(), 2)));
    if let Some(level) = ctx.c_return {
        ctx.emit(I::BrIf(ctx.ctrl_depth() - level));
        return;
    }
    ctx.emit(I::If(we::BlockType::Empty));
    ctx.emit(I::Return);
    ctx.emit(I::End);
}

/// `SIM_PROF_*_EQ` of the equation `index` with `--profiling=all`.
fn profile_all(ctx: &mut FnCtx, tick: bool, index: i32) -> Result<()> {
    if !c_runtime::profiling().all {
        return Ok(());
    }
    c_runtime::emit_profile_equation(ctx, tick, None, |ctx| {
        ctx.emit(we::Instruction::I32Const(index));
        Ok(())
    })
}

/// `SIM_PROF_*_EQ(modelInfoGetEquation(..., index).profileBlockIndex[, ncall])`
/// with `--profiling=blocks`.
fn profile_block(ctx: &mut FnCtx, tick: bool, ncall: Option<i32>, index: i32) -> Result<()> {
    if !c_runtime::profiling().blocks {
        return Ok(());
    }
    c_runtime::emit_profile_equation(ctx, tick, ncall, |ctx| c_runtime::emit_profile_block(ctx, index))
}

/// `&data->simulationInfo->linearSystemData[system]` in a new local.
fn emit_ls_data(ctx: &mut FnCtx, system: u32) -> u32 {
    use super::c_data::abi::LINEAR_SYSTEM_DATA;
    let local = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(we::Instruction::LocalGet(0));
    ctx.emit(Op::PtrLoad(c_offset!(DATA, simulationInfo) as u32));
    ctx.emit(Op::PtrLoad(c_offset!(SIMULATION_INFO, linearSystemData) as u32));
    ctx.emit(we::Instruction::I32Const(system as i32));
    ctx.emit(Op::PtrIndex(c_size::<LINEAR_SYSTEM_DATA>() as u32));
    ctx.emit(we::Instruction::LocalSet(local));
    local
}

/// `data->simulationInfo->nonlinearSystemData[system].<field>`, a pointer, in
/// a new local.
fn emit_nls_field(ctx: &mut FnCtx, system: u32, field: usize) -> u32 {
    let local = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(we::Instruction::LocalGet(0));
    ctx.emit(Op::PtrLoad(c_offset!(DATA, simulationInfo) as u32));
    ctx.emit(Op::PtrLoad(c_offset!(SIMULATION_INFO, nonlinearSystemData) as u32));
    ctx.emit(Op::PtrLoad(
        system * c_size::<NONLINEAR_SYSTEM_DATA>() as u32 + field as u32,
    ));
    ctx.emit(we::Instruction::LocalSet(local));
    local
}

fn emit_read(ctx: &mut FnCtx, cref: &DAE::ComponentRef) -> Result<()> {
    let w = compile_sim_cref_read(ctx, cref)?.ok_or("Codegen: iteration variable is not a model variable")?;
    coerce(ctx, w, WTy::F64);
    Ok(())
}

/// `cref = from[i]`.
/// A residual of a system: `res[at] = exp`, or of a for-loop whose range is
/// only known at runtime `res[at + k] = exp` in its iteration `k`.
pub(crate) enum Residual {
    At(u32, metamodelica::Ref<DAE::Exp>),
    Loop(
        u32,
        Vec<openmodelica_backend_types::BackendDAE::SimIterator>,
        metamodelica::Ref<DAE::Exp>,
    ),
}

/// The group of an iteration variable that is a whole array of runtime size.
pub(crate) fn dyn_iter_group(ctx: &FnCtx, cref: &DAE::ComponentRef) -> Result<Option<ArrayGroup>> {
    let Ok(key) = sim_cref_key(cref) else { return Ok(None) };
    Ok(ctx
        .sim()?
        .array_groups
        .get(&key)
        .filter(|g| !g.heap && g.dims.iter().any(|d| !d.is_const()))
        .cloned())
}

pub(crate) fn has_dyn_iter(ctx: &FnCtx, crefs: &[metamodelica::Ref<DAE::ComponentRef>]) -> Result<bool> {
    for cref in crefs {
        if dyn_iter_group(ctx, cref)?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Copy the iteration variables `crefs` to (`to_buf`) or from the doubles at
/// local `buf`, one after the other; an array of runtime size is one block.
fn emit_iter_copy(
    ctx: &mut FnCtx,
    crefs: &[metamodelica::Ref<DAE::ComponentRef>],
    buf: u32,
    to_buf: bool,
) -> Result<()> {
    use we::Instruction as I;
    let at = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(buf));
    ctx.emit(I::LocalSet(at));
    for cref in crefs {
        let Some(group) = dyn_iter_group(ctx, cref)? else {
            match to_buf {
                true => {
                    ctx.emit(I::LocalGet(at));
                    emit_read(ctx, cref)?;
                    ctx.emit(I::F64Store(mem_arg(0, 3)));
                }
                false => emit_assign_from(ctx, cref, at, 0)?,
            }
            ctx.emit(I::LocalGet(at));
            ctx.emit(I::I32Const(8));
            ctx.emit(I::I32Add);
            ctx.emit(I::LocalSet(at));
            continue;
        };
        let n = ctx.alloc_temp(WTy::I32);
        ctx.emit_size(&group.total)?;
        ctx.emit(I::LocalSet(n));
        match to_buf {
            true => {
                ctx.emit(I::LocalGet(at));
                ctx.emit_sim_addr(group.base_off)?;
            }
            false => {
                ctx.emit_sim_addr(group.base_off)?;
                ctx.emit(I::LocalGet(at));
            }
        }
        ctx.emit(Op::CSize(0));
        ctx.emit(I::LocalGet(n));
        ctx.emit(Op::PtrIndex(8));
        ctx.emit(runtime_call("memcpy", &[VTy::Ptr; 3], Some(VTy::Ptr)));
        ctx.emit(I::Drop);
        ctx.emit(I::LocalGet(at));
        ctx.emit(I::LocalGet(n));
        ctx.emit(Op::PtrIndex(8));
        ctx.emit(I::LocalSet(at));
    }
    Ok(())
}

/// The number of doubles of the iteration variables `crefs`.
pub(crate) fn emit_iter_count(ctx: &mut FnCtx, crefs: &[metamodelica::Ref<DAE::ComponentRef>]) -> Result<u32> {
    use we::Instruction as I;
    let n = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::I32Const(0));
    for cref in crefs {
        match dyn_iter_group(ctx, cref)? {
            Some(group) => ctx.emit_size(&group.total)?,
            None => ctx.emit(I::I32Const(1)),
        }
        ctx.emit(I::I32Add);
    }
    ctx.emit(I::LocalSet(n));
    Ok(n)
}

fn emit_assign_from(ctx: &mut FnCtx, cref: &DAE::ComponentRef, from: u32, i: usize) -> Result<()> {
    let value = ctx.alloc_temp(WTy::F64);
    ctx.emit(we::Instruction::LocalGet(from));
    ctx.emit(we::Instruction::F64Load(mem_arg(8 * i as u32, 3)));
    ctx.emit(we::Instruction::LocalSet(value));
    let rhs = RhsSource::Temp {
        local: value,
        wty: WTy::F64,
    };
    match compile_sim_cref_assign(ctx, cref, rhs)? {
        true => Ok(()),
        false => Err("Codegen: iteration variable is not a model variable"),
    }
}

/// The equation function of the nonlinear system `index`, number `system` of
/// `nonlinearSystemData`: old values, `solve_nonlinear_system`, the solution.
pub(crate) fn emit_nls_equation(
    ctx: &mut FnCtx,
    index: i32,
    system: u32,
    crefs: &[metamodelica::Ref<DAE::ComponentRef>],
) -> Result<()> {
    use we::Instruction as I;
    ctx.eq = index;
    profile_all(ctx, true, index)?;
    ctx.emit(I::I32Const(index));
    emit_sim_time(ctx)?;
    ctx.emit(runtime_call("omc_nls_solving_message", &[VTy::I32, VTy::F64], None));
    profile_block(ctx, true, None, index)?;
    profile_block(ctx, true, Some(-1), index)?;
    emit_nls_solve(ctx, system, crefs)?;
    ctx.emit(I::I32Const(0));
    ctx.emit(I::I32GtS);
    emit_unlikely_if(ctx, we::BlockType::Empty);
    ctx.emit(I::LocalGet(1));
    ctx.emit(I::I32Const(index));
    emit_sim_time(ctx)?;
    ctx.emit(runtime_call("omc_nls_failed", &[VTy::Ptr, VTy::I32, VTy::F64], None));
    emit_error_check(ctx);
    ctx.emit(I::End);
    emit_nls_solution(ctx, system, crefs)?;
    profile_block(ctx, false, None, index)?;
    profile_all(ctx, false, index)?;
    Ok(())
}

/// The old values of the iteration variables, then `solve_nonlinear_system`,
/// whose result it pushes.
fn emit_nls_solve(ctx: &mut FnCtx, system: u32, crefs: &[metamodelica::Ref<DAE::ComponentRef>]) -> Result<()> {
    use we::Instruction as I;
    let old = emit_nls_field(ctx, system, c_offset!(NONLINEAR_SYSTEM_DATA, nlsxOld));
    if has_dyn_iter(ctx, crefs)? {
        emit_iter_copy(ctx, crefs, old, true)?;
    } else {
        for (i, cref) in crefs.iter().enumerate() {
            ctx.emit(I::LocalGet(old));
            emit_read(ctx, cref)?;
            ctx.emit(I::F64Store(mem_arg(8 * i as u32, 3)));
        }
    }
    ctx.emit(I::LocalGet(0));
    ctx.emit(I::LocalGet(1));
    ctx.emit(I::I32Const(system as i32));
    const SOLVE: &[VTy] = &[VTy::Ptr, VTy::Ptr, VTy::I32];
    ctx.emit(runtime_call("solve_nonlinear_system", SOLVE, Some(VTy::I32)));
    Ok(())
}

/// The iteration variables from `nlsx`.
fn emit_nls_solution(ctx: &mut FnCtx, system: u32, crefs: &[metamodelica::Ref<DAE::ComponentRef>]) -> Result<()> {
    let x = emit_nls_field(ctx, system, c_offset!(NONLINEAR_SYSTEM_DATA, nlsx));
    if has_dyn_iter(ctx, crefs)? {
        emit_iter_copy(ctx, crefs, x, false)?;
    } else {
        for (i, cref) in crefs.iter().enumerate() {
            emit_assign_from(ctx, cref, x, i)?;
        }
    }
    Ok(())
}

const OMC_LOG_DT: i32 = 10;
const OMC_LOG_DT_CONS: i32 = 11;

/// `omc_info_string(stream, text)`, C's `debugString`.
fn emit_info_string(ctx: &mut FnCtx, stream: i32, text: String) {
    ctx.emit(we::Instruction::I32Const(stream));
    ctx.emit(Op::CStr(text.into()));
    ctx.emit(runtime_call("omc_info_string", &[VTy::I32, VTy::Ptr], None));
}

/// C's `equationNonlinearAlternativeTearing`: the casual tearing set, system
/// `system` of equation `index`, when `checks` (its `checkConstraints`) holds;
/// else `strict`, the equation function of the strict set of equation
/// `strict_index`.
pub(crate) fn emit_nls_casual_equation(
    ctx: &mut FnCtx,
    (index, system): (i32, u32),
    (strict_index, strict): (i32, &str),
    checks: &str,
    crefs: &[metamodelica::Ref<DAE::ComponentRef>],
) -> Result<()> {
    use we::Instruction as I;
    let call = |ctx: &mut FnCtx, name: &str| {
        ctx.emit(I::LocalGet(0));
        ctx.emit(I::LocalGet(1));
        ctx.emit(Op::CCall(Arc::new(CFn {
            name: name.to_string().into(),
            params: (&[VTy::Ptr, VTy::Ptr][..]).into(),
            result: Some(VTy::I32),
            agg: None,
        })));
    };
    ctx.eq = index;
    ctx.emit(I::I32Const(index));
    ctx.emit(I::I32Const(strict_index));
    emit_sim_time(ctx)?;
    ctx.emit(runtime_call(
        "omc_nls_casual_message",
        &[VTy::I32, VTy::I32, VTy::F64],
        None,
    ));
    call(ctx, checks);
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Eq);
    ctx.emit(I::If(we::BlockType::Empty));
    emit_nls_solve(ctx, system, crefs)?;
    ctx.emit(I::I32Eqz);
    ctx.emit(I::If(we::BlockType::Empty));
    emit_nls_solution(ctx, system, crefs)?;
    ctx.emit(I::End);
    ctx.emit(I::Else);
    emit_info_string(
        ctx,
        OMC_LOG_DT,
        "Constraints of the casual tearing set are violated! Now the strict tearing set is used.".into(),
    );
    call(ctx, strict);
    ctx.emit(I::Drop);
    ctx.emit(I::End);
    Ok(())
}

/// The check of the dynamic tearing constraint `cond` (`local` or global):
/// `fail` runs when it does not hold, after the message.
pub(crate) fn emit_constraint_check(
    ctx: &mut FnCtx,
    cond: &DAE::Exp,
    local: bool,
    fail: impl FnOnce(&mut FnCtx),
) -> Result<()> {
    use we::Instruction as I;
    let w = compile_exp(ctx, cond)?;
    coerce(ctx, w, WTy::I32);
    ctx.emit(I::I32Eqz);
    ctx.emit(I::If(we::BlockType::Empty));
    let kind = if local { "local" } else { "global" };
    let text = format!(
        "The following {kind} constraint is violated:\n{}",
        super::errors::dumped_exp(cond)?
    );
    emit_info_string(ctx, OMC_LOG_DT_CONS, text);
    fail(ctx);
    ctx.emit(I::End);
    Ok(())
}

/// What `createLocalConstraints` adds to the residual of a casual set when a
/// local constraint does not hold: the messages, then `return 1` (`failed`
/// set, to `_return:`), or the return of a residual without a result.
pub(crate) fn emit_local_constraints(
    ctx: &mut FnCtx,
    cons: &[(metamodelica::Ref<DAE::Exp>, bool)],
    failed: Option<u32>,
) -> Result<()> {
    use we::Instruction as I;
    let level = ctx.c_return.ok_or("Codegen: a local constraint outside a residual")?;
    for (c, _) in cons.iter().filter(|(_, local)| *local) {
        emit_constraint_check(ctx, c, true, |ctx| {
            emit_info_string(
                ctx,
                OMC_LOG_DT,
                "Local constraints of the casual tearing set are violated! Let's fail...".into(),
            );
            if let Some(failed) = failed {
                ctx.emit(I::I32Const(1));
                ctx.emit(I::LocalSet(failed));
            }
            ctx.emit(I::Br(ctx.ctrl_depth() - level));
        })?;
    }
    Ok(())
}

/// `checkConstraints<index>`: 1 when every constraint of the casual set holds,
/// else 0.
pub(crate) fn emit_check_constraints(
    ctx: &mut FnCtx,
    index: i32,
    cons: &[(metamodelica::Ref<DAE::Exp>, bool)],
) -> Result<()> {
    use we::Instruction as I;
    ctx.eq = index;
    let ok = ctx.alloc_temp(VTy::I32);
    ctx.emit(I::I32Const(1));
    ctx.emit(I::LocalSet(ok));
    ctx.emit(I::Block(we::BlockType::Empty));
    let outer = ctx.c_return.replace(ctx.ctrl_depth());
    let level = ctx.ctrl_depth();
    for (c, local) in cons {
        emit_constraint_check(ctx, c, *local, |ctx| {
            ctx.emit(I::I32Const(0));
            ctx.emit(I::LocalSet(ok));
            ctx.emit(I::Br(ctx.ctrl_depth() - level));
        })?;
    }
    ctx.emit(I::End);
    ctx.c_return = outer;
    ctx.emit(I::LocalGet(ok));
    Ok(())
}

/// The locals of `xloc` and `res`: 2 and 3, or in a Jacobian 3 and 4 after
/// `jacobian`.
fn residual_locals(ctx: &FnCtx) -> Result<(u32, u32)> {
    let jacobian = ctx.sim()?.c_context == super::c_data::CContext::Jacobian;
    Ok(if jacobian { (3, 4) } else { (2, 3) })
}

/// The residual function of the system `index`, with `xloc` and `res` in locals
/// 2 and 3, or in a Jacobian 3 and 4 after `jacobian`: the iteration
/// variables, the inner equations that `equations` emits and releases the
/// slots of, and `res[k] = exp` for `residuals`. A nonlinear system first
/// checks that the iteration variables are finite. A long one goes partly
/// into the functions of `split`.
pub(crate) fn emit_residual(
    ctx: &mut FnCtx,
    split: &mut Split,
    index: i32,
    nonlinear: bool,
    crefs: &[metamodelica::Ref<DAE::ComponentRef>],
    equations: impl FnOnce(&mut FnCtx, &mut Split) -> Result<()>,
    residuals: &[Residual],
) -> Result<()> {
    use we::Instruction as I;
    let (xloc, res) = residual_locals(ctx)?;
    ctx.eq = index;
    // `_return:`, where the arrays of the residuals are released.
    ctx.emit(I::Block(we::BlockType::Empty));
    let outer = ctx.c_return.replace(ctx.ctrl_depth());
    profile_all(ctx, true, index)?;
    profile_block(ctx, true, Some(1), index)?;
    if has_dyn_iter(ctx, crefs)? {
        if nonlinear {
            emit_finite_check(ctx, index, crefs, (xloc, res))?;
        }
        emit_iter_copy(ctx, crefs, xloc, false)?;
    } else {
        emit_iteration_inputs(ctx, split, index, nonlinear, crefs)?;
    }
    let inner = ctx.c_slots.len();
    equations(ctx, split)?;
    let inner = inner..ctx.c_slots.len();
    ctx.eq = index;
    emit_residual_stores(ctx, split, residuals, res)?;
    profile_all(ctx, false, index)?;
    ctx.emit(I::End);
    ctx.c_return = outer;
    let slots: Vec<_> = (0..ctx.c_slots.len())
        .filter(|k| !inner.contains(k))
        .map(|k| ctx.c_slots[k].clone())
        .collect();
    super::c_arrays::release_slots(ctx, &slots);
    Ok(())
}

/// The parameters of [`emit_residual_column`]: `data`, `threadData`, `xloc`,
/// `res` and `column`.
pub(crate) const RESIDUAL_COLUMN_PARAMS: usize = 5;

/// `residualFuncColumn` of the system `index`: what [`emit_residual`]
/// calculates from the iteration variable `*column`, each of `groups` behind
/// one test. `equation` emits the inner equation of a number, which assigns that
/// of `inner`.
pub(crate) fn emit_residual_column(
    ctx: &mut FnCtx,
    index: i32,
    groups: &[ColumnGroup],
    crefs: &[metamodelica::Ref<DAE::ComponentRef>],
    inner: &[metamodelica::Ref<DAE::ComponentRef>],
    mut equation: impl FnMut(&mut FnCtx, usize) -> Result<()>,
    residuals: &[Residual],
) -> Result<()> {
    use super::sim_systems::{backup_known_outputs, restore_known_outputs};
    use we::Instruction as I;
    let (xloc, res) = residual_locals(ctx)?;
    ctx.eq = index;
    ctx.emit(I::Block(we::BlockType::Empty));
    let outer = ctx.c_return.replace(ctx.ctrl_depth());
    let bit = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::I32Const(1));
    ctx.emit(I::LocalGet(4));
    ctx.emit(I::I32Load(mem_arg(0, 2)));
    ctx.emit(I::I32Shl);
    ctx.emit(I::LocalSet(bit));
    let begin = |ctx: &mut FnCtx, mask: u32| {
        ctx.emit(I::LocalGet(bit));
        ctx.emit(I::I32Const(mask as i32));
        ctx.emit(I::I32And);
        ctx.emit(I::If(we::BlockType::Empty));
    };
    let mut saved = Vec::new();
    let mut slots = Vec::new();
    for group in groups {
        begin(ctx, group.mask);
        let assigned: Vec<_> = (group.variable.iter().map(|i| crefs[*i].clone()))
            .chain(group.inner.iter().map(|k| inner[*k].clone()))
            .collect();
        let old = backup_known_outputs(ctx, &assigned)?;
        if let Some(i) = group.variable {
            emit_assign_from(ctx, &crefs[i], xloc, i)?;
        }
        for k in &group.inner {
            equation(ctx, *k)?;
        }
        ctx.eq = index;
        let first = ctx.c_slots.len();
        for k in &group.residuals {
            emit_residual_store(ctx, res, None, &residuals[*k])?;
        }
        slots.extend_from_slice(&ctx.c_slots[first..]);
        ctx.emit(I::End);
        if !assigned.is_empty() {
            saved.push((group.mask, assigned, old));
        }
    }
    for (mask, assigned, old) in &saved {
        begin(ctx, *mask);
        restore_known_outputs(ctx, assigned, old)?;
        ctx.emit(I::End);
    }
    ctx.emit(I::End);
    ctx.c_return = outer;
    super::c_arrays::release_slots(ctx, &slots);
    Ok(())
}

/// The entry function of [`emit_residual_column`], with the parameters of
/// `residualFunc`.
pub(crate) fn residual_column_entry(body: String) -> Vec<Op> {
    use we::Instruction as I;
    vec![
        I::LocalGet(0).into(),
        Op::PtrLoad(c_offset!(RESIDUAL_USERDATA, data) as u32),
        I::LocalGet(0).into(),
        Op::PtrLoad(c_offset!(RESIDUAL_USERDATA, threadData) as u32),
        I::LocalGet(1).into(),
        I::LocalGet(2).into(),
        I::LocalGet(3).into(),
        Op::CCall(Arc::new(CFn {
            name: body.into(),
            params: vec![VTy::Ptr; RESIDUAL_COLUMN_PARAMS].into(),
            result: None,
            agg: None,
        })),
        I::End.into(),
    ]
}

/// The body of the residual function of a nonlinear system that is one
/// inverse algorithm, as C's: the known outputs are kept, the algorithm runs
/// (`run`), `res[k % n] += (OLD_k - out_k)^2`, and the known outputs get their
/// values back.
pub(crate) fn emit_inverse_algorithm(
    ctx: &mut FnCtx,
    known: &[metamodelica::Ref<DAE::ComponentRef>],
    n: usize,
    run: impl FnOnce(&mut FnCtx) -> Result<()>,
) -> Result<()> {
    use we::Instruction as I;
    let (_, res) = residual_locals(ctx)?;
    let saved = super::sim_systems::backup_known_outputs(ctx, known)?;
    run(ctx)?;
    for k in 0..n as u32 {
        ctx.emit(I::LocalGet(res));
        ctx.emit(I::F64Const(0.0f64.into()));
        ctx.emit(I::F64Store(mem_arg(8 * k, 3)));
    }
    let diff = ctx.alloc_temp(WTy::F64);
    for (k, (cr, &(old, wty))) in known.iter().zip(&saved).enumerate() {
        let at = 8 * (k % n.max(1)) as u32;
        ctx.emit(I::LocalGet(old));
        coerce(ctx, wty, WTy::F64);
        let w =
            compile_sim_cref_read(ctx, cr)?.ok_or("Codegen: inverse-algorithm output is not a simulation variable")?;
        coerce(ctx, w, WTy::F64);
        ctx.emit(I::F64Sub);
        ctx.emit(I::LocalSet(diff));
        ctx.emit(I::LocalGet(res));
        ctx.emit(I::LocalGet(res));
        ctx.emit(I::F64Load(mem_arg(at, 3)));
        ctx.emit(I::LocalGet(diff));
        ctx.emit(I::LocalGet(diff));
        ctx.emit(I::F64Mul);
        ctx.emit(I::F64Add);
        ctx.emit(I::F64Store(mem_arg(at, 3)));
    }
    super::sim_systems::restore_known_outputs(ctx, known, &saved)
}

/// The iteration variables `crefs` into their variables; for a nonlinear system
/// checked to be finite first.
fn emit_iteration_inputs(
    ctx: &mut FnCtx,
    split: &mut Split,
    index: i32,
    nonlinear: bool,
    crefs: &[metamodelica::Ref<DAE::ComponentRef>],
) -> Result<()> {
    use we::Instruction as I;
    let (xloc, res) = residual_locals(ctx)?;
    let checked = crefs.iter().enumerate().filter(|_| nonlinear);
    let temp = |ctx: &mut FnCtx| ctx.alloc_temp(WTy::F64);
    split.emit(ctx, true, checked, temp, |ctx, &value, (i, cref)| {
        let mut name = String::new();
        if !push_dumped_cref(cref, &mut name) {
            return Err("Codegen: iteration variable name is not lowered for a C model");
        }
        ctx.emit(I::LocalGet(xloc));
        ctx.emit(I::F64Load(mem_arg(8 * i as u32, 3)));
        ctx.emit(I::LocalTee(value));
        ctx.emit(I::LocalGet(value));
        ctx.emit(I::F64Sub);
        ctx.emit(I::F64Const(0.0f64.into()));
        ctx.emit(I::F64Ne);
        emit_unlikely_if(ctx, we::BlockType::Empty);
        ctx.emit(I::LocalGet(1));
        ctx.emit(I::I32Const(index));
        ctx.emit(Op::CStr(name.as_str().into()));
        ctx.emit(I::LocalGet(value));
        ctx.emit(I::LocalGet(res));
        ctx.emit(I::I32Const(crefs.len() as i32));
        emit_sim_time(ctx)?;
        const PARAMS: &[VTy] = &[VTy::Ptr, VTy::I32, VTy::Ptr, VTy::F64, VTy::Ptr, VTy::I32, VTy::F64];
        ctx.emit(runtime_call("omc_nls_iteration_var_not_finite", PARAMS, None));
        ctx.emit_error_check();
        ctx.emit(I::End);
        Ok(())
    })?;
    split.emit(
        ctx,
        true,
        crefs.iter().enumerate(),
        |_| (),
        |ctx, _, (i, cref)| emit_assign_from(ctx, cref, xloc, i),
    )
}

/// `res[k] = exp` for `residuals`.
fn emit_residual_stores(ctx: &mut FnCtx, split: &mut Split, residuals: &[Residual], res: u32) -> Result<()> {
    use we::Instruction as I;
    // With a loop of runtime size the positions after it are only known at
    // runtime: the residuals then fill `res` in order.
    let next = residuals
        .iter()
        .any(|r| matches!(r, Residual::Loop(..)))
        .then(|| ctx.alloc_temp(VTy::Ptr));
    match next {
        None => split.emit(
            ctx,
            true,
            residuals,
            |_| (),
            |ctx, _, r| emit_residual_store(ctx, res, None, r),
        ),
        Some(next) => {
            ctx.emit(I::LocalGet(res));
            ctx.emit(I::LocalSet(next));
            for r in residuals {
                emit_residual_store(ctx, res, Some(next), r)?;
            }
            Ok(())
        }
    }
}

/// `res[at] = exp` of `residual`, or with `next` at the position it holds.
fn emit_residual_store(ctx: &mut FnCtx, res: u32, next: Option<u32>, residual: &Residual) -> Result<()> {
    use we::Instruction as I;
    let store = |ctx: &mut FnCtx, at: u32, exp: &DAE::Exp| -> Result<()> {
        ctx.emit(I::LocalGet(next.unwrap_or(res)));
        let w = compile_exp(ctx, exp)?;
        coerce(ctx, w, WTy::F64);
        match next {
            None => ctx.emit(I::F64Store(mem_arg(8 * at, 3))),
            Some(next) => {
                ctx.emit(I::F64Store(mem_arg(0, 3)));
                ctx.emit(I::LocalGet(next));
                ctx.emit(I::I32Const(8));
                ctx.emit(I::I32Add);
                ctx.emit(I::LocalSet(next));
            }
        }
        Ok(())
    };
    let (at, exp, iter) = match residual {
        Residual::At(at, exp) => (*at, exp, None),
        Residual::Loop(at, iter, exp) => (*at, exp, Some(iter)),
    };
    match exp_sigty(exp)? {
        SigTy::Real | SigTy::Int | SigTy::Bool => {}
        // `copy_real_array_data_mem(exp, res + res_index)`.
        SigTy::Array { elem, .. } if *elem == SigTy::Real && iter.is_none() && next.is_none() => {
            use super::c_arrays::{A, call};
            let arr = super::c_arrays::compile_array(ctx, exp)?;
            ctx.emit(I::LocalGet(arr));
            ctx.emit(I::LocalGet(res));
            ctx.emit(I::I32Const(8 * at as i32));
            ctx.emit(I::I32Add);
            ctx.emit(call("copy_real_array_data_mem", &[A::Arr, A::P], None));
            return Ok(());
        }
        _ => return Err("Codegen: array residual is not lowered for a C model"),
    }
    let iters: Vec<_> = iter.into_iter().flatten().collect();
    match (iters.len(), next) {
        (0, _) => store(ctx, at, exp),
        (1, _) | (_, None) => super::generic_calls::emit_loops(ctx, &iters, &mut |ctx, _| store(ctx, at, exp)),
        // `res[off + (i1 - start1) / step1 + size1 * (...)]`: the first
        // iterator the fastest, not the order of the loops.
        (_, Some(next)) => {
            super::generic_calls::emit_loops(ctx, &iters, &mut |ctx, positions| {
                let k = super::generic_calls::emit_flat_position(ctx, &iters, positions)?;
                ctx.emit(I::LocalGet(next));
                ctx.emit(I::LocalGet(k));
                ctx.emit(Op::PtrIndex(8));
                let w = compile_exp(ctx, exp)?;
                coerce(ctx, w, WTy::F64);
                ctx.emit(I::F64Store(mem_arg(0, 3)));
                Ok(())
            })?;
            ctx.emit(I::LocalGet(next));
            ctx.emit(I::I32Const(1));
            for iter in &iters {
                super::generic_calls::emit_iter_size(ctx, iter)?;
                ctx.emit(I::I32Mul);
            }
            ctx.emit(Op::PtrIndex(8));
            ctx.emit(I::LocalSet(next));
            Ok(())
        }
    }
}

/// Calls of the equation functions `calls` in a residual function:
/// `f(data, threadData)`, or in a Jacobian `f(data, threadData, jacobian,
/// parentJacobian)` with both the `parentJacobian` of the system.
pub(crate) fn emit_equation_calls(ctx: &mut FnCtx, calls: &[String]) -> Result<()> {
    use we::Instruction as I;
    let jacobian = ctx.sim()?.c_context == super::c_data::CContext::Jacobian;
    let params: &[VTy] = if jacobian { &[VTy::Ptr; 4] } else { &[VTy::Ptr; 2] };
    for callee in calls {
        for local in [0, 1, 2, 2].into_iter().take(params.len()) {
            ctx.emit(I::LocalGet(local));
        }
        ctx.emit(Op::CCall(Arc::new(CFn {
            name: callee.clone().into(),
            params: params.into(),
            result: None,
            agg: None,
        })));
        ctx.emit_error_check();
    }
    Ok(())
}

/// C's check that the iteration variables are finite, for a system with
/// arrays of runtime size: each element with the name of its variable.
fn emit_finite_check(
    ctx: &mut FnCtx,
    index: i32,
    crefs: &[metamodelica::Ref<DAE::ComponentRef>],
    (xloc, res): (u32, u32),
) -> Result<()> {
    use we::Instruction as I;
    let total = emit_iter_count(ctx, crefs)?;
    let (at, k, n, value) = (
        ctx.alloc_temp(VTy::Ptr),
        ctx.alloc_temp(WTy::I32),
        ctx.alloc_temp(WTy::I32),
        ctx.alloc_temp(WTy::F64),
    );
    ctx.emit(I::LocalGet(xloc));
    ctx.emit(I::LocalSet(at));
    for cref in crefs {
        let mut name = String::new();
        if !push_dumped_cref(cref, &mut name) {
            return Err("Codegen: iteration variable name is not lowered for a C model");
        }
        match dyn_iter_group(ctx, cref)? {
            Some(group) => ctx.emit_size(&group.total)?,
            None => ctx.emit(I::I32Const(1)),
        }
        ctx.emit(I::LocalSet(n));
        ctx.emit(I::I32Const(0));
        ctx.emit(I::LocalSet(k));
        ctx.emit(I::Block(we::BlockType::Empty));
        ctx.emit(I::Loop(we::BlockType::Empty));
        ctx.emit(I::LocalGet(k));
        ctx.emit(I::LocalGet(n));
        ctx.emit(I::I32GeS);
        ctx.emit(I::BrIf(1));
        ctx.emit(I::LocalGet(at));
        ctx.emit(I::F64Load(mem_arg(0, 3)));
        ctx.emit(I::LocalTee(value));
        ctx.emit(I::LocalGet(value));
        ctx.emit(I::F64Sub);
        ctx.emit(I::F64Const(0.0f64.into()));
        ctx.emit(I::F64Ne);
        emit_unlikely_if(ctx, we::BlockType::Empty);
        ctx.emit(I::LocalGet(1));
        ctx.emit(I::I32Const(index));
        ctx.emit(Op::CStr(name.as_str().into()));
        ctx.emit(I::LocalGet(value));
        ctx.emit(I::LocalGet(res));
        ctx.emit(I::LocalGet(total));
        emit_sim_time(ctx)?;
        const PARAMS: &[VTy] = &[VTy::Ptr, VTy::I32, VTy::Ptr, VTy::F64, VTy::Ptr, VTy::I32, VTy::F64];
        ctx.emit(runtime_call("omc_nls_iteration_var_not_finite", PARAMS, None));
        ctx.emit_error_check();
        ctx.emit(I::End);
        ctx.emit(I::LocalGet(at));
        ctx.emit(I::I32Const(8));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(at));
        ctx.emit(I::LocalGet(k));
        ctx.emit(I::I32Const(1));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(k));
        ctx.emit(I::Br(0));
        ctx.emit(I::End);
        ctx.emit(I::End);
    }
    Ok(())
}

pub(crate) fn emit_nls_iteration_vars(ctx: &mut FnCtx, crefs: &[metamodelica::Ref<DAE::ComponentRef>]) -> Result<()> {
    if has_dyn_iter(ctx, crefs)? {
        return emit_iter_copy(ctx, crefs, 1, true);
    }
    for (i, cref) in crefs.iter().enumerate() {
        ctx.emit(we::Instruction::LocalGet(1));
        emit_read(ctx, cref)?;
        ctx.emit(we::Instruction::F64Store(mem_arg(8 * i as u32, 3)));
    }
    Ok(())
}

/// `residualFunc(userData, xloc, res, iflag)`: a call of
/// `body(userData->data, userData->threadData, xloc, res)`, or for the linear
/// system `jacobian` of a Jacobian of
/// `body(data, threadData, linearSystemData[jacobian].parentJacobian, xloc, res)`.
pub(crate) fn residual_entry(body: String, jacobian: Option<u32>) -> Vec<Op> {
    residual_entry_with(body, jacobian, None)
}

/// [`residual_entry`] of a body with a result, which it returns:
/// `residualFuncConstraints<index>`.
pub(crate) fn residual_entry_with(body: String, jacobian: Option<u32>, result: Option<VTy>) -> Vec<Op> {
    use super::c_data::abi::LINEAR_SYSTEM_DATA;
    use we::Instruction as I;
    let mut ops = vec![
        I::LocalGet(0).into(),
        Op::PtrLoad(c_offset!(RESIDUAL_USERDATA, data) as u32),
        I::LocalGet(0).into(),
        Op::PtrLoad(c_offset!(RESIDUAL_USERDATA, threadData) as u32),
    ];
    if let Some(system) = jacobian {
        ops.extend([
            I::LocalGet(0).into(),
            Op::PtrLoad(c_offset!(RESIDUAL_USERDATA, data) as u32),
            Op::PtrLoad(c_offset!(DATA, simulationInfo) as u32),
            Op::PtrLoad(c_offset!(SIMULATION_INFO, linearSystemData) as u32),
            Op::PtrLoad(
                system * c_size::<LINEAR_SYSTEM_DATA>() as u32 + c_offset!(LINEAR_SYSTEM_DATA, parentJacobian) as u32,
            ),
        ]);
    }
    let params: &[VTy] = if jacobian.is_some() {
        &[VTy::Ptr; 5]
    } else {
        &[VTy::Ptr; 4]
    };
    ops.extend([
        I::LocalGet(1).into(),
        I::LocalGet(2).into(),
        Op::CCall(Arc::new(CFn {
            name: body.into(),
            params: params.into(),
            result,
            agg: None,
        })),
        I::End.into(),
    ]);
    ops
}

/// `setLinearMatrixA`/`setLinearVectorb(data, threadData, linearSystemData)`
/// of a system in a Jacobian: a call of
/// `body(data, threadData, linearSystemData->parentJacobian, linearSystemData)`.
pub(crate) fn parent_jacobian_entry(body: String) -> Vec<Op> {
    use super::c_data::abi::LINEAR_SYSTEM_DATA;
    use we::Instruction as I;
    vec![
        I::LocalGet(0).into(),
        I::LocalGet(1).into(),
        I::LocalGet(2).into(),
        Op::PtrLoad(c_offset!(LINEAR_SYSTEM_DATA, parentJacobian) as u32),
        I::LocalGet(2).into(),
        Op::CCall(Arc::new(CFn {
            name: body.into(),
            params: vec![VTy::Ptr; 4].into(),
            result: None,
            agg: None,
        })),
        I::End.into(),
    ]
}

/// Functions `(data, threadData, aux_x)` that move the iteration variables of a
/// large linear system into `aux_x` and the solution out of it.
pub(crate) struct LsParts {
    pub(crate) start: Vec<String>,
    pub(crate) solution: Vec<String>,
}

/// `aux_x[first + i]` from `vars[i]` of the step before (`crefOld`); of a
/// parameter the parameter.
pub(crate) fn emit_ls_start(
    ctx: &mut FnCtx,
    vars: &[metamodelica::Ref<DAE::ComponentRef>],
    aux: u32,
    first: usize,
) -> Result<()> {
    use we::Instruction as I;
    const NOT_REAL: &str = "Codegen: linear system variable is not a Real variable";
    for (i, cref) in vars.iter().enumerate() {
        let off = {
            let sim = ctx.sim()?;
            let slot = sim.vars.get(&sim_var_key(sim, cref)?).ok_or(NOT_REAL)?;
            if slot.negate != Neg::None {
                return Err(NOT_REAL);
            }
            slot.off
        };
        ctx.emit(I::LocalGet(aux));
        let (_, rel) = ctx.emit_sim_base_old(off)?;
        ctx.emit(I::F64Load(mem_arg(rel, 3)));
        ctx.emit(I::F64Store(mem_arg(8 * (first + i) as u32, 3)));
    }
    Ok(())
}

/// `vars[i]` from the solution `aux_x[first + i]`.
pub(crate) fn emit_ls_solution(
    ctx: &mut FnCtx,
    vars: &[metamodelica::Ref<DAE::ComponentRef>],
    aux: u32,
    first: usize,
) -> Result<()> {
    for (i, cref) in vars.iter().enumerate() {
        emit_assign_from(ctx, cref, aux, first + i)?;
    }
    Ok(())
}

fn call_ls_parts(ctx: &mut FnCtx, parts: &[String], aux: u32) {
    use we::Instruction as I;
    for part in parts {
        ctx.emit(I::LocalGet(0));
        ctx.emit(I::LocalGet(1));
        ctx.emit(I::LocalGet(aux));
        ctx.emit(Op::CCall(Arc::new(CFn {
            name: part.clone().into(),
            params: (&[VTy::Ptr; 3][..]).into(),
            result: None,
            agg: None,
        })));
    }
}

/// The equation function of the linear system `index`, number `system` of
/// `linearSystemData`: `equationLinear`.
pub(crate) fn emit_ls_equation(
    ctx: &mut FnCtx,
    index: i32,
    system: u32,
    vars: &[metamodelica::Ref<DAE::ComponentRef>],
    parts: Option<&LsParts>,
) -> Result<()> {
    use super::c_data::abi::LINEAR_SYSTEM_DATA;
    use we::Instruction as I;
    ctx.eq = index;
    let jacobian = ctx.sim()?.c_context == super::c_data::CContext::Jacobian;
    // a system sized at runtime solves in its buffer `x`, from the values now
    let dynamic = has_dyn_iter(ctx, vars)?;
    profile_all(ctx, true, index)?;
    let aux = ctx.alloc_temp(VTy::Ptr);
    if dynamic {
        let ls = emit_ls_data(ctx, system);
        ctx.emit(I::LocalGet(ls));
        ctx.emit(Op::PtrLoad(c_offset!(LINEAR_SYSTEM_DATA, x) as u32));
    } else {
        ctx.emit(Op::CScratch(8 * vars.len().max(1) as u32));
    }
    ctx.emit(I::LocalSet(aux));
    // `aux_x` starts from the values of the step before; a Jacobian has only
    // the values now.
    for (i, cref) in vars.iter().enumerate().filter(|_| jacobian) {
        ctx.emit(I::LocalGet(aux));
        emit_read(ctx, cref)?;
        ctx.emit(I::F64Store(mem_arg(8 * i as u32, 3)));
    }
    match parts {
        _ if jacobian => {}
        _ if dynamic => emit_iter_copy(ctx, vars, aux, true)?,
        Some(p) => call_ls_parts(ctx, &p.start, aux),
        None => emit_ls_start(ctx, vars, aux, 0)?,
    }
    ctx.emit(I::I32Const(index));
    emit_sim_time(ctx)?;
    ctx.emit(runtime_call("omc_ls_solving_message", &[VTy::I32, VTy::F64], None));
    profile_block(ctx, true, None, index)?;
    if jacobian {
        let ls = emit_ls_data(ctx, system);
        ctx.emit(I::LocalGet(ls));
        ctx.emit(I::LocalGet(2));
        ctx.emit(Op::PtrStore(c_offset!(LINEAR_SYSTEM_DATA, parentJacobian) as u32));
    }
    ctx.emit(I::LocalGet(0));
    ctx.emit(I::LocalGet(1));
    ctx.emit(I::I32Const(system as i32));
    ctx.emit(I::LocalGet(aux));
    const SOLVE: &[VTy] = &[VTy::Ptr, VTy::Ptr, VTy::I32, VTy::Ptr];
    ctx.emit(runtime_call("solve_linear_system", SOLVE, Some(VTy::I32)));
    ctx.emit(I::I32Const(0));
    ctx.emit(I::I32GtS);
    emit_unlikely_if(ctx, we::BlockType::Empty);
    ctx.emit(I::LocalGet(1));
    ctx.emit(I::I32Const(index));
    emit_sim_time(ctx)?;
    ctx.emit(runtime_call("omc_ls_failed", &[VTy::Ptr, VTy::I32, VTy::F64], None));
    emit_error_check(ctx);
    ctx.emit(I::End);
    match parts {
        _ if dynamic => emit_iter_copy(ctx, vars, aux, false)?,
        Some(p) => call_ls_parts(ctx, &p.solution, aux),
        None => emit_ls_solution(ctx, vars, aux, 0)?,
    }
    profile_block(ctx, false, None, index)?;
    profile_all(ctx, false, index)?;
    Ok(())
}

/// C's `equationLinearAlternativeTearing`: [`emit_nls_casual_equation`] of a
/// linear system, from the values the variables have now.
pub(crate) fn emit_ls_casual_equation(
    ctx: &mut FnCtx,
    (index, system): (i32, u32),
    (strict_index, strict): (i32, &str),
    checks: &str,
    vars: &[metamodelica::Ref<DAE::ComponentRef>],
) -> Result<()> {
    use we::Instruction as I;
    let call = |ctx: &mut FnCtx, name: &str| {
        ctx.emit(I::LocalGet(0));
        ctx.emit(I::LocalGet(1));
        ctx.emit(Op::CCall(Arc::new(CFn {
            name: name.to_string().into(),
            params: (&[VTy::Ptr, VTy::Ptr][..]).into(),
            result: Some(VTy::I32),
            agg: None,
        })));
    };
    ctx.eq = index;
    ctx.emit(I::I32Const(index));
    ctx.emit(I::I32Const(strict_index));
    emit_sim_time(ctx)?;
    ctx.emit(runtime_call(
        "omc_ls_casual_message",
        &[VTy::I32, VTy::I32, VTy::F64],
        None,
    ));
    call(ctx, checks);
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Eq);
    ctx.emit(I::If(we::BlockType::Empty));
    let aux = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(Op::CScratch(8 * vars.len().max(1) as u32));
    ctx.emit(I::LocalSet(aux));
    for (i, cref) in vars.iter().enumerate() {
        ctx.emit(I::LocalGet(aux));
        emit_read(ctx, cref)?;
        ctx.emit(I::F64Store(mem_arg(8 * i as u32, 3)));
    }
    ctx.emit(I::LocalGet(0));
    ctx.emit(I::LocalGet(1));
    ctx.emit(I::I32Const(system as i32));
    ctx.emit(I::LocalGet(aux));
    const SOLVE: &[VTy] = &[VTy::Ptr, VTy::Ptr, VTy::I32, VTy::Ptr];
    ctx.emit(runtime_call("solve_linear_system", SOLVE, Some(VTy::I32)));
    ctx.emit(I::I32Eqz);
    ctx.emit(I::If(we::BlockType::Empty));
    emit_ls_solution(ctx, vars, aux, 0)?;
    ctx.emit(I::End);
    ctx.emit(I::Else);
    emit_info_string(
        ctx,
        OMC_LOG_DT,
        "Constraints of the casual tearing set are violated! Now the strict tearing set is used.".into(),
    );
    call(ctx, strict);
    ctx.emit(I::Drop);
    ctx.emit(I::End);
    Ok(())
}

/// The most statements of one kind a generated function gets before they go in
/// parts: a compiler takes time superlinear in the size of one function.
pub(crate) const PER_PART: usize = 1000;

/// The values of `exps` in a stack array that local `vals` points at.
fn emit_values(ctx: &mut FnCtx, vals: u32, exps: &[&metamodelica::Ref<DAE::Exp>]) -> Result<()> {
    use we::Instruction as I;
    for (k, exp) in exps.iter().enumerate() {
        ctx.emit(I::LocalGet(vals));
        let w = compile_exp(ctx, exp)?;
        coerce(ctx, w, WTy::F64);
        ctx.emit(I::F64Store(mem_arg(8 * k as u32, 3)));
    }
    Ok(())
}

/// `for (k = 0; k < n; k++) body`, with `k` in the local `body` gets.
pub(crate) fn emit_count_loop(ctx: &mut FnCtx, n: usize, body: impl FnOnce(&mut FnCtx, u32)) {
    use we::Instruction as I;
    let k = ctx.alloc_temp(VTy::I32);
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(k));
    ctx.emit(I::Block(we::BlockType::Empty));
    ctx.emit(I::Loop(we::BlockType::Empty));
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::I32Const(n as i32));
    ctx.emit(I::I32GeS);
    ctx.emit(I::BrIf(1));
    body(ctx, k);
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(k));
    ctx.emit(I::Br(0));
    ctx.emit(I::End);
    ctx.emit(I::End);
}

/// Push element `k` (a local) of the `int` table `table`.
pub(crate) fn emit_int_at(ctx: &mut FnCtx, table: &[i32], k: u32) {
    ctx.emit(Op::CInts(table.into()));
    ctx.emit(we::Instruction::LocalGet(k));
    ctx.emit(Op::PtrIndex(4));
    ctx.emit(we::Instruction::I32Load(mem_arg(0, 2)));
}

/// `setLinearMatrixA`: `linearSystemData->setAElement(row, col, exp, n, ...)`
/// for each `(row, col, exp)`, with `linearSystemData` in local `lsd`; the
/// first is element `first`. The values first, then the calls in a loop over
/// constant tables: one indirect call costs a compiler a dozen blocks.
pub(crate) fn emit_ls_matrix(
    ctx: &mut FnCtx,
    index: i32,
    lsd: u32,
    entries: &[(i32, i32, metamodelica::Ref<DAE::Exp>)],
    first: usize,
) -> Result<()> {
    use super::c_data::abi::LINEAR_SYSTEM_DATA;
    use we::Instruction as I;
    ctx.eq = index;
    in_return_block(ctx, |ctx| {
        let vals = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(Op::CScratch(8 * entries.len().clamp(1, PER_PART) as u32));
        ctx.emit(I::LocalSet(vals));
        for (part, chunk) in entries.chunks(PER_PART).enumerate() {
            emit_values(ctx, vals, &chunk.iter().map(|e| &e.2).collect::<Vec<_>>())?;
            let rows: Vec<i32> = chunk.iter().map(|e| e.0).collect();
            let cols: Vec<i32> = chunk.iter().map(|e| e.1).collect();
            let at = first + part * PER_PART;
            emit_count_loop(ctx, chunk.len(), |ctx, k| {
                emit_int_at(ctx, &rows, k);
                emit_int_at(ctx, &cols, k);
                ctx.emit(I::LocalGet(vals));
                ctx.emit(I::LocalGet(k));
                ctx.emit(Op::PtrIndex(8));
                ctx.emit(I::F64Load(mem_arg(0, 3)));
                ctx.emit(I::LocalGet(k));
                ctx.emit(I::I32Const(at as i32));
                ctx.emit(I::I32Add);
                ctx.emit(I::LocalGet(lsd));
                ctx.emit(I::LocalGet(1));
                ctx.emit(I::LocalGet(lsd));
                ctx.emit(Op::PtrLoad(c_offset!(LINEAR_SYSTEM_DATA, setAElement) as u32));
                const PARAMS: &[VTy] = &[VTy::I32, VTy::I32, VTy::F64, VTy::I32, VTy::Ptr, VTy::Ptr];
                ctx.emit(Op::CCallPtr(Arc::new(CFn::runtime("setAElement", PARAMS, None))));
            });
        }
        Ok(())
    })
}

/// `setLinearVectorb`: `linearSystemData->setBElement(n, exp, ...)`, from
/// `n = first`, as [`emit_ls_matrix`].
pub(crate) fn emit_ls_vector(
    ctx: &mut FnCtx,
    index: i32,
    lsd: u32,
    exps: &[metamodelica::Ref<DAE::Exp>],
    first: usize,
) -> Result<()> {
    use super::c_data::abi::LINEAR_SYSTEM_DATA;
    use we::Instruction as I;
    ctx.eq = index;
    in_return_block(ctx, |ctx| {
        let vals = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(Op::CScratch(8 * exps.len().clamp(1, PER_PART) as u32));
        ctx.emit(I::LocalSet(vals));
        for (part, chunk) in exps.chunks(PER_PART).enumerate() {
            emit_values(ctx, vals, &chunk.iter().collect::<Vec<_>>())?;
            let at = first + part * PER_PART;
            emit_count_loop(ctx, chunk.len(), |ctx, k| {
                ctx.emit(I::LocalGet(k));
                ctx.emit(I::I32Const(at as i32));
                ctx.emit(I::I32Add);
                ctx.emit(I::LocalGet(vals));
                ctx.emit(I::LocalGet(k));
                ctx.emit(Op::PtrIndex(8));
                ctx.emit(I::F64Load(mem_arg(0, 3)));
                ctx.emit(I::LocalGet(lsd));
                ctx.emit(I::LocalGet(1));
                ctx.emit(I::LocalGet(lsd));
                ctx.emit(Op::PtrLoad(c_offset!(LINEAR_SYSTEM_DATA, setBElement) as u32));
                const PARAMS: &[VTy] = &[VTy::I32, VTy::F64, VTy::Ptr, VTy::Ptr];
                ctx.emit(Op::CCallPtr(Arc::new(CFn::runtime("setBElement", PARAMS, None))));
            });
        }
        Ok(())
    })
}

/// Call `parts(data, threadData, linearSystemData)` in order, until one raises.
pub(crate) fn emit_ls_parts(ctx: &mut FnCtx, parts: &[String]) {
    use we::Instruction as I;
    for part in parts {
        for p in 0..3 {
            ctx.emit(I::LocalGet(p));
        }
        ctx.emit(Op::CCall(Arc::new(CFn {
            name: part.clone().into(),
            params: (&[VTy::Ptr; 3][..]).into(),
            result: None,
            agg: None,
        })));
        emit_error_check(ctx);
    }
}

/// `body` before C's `_return:`, where the arrays that it made are released.
fn in_return_block(ctx: &mut FnCtx, body: impl FnOnce(&mut FnCtx) -> Result<()>) -> Result<()> {
    let first = ctx.c_slots.len();
    ctx.emit(we::Instruction::Block(we::BlockType::Empty));
    let outer = ctx.c_return.replace(ctx.ctrl_depth());
    body(ctx)?;
    ctx.emit(we::Instruction::End);
    ctx.c_return = outer;
    let slots = ctx.c_slots[first..].to_vec();
    super::c_arrays::release_slots(ctx, &slots);
    Ok(())
}

/// `functionOutput`: `data->simulationInfo->outputVars[i] = cref` for the Real
/// outputs.
pub(crate) fn emit_outputs(ctx: &mut FnCtx, crefs: &[metamodelica::Ref<DAE::ComponentRef>]) -> Result<()> {
    use we::Instruction as I;
    let outputs = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(0));
    ctx.emit(Op::PtrLoad(c_offset!(DATA, simulationInfo) as u32));
    ctx.emit(Op::PtrLoad(c_offset!(SIMULATION_INFO, outputVars) as u32));
    ctx.emit(I::LocalSet(outputs));
    for (i, cref) in crefs.iter().enumerate() {
        ctx.emit(I::LocalGet(outputs));
        emit_read(ctx, cref)?;
        ctx.emit(I::F64Store(mem_arg(8 * i as u32, 3)));
    }
    Ok(())
}
