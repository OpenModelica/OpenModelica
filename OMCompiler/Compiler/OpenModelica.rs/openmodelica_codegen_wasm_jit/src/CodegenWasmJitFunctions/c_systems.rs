//! The functions of an equation system of a C model, as the C templates emit
//! them: `equationNonlinear`, `generateNonLinearResidualFunction` and
//! `getIterationVars`.

use core::mem::{offset_of, size_of};

use super::c_data::ERROR_STATE;
use super::c_data::abi::{DATA, NONLINEAR_SYSTEM_DATA, RESIDUAL_USERDATA, SIMULATION_INFO, threadData_t};
use super::*;

fn runtime_call(name: &'static str, params: &'static [VTy], result: Option<VTy>) -> Op {
    Op::CCall(Arc::new(CFn::runtime(name, params, result)))
}

fn emit_error_check(ctx: &mut FnCtx) {
    use we::Instruction as I;
    ctx.emit(I::LocalGet(1));
    ctx.emit(I::I32Load(mem_arg(ERROR_STATE, 2)));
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
        offset_of!(threadData_t, lastEquationSolved) as u32,
        2,
    )));
}

/// `&data->simulationInfo->linearSystemData[system]` in a new local.
fn emit_ls_data(ctx: &mut FnCtx, system: u32) -> u32 {
    use super::c_data::abi::LINEAR_SYSTEM_DATA;
    let local = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(we::Instruction::LocalGet(0));
    ctx.emit(Op::PtrLoad(offset_of!(DATA, simulationInfo) as u32));
    ctx.emit(Op::PtrLoad(offset_of!(SIMULATION_INFO, linearSystemData) as u32));
    ctx.emit(we::Instruction::I32Const(system as i32));
    ctx.emit(Op::PtrIndex(size_of::<LINEAR_SYSTEM_DATA>() as u32));
    ctx.emit(we::Instruction::LocalSet(local));
    local
}

/// `data->simulationInfo->nonlinearSystemData[system].<field>`, a pointer, in
/// a new local.
fn emit_nls_field(ctx: &mut FnCtx, system: u32, field: usize) -> u32 {
    let local = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(we::Instruction::LocalGet(0));
    ctx.emit(Op::PtrLoad(offset_of!(DATA, simulationInfo) as u32));
    ctx.emit(Op::PtrLoad(offset_of!(SIMULATION_INFO, nonlinearSystemData) as u32));
    ctx.emit(Op::PtrLoad(
        system * size_of::<NONLINEAR_SYSTEM_DATA>() as u32 + field as u32,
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
    let old = emit_nls_field(ctx, system, offset_of!(NONLINEAR_SYSTEM_DATA, nlsxOld));
    for (i, cref) in crefs.iter().enumerate() {
        ctx.emit(I::LocalGet(old));
        emit_read(ctx, cref)?;
        ctx.emit(I::F64Store(mem_arg(8 * i as u32, 3)));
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
    let x = emit_nls_field(ctx, system, offset_of!(NONLINEAR_SYSTEM_DATA, nlsx));
    for (i, cref) in crefs.iter().enumerate() {
        emit_assign_from(ctx, cref, x, i)?;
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
/// checks that the iteration variables are finite.
pub(crate) fn emit_residual(
    ctx: &mut FnCtx,
    index: i32,
    nonlinear: bool,
    crefs: &[metamodelica::Ref<DAE::ComponentRef>],
    equations: impl FnOnce(&mut FnCtx) -> Result<()>,
    residuals: &[(u32, metamodelica::Ref<DAE::Exp>)],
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
    let value = ctx.alloc_temp(WTy::F64);
    for (i, cref) in crefs.iter().enumerate().filter(|_| nonlinear) {
        let mut name = String::new();
        if !push_dumped_cref(cref, false, &mut name) {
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
    }
    for (i, cref) in crefs.iter().enumerate() {
        emit_assign_from(ctx, cref, xloc, i)?;
    }
    let inner = ctx.c_slots.len();
    equations(ctx)?;
    let inner = inner..ctx.c_slots.len();
    ctx.eq = index;
    for (res_index, exp) in residuals {
        if !matches!(exp_sigty(exp)?, SigTy::Real | SigTy::Int | SigTy::Bool) {
            return Err("CodegenWasmJit: array residual is not lowered for a C model");
        }
        ctx.emit(I::LocalGet(res));
        let w = compile_exp(ctx, exp)?;
        coerce(ctx, w, WTy::F64);
        ctx.emit(I::F64Store(mem_arg(8 * *res_index, 3)));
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
pub(crate) fn emit_nls_iteration_vars(ctx: &mut FnCtx, crefs: &[metamodelica::Ref<DAE::ComponentRef>]) -> Result<()> {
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
        Op::PtrLoad(offset_of!(RESIDUAL_USERDATA, data) as u32),
        I::LocalGet(0).into(),
        Op::PtrLoad(offset_of!(RESIDUAL_USERDATA, threadData) as u32),
    ];
    if let Some(system) = jacobian {
        ops.extend([
            I::LocalGet(0).into(),
            Op::PtrLoad(offset_of!(RESIDUAL_USERDATA, data) as u32),
            Op::PtrLoad(offset_of!(DATA, simulationInfo) as u32),
            Op::PtrLoad(offset_of!(SIMULATION_INFO, linearSystemData) as u32),
            Op::PtrLoad(
                system * size_of::<LINEAR_SYSTEM_DATA>() as u32 + offset_of!(LINEAR_SYSTEM_DATA, parentJacobian) as u32,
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
        let c = ctx.sim()?.c_data.clone().ok_or(NOT_REAL)?;
        let (region, rel) = c.resolve(plain_off(off)?)?;
        // `crefOld` of a parameter is the parameter.
        let old = match region {
            super::c_data::CRegion::RealVars => super::c_data::CRegion::RealVarsOld,
            super::c_data::CRegion::RealParameter => region,
            _ => {
                note_decline(|| format!("linear system variable in region {region:?}"));
                return Err(NOT_REAL);
            }
        };
        ctx.emit(I::LocalGet(aux));
        ctx.emit_c_base(old)?;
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
        ctx.emit(Op::PtrStore(offset_of!(LINEAR_SYSTEM_DATA, parentJacobian) as u32));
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
/// for each `(row, col, exp)`, with `linearSystemData` in local 2.
pub(crate) fn emit_ls_matrix(
    ctx: &mut FnCtx,
    index: i32,
    entries: &[(i32, i32, metamodelica::Ref<DAE::Exp>)],
) -> Result<()> {
    use super::c_data::abi::LINEAR_SYSTEM_DATA;
    use we::Instruction as I;
    ctx.eq = index;
    for (n, (row, col, exp)) in entries.iter().enumerate() {
        ctx.emit(I::I32Const(*row));
        ctx.emit(I::I32Const(*col));
        let w = compile_exp(ctx, exp)?;
        coerce(ctx, w, WTy::F64);
        ctx.emit(I::I32Const(n as i32));
        ctx.emit(I::LocalGet(2));
        ctx.emit(I::LocalGet(1));
        ctx.emit(I::LocalGet(2));
        ctx.emit(Op::PtrLoad(offset_of!(LINEAR_SYSTEM_DATA, setAElement) as u32));
        const PARAMS: &[VTy] = &[VTy::I32, VTy::I32, VTy::F64, VTy::I32, VTy::Ptr, VTy::Ptr];
        ctx.emit(Op::CCallPtr(Arc::new(CFn::runtime("setAElement", PARAMS, None))));
    }
    Ok(())
}

/// `setLinearVectorb`: `linearSystemData->setBElement(n, exp, ...)`.
pub(crate) fn emit_ls_vector(ctx: &mut FnCtx, index: i32, exps: &[metamodelica::Ref<DAE::Exp>]) -> Result<()> {
    use super::c_data::abi::LINEAR_SYSTEM_DATA;
    use we::Instruction as I;
    ctx.eq = index;
    for (n, exp) in exps.iter().enumerate() {
        ctx.emit(I::I32Const(n as i32));
        let w = compile_exp(ctx, exp)?;
        coerce(ctx, w, WTy::F64);
        ctx.emit(I::LocalGet(2));
        ctx.emit(I::LocalGet(1));
        ctx.emit(I::LocalGet(2));
        ctx.emit(Op::PtrLoad(offset_of!(LINEAR_SYSTEM_DATA, setBElement) as u32));
        const PARAMS: &[VTy] = &[VTy::I32, VTy::F64, VTy::Ptr, VTy::Ptr];
        ctx.emit(Op::CCallPtr(Arc::new(CFn::runtime("setBElement", PARAMS, None))));
    }
    Ok(())
}

/// `functionOutput`: `data->simulationInfo->outputVars[i] = cref` for the Real
/// outputs.
pub(crate) fn emit_outputs(ctx: &mut FnCtx, crefs: &[metamodelica::Ref<DAE::ComponentRef>]) -> Result<()> {
    use we::Instruction as I;
    let outputs = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(0));
    ctx.emit(Op::PtrLoad(offset_of!(DATA, simulationInfo) as u32));
    ctx.emit(Op::PtrLoad(offset_of!(SIMULATION_INFO, outputVars) as u32));
    ctx.emit(I::LocalSet(outputs));
    for (i, cref) in crefs.iter().enumerate() {
        ctx.emit(I::LocalGet(outputs));
        emit_read(ctx, cref)?;
        ctx.emit(I::F64Store(mem_arg(8 * i as u32, 3)));
    }
    Ok(())
}
