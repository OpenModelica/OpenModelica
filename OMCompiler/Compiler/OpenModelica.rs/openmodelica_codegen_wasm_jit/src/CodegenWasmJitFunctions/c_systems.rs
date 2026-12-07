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
    ctx.emit(I::I32Const(index));
    emit_sim_time(ctx)?;
    ctx.emit(runtime_call("omc_nls_solving_message", &[VTy::I32, VTy::F64], None));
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
    Ok(())
}

/// The residual function of the nonlinear system `index`, with `xloc` and `res`
/// in locals 2 and 3: the iteration variables, the calls of the inner equation
/// functions `calls`, and `res[k] = exp` for `residuals`.
pub(crate) fn emit_nls_residual(
    ctx: &mut FnCtx,
    index: i32,
    crefs: &[metamodelica::Ref<DAE::ComponentRef>],
    calls: &[String],
    residuals: &[(u32, metamodelica::Ref<DAE::Exp>)],
) -> Result<()> {
    use we::Instruction as I;
    ctx.eq = index;
    let value = ctx.alloc_temp(WTy::F64);
    for (i, cref) in crefs.iter().enumerate() {
        let mut name = String::new();
        if !push_dumped_cref(cref, false, &mut name) {
            return Err("CodegenWasmJit: iteration variable name is not lowered for a C model");
        }
        ctx.emit(I::LocalGet(2));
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
        ctx.emit(I::LocalGet(3));
        ctx.emit(I::I32Const(crefs.len() as i32));
        emit_sim_time(ctx)?;
        const PARAMS: &[VTy] = &[VTy::Ptr, VTy::I32, VTy::Ptr, VTy::F64, VTy::Ptr, VTy::I32, VTy::F64];
        ctx.emit(runtime_call("omc_nls_iteration_var_not_finite", PARAMS, None));
        emit_error_check(ctx);
        ctx.emit(I::End);
    }
    for (i, cref) in crefs.iter().enumerate() {
        emit_assign_from(ctx, cref, 2, i)?;
    }
    for callee in calls {
        ctx.emit(I::LocalGet(0));
        ctx.emit(I::LocalGet(1));
        ctx.emit(Op::CCall(Arc::new(CFn {
            name: callee.clone().into(),
            params: (&[VTy::Ptr, VTy::Ptr][..]).into(),
            result: None,
        })));
        emit_error_check(ctx);
    }
    for (res_index, exp) in residuals {
        if !matches!(exp_sigty(exp)?, SigTy::Real | SigTy::Int | SigTy::Bool) {
            return Err("CodegenWasmJit: array residual is not lowered for a C model");
        }
        ctx.emit(I::LocalGet(3));
        let w = compile_exp(ctx, exp)?;
        coerce(ctx, w, WTy::F64);
        ctx.emit(I::F64Store(mem_arg(8 * *res_index, 3)));
    }
    ctx.emit(I::LocalGet(1));
    ctx.emit(I::I32Const(index));
    ctx.emit(I::I32Store(mem_arg(
        offset_of!(threadData_t, lastEquationSolved) as u32,
        2,
    )));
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
/// `body(userData->data, userData->threadData, xloc, res)`.
pub(crate) fn nls_residual_entry(body: String) -> Vec<Op> {
    use we::Instruction as I;
    vec![
        I::LocalGet(0).into(),
        Op::PtrLoad(offset_of!(RESIDUAL_USERDATA, data) as u32),
        I::LocalGet(0).into(),
        Op::PtrLoad(offset_of!(RESIDUAL_USERDATA, threadData) as u32),
        I::LocalGet(1).into(),
        I::LocalGet(2).into(),
        Op::CCall(Arc::new(CFn {
            name: body.into(),
            params: (&[VTy::Ptr; 4][..]).into(),
            result: None,
        })),
        I::End.into(),
    ]
}
