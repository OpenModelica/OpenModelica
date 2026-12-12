//! The functions of an equation system of a C model, as the C templates emit
//! them: `equationNonlinear`, `generateNonLinearResidualFunction` and
//! `getIterationVars`.

use super::c_data::abi::{DATA, NONLINEAR_SYSTEM_DATA, RESIDUAL_USERDATA, SIMULATION_INFO, threadData_t};
use super::c_data::error_state;
use super::*;
use crate::CodegenWasmJitFunctions::c_layout::{c_offset, c_size};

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
            let mut c = FnCtx::new_native_params(sim, ctx.by_name, &mut *ctx.literals, ctx.n_params);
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

/// `threadData->lastEquationSolved = index`.
fn emit_last_equation(ctx: &mut FnCtx, index: i32) {
    use we::Instruction as I;
    ctx.emit(I::LocalGet(1));
    ctx.emit(I::I32Const(index));
    ctx.emit(I::I32Store(mem_arg(
        c_offset!(threadData_t, lastEquationSolved) as u32,
        2,
    )));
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
    let w = compile_sim_cref_read(ctx, cref)?.ok_or("CodegenWasmJit: iteration variable is not a model variable")?;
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
        openmodelica_backend_types::BackendDAE::SimIterator,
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

fn has_dyn_iter(ctx: &FnCtx, crefs: &[metamodelica::Ref<DAE::ComponentRef>]) -> Result<bool> {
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
        false => Err("CodegenWasmJit: iteration variable is not a model variable"),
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
    ctx.emit(I::I32Const(0));
    ctx.emit(I::I32GtS);
    emit_unlikely_if(ctx, we::BlockType::Empty);
    ctx.emit(I::LocalGet(1));
    ctx.emit(I::I32Const(index));
    emit_sim_time(ctx)?;
    ctx.emit(runtime_call("omc_nls_failed", &[VTy::Ptr, VTy::I32, VTy::F64], None));
    emit_error_check(ctx);
    ctx.emit(I::End);
    let x = emit_nls_field(ctx, system, c_offset!(NONLINEAR_SYSTEM_DATA, nlsx));
    if has_dyn_iter(ctx, crefs)? {
        emit_iter_copy(ctx, crefs, x, false)?;
    } else {
        for (i, cref) in crefs.iter().enumerate() {
            emit_assign_from(ctx, cref, x, i)?;
        }
    }
    profile_block(ctx, false, None, index)?;
    profile_all(ctx, false, index)?;
    emit_last_equation(ctx, index);
    Ok(())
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
    let jacobian = ctx.sim()?.c_context == super::c_data::CContext::Jacobian;
    let (xloc, res) = if jacobian { (3, 4) } else { (2, 3) };
    ctx.eq = index;
    // `_return:`, where the arrays of the residuals are released.
    ctx.emit(I::Block(we::BlockType::Empty));
    let outer = ctx.c_return.replace(ctx.ctrl_depth());
    profile_all(ctx, true, index)?;
    profile_block(ctx, true, Some(1), index)?;
    let dyn_iter = has_dyn_iter(ctx, crefs)?;
    if nonlinear && dyn_iter {
        emit_finite_check(ctx, index, crefs, (xloc, res))?;
    }
    let checked = crefs.iter().enumerate().filter(|_| nonlinear && !dyn_iter);
    let temp = |ctx: &mut FnCtx| ctx.alloc_temp(WTy::F64);
    split.emit(ctx, true, checked, temp, |ctx, &value, (i, cref)| {
        let mut name = String::new();
        if !push_dumped_cref(cref, &mut name) {
            return Err("CodegenWasmJit: iteration variable name is not lowered for a C model");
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
    if dyn_iter {
        emit_iter_copy(ctx, crefs, xloc, false)?;
    } else {
        split.emit(
            ctx,
            true,
            crefs.iter().enumerate(),
            |_| (),
            |ctx, _, (i, cref)| emit_assign_from(ctx, cref, xloc, i),
        )?;
    }
    let inner = ctx.c_slots.len();
    equations(ctx, split)?;
    let inner = inner..ctx.c_slots.len();
    ctx.eq = index;
    // With a loop of runtime size the positions after it are only known at
    // runtime: the residuals then fill `res` in order.
    let next = residuals
        .iter()
        .any(|r| matches!(r, Residual::Loop(..)))
        .then(|| ctx.alloc_temp(VTy::Ptr));
    if let Some(next) = next {
        ctx.emit(I::LocalGet(res));
        ctx.emit(I::LocalSet(next));
    }
    match next {
        None => split.emit(
            ctx,
            true,
            residuals,
            |_| (),
            |ctx, _, r| emit_residual_store(ctx, res, None, r),
        )?,
        Some(_) => {
            for r in residuals {
                emit_residual_store(ctx, res, next, r)?;
            }
        }
    }
    profile_all(ctx, false, index)?;
    if nonlinear {
        emit_last_equation(ctx, index);
    }
    ctx.emit(I::End);
    ctx.c_return = outer;
    let slots: Vec<_> = (0..ctx.c_slots.len())
        .filter(|k| !inner.contains(k))
        .map(|k| ctx.c_slots[k].clone())
        .collect();
    super::c_arrays::release_slots(ctx, &slots);
    Ok(())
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
        _ => return Err("CodegenWasmJit: array residual is not lowered for a C model"),
    }
    match iter {
        None => store(ctx, at, exp),
        Some(iter) => super::generic_calls::emit_loops(ctx, &[iter], &mut |ctx, _| store(ctx, at, exp)),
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

/// `getIterationVars`: `array[i] = cref`, with `array` in local 1.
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
            return Err("CodegenWasmJit: iteration variable name is not lowered for a C model");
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
            result: None,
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

/// The equation function of the linear system `index`, number `system` of
/// `linearSystemData`: `equationLinear`.
pub(crate) fn emit_ls_equation(
    ctx: &mut FnCtx,
    index: i32,
    system: u32,
    vars: &[metamodelica::Ref<DAE::ComponentRef>],
) -> Result<()> {
    use super::c_data::abi::LINEAR_SYSTEM_DATA;
    use we::Instruction as I;
    const NOT_REAL: &str = "CodegenWasmJit: linear system variable is not a Real variable";
    ctx.eq = index;
    let jacobian = ctx.sim()?.c_context == super::c_data::CContext::Jacobian;
    profile_all(ctx, true, index)?;
    let aux = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(Op::CScratch(8 * vars.len().max(1) as u32));
    ctx.emit(I::LocalSet(aux));
    // `aux_x` starts from the values of the step before; a Jacobian has only
    // the values now.
    for (i, cref) in vars.iter().enumerate().filter(|_| jacobian) {
        ctx.emit(I::LocalGet(aux));
        emit_read(ctx, cref)?;
        ctx.emit(I::F64Store(mem_arg(8 * i as u32, 3)));
    }
    for (i, cref) in vars.iter().enumerate().filter(|_| !jacobian) {
        let off = {
            let sim = ctx.sim()?;
            let slot = sim.vars.get(&sim_var_key(sim, cref)?).ok_or(NOT_REAL)?;
            if slot.negate != Neg::None {
                return Err(NOT_REAL);
            }
            slot.off
        };
        // `crefOld`: the value of the step before; of a parameter the parameter.
        ctx.emit(I::LocalGet(aux));
        let (_, rel) = ctx.emit_sim_base_old(off)?;
        ctx.emit(I::F64Load(mem_arg(rel, 3)));
        ctx.emit(I::F64Store(mem_arg(8 * i as u32, 3)));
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
    for (i, cref) in vars.iter().enumerate() {
        emit_assign_from(ctx, cref, aux, i)?;
    }
    profile_block(ctx, false, None, index)?;
    profile_all(ctx, false, index)?;
    emit_last_equation(ctx, index);
    Ok(())
}

/// `setLinearMatrixA`: `linearSystemData->setAElement(row, col, exp, n, ...)`
/// for each `(row, col, exp)`, with `linearSystemData` in local `lsd`.
pub(crate) fn emit_ls_matrix(
    ctx: &mut FnCtx,
    index: i32,
    lsd: u32,
    entries: &[(i32, i32, metamodelica::Ref<DAE::Exp>)],
) -> Result<()> {
    use super::c_data::abi::LINEAR_SYSTEM_DATA;
    use we::Instruction as I;
    ctx.eq = index;
    in_return_block(ctx, |ctx| {
        for (n, (row, col, exp)) in entries.iter().enumerate() {
            ctx.emit(I::I32Const(*row));
            ctx.emit(I::I32Const(*col));
            let w = compile_exp(ctx, exp)?;
            coerce(ctx, w, WTy::F64);
            ctx.emit(I::I32Const(n as i32));
            ctx.emit(I::LocalGet(lsd));
            ctx.emit(I::LocalGet(1));
            ctx.emit(I::LocalGet(lsd));
            ctx.emit(Op::PtrLoad(c_offset!(LINEAR_SYSTEM_DATA, setAElement) as u32));
            const PARAMS: &[VTy] = &[VTy::I32, VTy::I32, VTy::F64, VTy::I32, VTy::Ptr, VTy::Ptr];
            ctx.emit(Op::CCallPtr(Arc::new(CFn::runtime("setAElement", PARAMS, None))));
        }
        Ok(())
    })
}

/// `setLinearVectorb`: `linearSystemData->setBElement(n, exp, ...)`.
pub(crate) fn emit_ls_vector(
    ctx: &mut FnCtx,
    index: i32,
    lsd: u32,
    exps: &[metamodelica::Ref<DAE::Exp>],
) -> Result<()> {
    use super::c_data::abi::LINEAR_SYSTEM_DATA;
    use we::Instruction as I;
    ctx.eq = index;
    in_return_block(ctx, |ctx| {
        for (n, exp) in exps.iter().enumerate() {
            ctx.emit(I::I32Const(n as i32));
            let w = compile_exp(ctx, exp)?;
            coerce(ctx, w, WTy::F64);
            ctx.emit(I::LocalGet(lsd));
            ctx.emit(I::LocalGet(1));
            ctx.emit(I::LocalGet(lsd));
            ctx.emit(Op::PtrLoad(c_offset!(LINEAR_SYSTEM_DATA, setBElement) as u32));
            const PARAMS: &[VTy] = &[VTy::I32, VTy::F64, VTy::Ptr, VTy::Ptr];
            ctx.emit(Op::CCallPtr(Arc::new(CFn::runtime("setBElement", PARAMS, None))));
        }
        Ok(())
    })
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
