//! What the lowering emits for a C model where a wasm model calls its own
//! runtime: the calls and macros of the C simulation runtime.

use super::c_data::{
    CRegion, DISCRETE_CALL, ERROR_STATE, INITIAL, NEED_TO_RETHROW, NO_THROW_ASSERTS, NO_THROW_DIV_ZERO,
    SOLVE_CONTINUOUS,
};
use super::*;

const ZC_PARAMS: &[VTy] = &[VTy::F64, VTy::F64, VTy::F64, VTy::F64, VTy::I32];

fn div_sim_slow() -> Op {
    const PARAMS: &[VTy] = &[
        VTy::Ptr,
        VTy::F64,
        VTy::F64,
        VTy::Ptr,
        VTy::Ptr,
        VTy::I32,
        VTy::F64,
        VTy::I32,
    ];
    Op::CCall(Arc::new(CFn::runtime("__OMC_DIV_SIM_SLOW", PARAMS, Some(VTy::F64))))
}

/// `DIVISION_SIM` (util/division.h), with `a` and `b` on the stack.
pub(super) fn emit_div_sim(ctx: &mut FnCtx, e2: &DAE::Exp) -> Result<WTy> {
    use we::Instruction as I;
    let (ta, tb, res) = (
        ctx.alloc_temp(WTy::F64),
        ctx.alloc_temp(WTy::F64),
        ctx.alloc_temp(WTy::F64),
    );
    ctx.emit(I::LocalSet(tb));
    ctx.emit(I::LocalSet(ta));
    ctx.emit(I::LocalGet(ta));
    ctx.emit(I::LocalGet(tb));
    ctx.emit(I::F64Div);
    // `res - res != 0` is `!isfinite(res)`.
    ctx.emit(I::LocalTee(res));
    ctx.emit(I::LocalGet(res));
    ctx.emit(I::F64Sub);
    ctx.emit(I::F64Const(0.0f64.into()));
    ctx.emit(I::F64Ne);
    emit_unlikely_if(ctx, we::BlockType::Result(we::ValType::F64));
    ctx.emit(I::LocalGet(1));
    ctx.emit(I::LocalGet(ta));
    ctx.emit(I::LocalGet(tb));
    ctx.emit(Op::CStr(dumped_exp(e2)?.as_str().into()));
    ctx.emit(Op::CInts([1, ctx.eq].into()));
    ctx.emit_c_base(CRegion::Info)?;
    ctx.emit(I::I32Load(mem_arg(NO_THROW_DIV_ZERO, 2)));
    emit_sim_time(ctx)?;
    emit_initial_flag(ctx)?;
    ctx.emit(div_sim_slow());
    ctx.emit(I::Else);
    ctx.emit(I::LocalGet(res));
    ctx.emit(I::End);
    Ok(WTy::F64)
}

fn info_field(ctx: &mut FnCtx, field: u32) -> Result<()> {
    ctx.emit_c_base(CRegion::Info)?;
    ctx.emit(we::Instruction::I32Load(mem_arg(field, 2)));
    Ok(())
}

/// `discreteCall == 0 || solveContinuous`: a relation keeps its value.
fn emit_held(ctx: &mut FnCtx) -> Result<()> {
    use we::Instruction as I;
    info_field(ctx, DISCRETE_CALL)?;
    ctx.emit(I::I32Eqz);
    info_field(ctx, SOLVE_CONTINUOUS)?;
    ctx.emit(I::I32Const(0));
    ctx.emit(I::I32Ne);
    ctx.emit(I::I32Or);
    Ok(())
}

/// `relation` and `relationhysteresis` (simulation/solver/model_help.h) for the
/// relation `index` of an equation.
pub(super) fn emit_relation(
    ctx: &mut FnCtx,
    e1: &metamodelica::Ref<DAE::Exp>,
    op: &DAE::Operator,
    e2: &metamodelica::Ref<DAE::Exp>,
    index: i32,
    time_event: bool,
) -> Result<WTy> {
    use DAE::Operator as O;
    use we::Instruction as I;
    let (cmp, zc) = match op {
        O::LESS { .. } => (I::F64Lt, "LessZC"),
        O::LESSEQ { .. } => (I::F64Le, "LessEqZC"),
        O::GREATER { .. } => (I::F64Gt, "GreaterZC"),
        O::GREATEREQ { .. } => (I::F64Ge, "GreaterEqZC"),
        _ => return compile_relation_fresh(ctx, e1, op, e2),
    };
    let zc = Arc::new(CFn::runtime(zc, ZC_PARAMS, Some(VTy::I32)));
    let real = relation_is_real(op)? && !time_event;
    let at = mem_arg(index as u32 * 4, 2);
    let (a, b, res) = (
        ctx.alloc_temp(WTy::F64),
        ctx.alloc_temp(WTy::F64),
        ctx.alloc_temp(WTy::I32),
    );
    for (e, t) in [(e1, a), (e2, b)] {
        let w = compile_exp(ctx, e)?;
        coerce(ctx, w, WTy::F64);
        ctx.emit(I::LocalSet(t));
    }
    let fresh = |ctx: &mut FnCtx| {
        ctx.emit(I::LocalGet(a));
        ctx.emit(I::LocalGet(b));
        ctx.emit(cmp.clone());
        ctx.emit(I::LocalSet(res));
    };
    let store = |ctx: &mut FnCtx| -> Result<()> {
        ctx.emit_c_base(CRegion::Relations)?;
        ctx.emit(I::LocalGet(res));
        ctx.emit(I::I32Store(at));
        Ok(())
    };
    let load = |ctx: &mut FnCtx, region: CRegion, to: u32| -> Result<()> {
        ctx.emit_c_base(region)?;
        ctx.emit(I::I32Load(at));
        ctx.emit(I::LocalSet(to));
        Ok(())
    };
    if !real {
        info_field(ctx, INITIAL)?;
        emit_held(ctx)?;
        ctx.emit(I::I32Eqz);
        ctx.emit(I::I32Or);
        ctx.emit(I::If(we::BlockType::Empty));
        fresh(ctx);
        store(ctx)?;
        ctx.emit(I::Else);
        load(ctx, CRegion::RelationsPre, res)?;
        ctx.emit(I::End);
        ctx.emit(I::LocalGet(res));
        return Ok(WTy::I32);
    }
    info_field(ctx, INITIAL)?;
    ctx.emit(I::If(we::BlockType::Empty));
    fresh(ctx);
    store(ctx)?;
    ctx.emit(I::Else);
    emit_held(ctx)?;
    ctx.emit(I::If(we::BlockType::Empty));
    load(ctx, CRegion::RelationsPre, res)?;
    ctx.emit(I::Else);
    let (direction, settled) = (ctx.alloc_temp(WTy::I32), ctx.alloc_temp(WTy::I32));
    let (n1, n2) = (ctx.alloc_temp(WTy::F64), ctx.alloc_temp(WTy::F64));
    load(ctx, CRegion::StoredRelations, direction)?;
    load(ctx, CRegion::RelationsSettled, settled)?;
    for (e, t) in [(e1, n1), (e2, n2)] {
        let w = compile_exp(ctx, &relation_nominal(e))?;
        coerce(ctx, w, WTy::F64);
        ctx.emit(I::LocalSet(t));
    }
    let banded = |ctx: &mut FnCtx| {
        for t in [a, b, n1, n2] {
            ctx.emit(I::LocalGet(t));
        }
    };
    ctx.emit(I::LocalGet(settled));
    ctx.emit(I::I32Const(RELATION_SWITCHED_EXACTLY));
    ctx.emit(I::I32Eq);
    ctx.emit(I::If(we::BlockType::Empty));
    banded(ctx);
    ctx.emit_c_base(CRegion::Relations)?;
    ctx.emit(I::I32Load(at));
    ctx.emit(Op::CCall(zc.clone()));
    ctx.emit(I::LocalSet(res));
    ctx.emit(I::Else);
    ctx.emit(I::LocalGet(settled));
    ctx.emit(I::LocalGet(direction));
    ctx.emit(I::I32Eq);
    ctx.emit(I::LocalGet(a));
    ctx.emit(I::LocalGet(b));
    ctx.emit(I::F64Eq);
    ctx.emit(I::I32And);
    ctx.emit(I::If(we::BlockType::Empty));
    fresh(ctx);
    ctx.emit(I::LocalGet(res));
    ctx.emit(I::LocalGet(direction));
    ctx.emit(I::I32Ne);
    ctx.emit(I::If(we::BlockType::Empty));
    ctx.emit_c_base(CRegion::RelationsSettled)?;
    ctx.emit(I::I32Const(RELATION_SWITCHED_EXACTLY));
    ctx.emit(I::I32Store(at));
    ctx.emit(I::End);
    ctx.emit(I::Else);
    banded(ctx);
    ctx.emit(I::LocalGet(direction));
    ctx.emit(Op::CCall(zc.clone()));
    ctx.emit(I::LocalSet(res));
    ctx.emit(I::End);
    ctx.emit(I::End);
    store(ctx)?;
    ctx.emit(I::End);
    ctx.emit(I::End);
    ctx.emit(I::LocalGet(res));
    Ok(WTy::I32)
}

/// A generated Modelica function that a native equation can call: scalar
/// inputs and one scalar output.
pub(crate) struct CFunction {
    call: Arc<CFn>,
    params: Vec<SigTy>,
    result: SigTy,
}

/// `underscorePath` of the C templates.
fn underscore_path(path: &Absyn::Path, out: &mut String) {
    let ident = |name: &ArcStr, out: &mut String| {
        let dots = match name.starts_with('\'') {
            true => name.to_string(),
            false => name.replace('.', "_"),
        };
        out.push_str(&openmodelica_util::System::unquoteIdentifier(
            dots.replace('_', "__").into(),
        ));
    };
    match path {
        Absyn::Path::QUALIFIED { name, path } => {
            ident(name, out);
            out.push('_');
            underscore_path(path, out);
        }
        Absyn::Path::IDENT { name } => ident(name, out),
        Absyn::Path::FULLYQUALIFIED { path } => underscore_path(path, out),
    }
}

/// `f`'s key for [`compile_call`] and how to call its C function `omc_<name>`,
/// if its arguments and result are scalars.
pub(crate) fn c_function(f: &SimCodeFunction::Function::Function) -> Option<(String, CFunction)> {
    use SimCodeFunction::Function::Function as F;
    let (name, inputs, outputs) = match f {
        F::FUNCTION {
            name,
            functionArguments,
            outVars,
            ..
        } => (name, functionArguments, outVars),
        F::EXTERNAL_FUNCTION {
            name, funArgs, outVars, ..
        } => (name, funArgs, outVars),
        _ => return None,
    };
    let scalar = |t: &SigTy| matches!(t, SigTy::Real | SigTy::Int | SigTy::Bool);
    let params = var_sigtys(inputs).ok()?;
    let [result] = <[SigTy; 1]>::try_from(var_sigtys(outputs).ok()?).ok()?;
    if !params.iter().all(scalar) || !scalar(&result) {
        return None;
    }
    let mut c_name = String::from("omc_");
    underscore_path(name, &mut c_name);
    let call = Arc::new(CFn {
        name: c_name.into(),
        params: std::iter::once(VTy::Ptr)
            .chain(params.iter().map(|p| p.vty()))
            .collect::<Vec<_>>()
            .into(),
        result: Some(result.vty()),
    });
    Some((mangle(name).ok()?, CFunction { call, params, result }))
}

/// A call of a generated Modelica function, with its result on the stack.
pub(super) fn emit_function_call(
    ctx: &mut FnCtx,
    f: &CFunction,
    args: &List<metamodelica::Ref<DAE::Exp>>,
) -> Result<Vec<SigTy>> {
    let argv: Vec<&metamodelica::Ref<DAE::Exp>> = (&**args).into_iter().collect();
    if argv.len() != f.params.len() {
        return Err("CodegenWasmJit: call argument count mismatch");
    }
    ctx.emit(we::Instruction::LocalGet(1));
    for (a, p) in argv.iter().zip(&f.params) {
        let w = compile_exp(ctx, a)?;
        coerce(ctx, w, p.wty());
    }
    ctx.emit(Op::CCall(f.call.clone()));
    Ok(vec![f.result.clone()])
}

/// An `if` whose condition almost never holds: the `nop` in front marks it, as
/// `errors::emit_unlikely_if` does for a wasm module.
fn emit_unlikely_if(ctx: &mut FnCtx, bt: we::BlockType) {
    ctx.emit(we::Instruction::Nop);
    ctx.emit(we::Instruction::If(bt));
}

fn runtime_call(name: &'static str, params: &'static [VTy], result: Option<VTy>) -> Op {
    Op::CCall(Arc::new(CFn::runtime(name, params, result)))
}

fn release_string(ctx: &mut FnCtx, s: u32) {
    ctx.emit(we::Instruction::LocalGet(s));
    ctx.emit(runtime_call("omc_rc_release", &[VTy::Ptr], None));
}

/// The address of a string literal (`OMC_DEFSTRINGLIT`, util/omc_string.h): a
/// count that is never written, the length and the bytes.
fn emit_string_literal(ctx: &mut FnCtx, text: &str) {
    let word = core::mem::size_of::<usize>();
    let mut bytes = Vec::with_capacity(2 * word + text.len() + 1);
    bytes.extend_from_slice(&usize::MAX.to_ne_bytes());
    bytes.extend_from_slice(&text.len().to_ne_bytes());
    bytes.extend_from_slice(text.as_bytes());
    bytes.push(0);
    ctx.emit(Op::CConst(bytes.into()));
    ctx.emit(we::Instruction::I32Const(word as i32));
    ctx.emit(we::Instruction::I32Add);
}

/// A String expression as an owned `modelica_string` in a new local.
fn emit_string(ctx: &mut FnCtx, e: &DAE::Exp) -> Result<u32> {
    use we::Instruction as I;
    const NOT_LOWERED: &str = "CodegenWasmJit: String expression not lowered for a C model";
    let out = ctx.alloc_temp(VTy::Ptr);
    match e {
        DAE::Exp::SCONST { string } => emit_string_literal(ctx, string),
        DAE::Exp::SHARED_LITERAL { exp, .. } => return emit_string(ctx, exp),
        DAE::Exp::BINARY {
            exp1,
            operator: DAE::Operator::ADD { .. },
            exp2,
        } => {
            let (a, b) = (emit_string(ctx, exp1)?, emit_string(ctx, exp2)?);
            ctx.emit(I::LocalGet(a));
            ctx.emit(I::LocalGet(b));
            ctx.emit(runtime_call("stringAppend", &[VTy::Ptr, VTy::Ptr], Some(VTy::Ptr)));
            ctx.emit(I::LocalSet(out));
            release_string(ctx, a);
            release_string(ctx, b);
            return Ok(out);
        }
        DAE::Exp::CALL { path, expLst, .. } if matches!(&**path, Absyn::Path::IDENT { name } if name.as_str() == "String") =>
        {
            let argv: Vec<&metamodelica::Ref<DAE::Exp>> = (&**expLst).into_iter().collect();
            let scalar = |ctx: &mut FnCtx, e: &DAE::Exp, to: WTy| -> Result<()> {
                let w = compile_exp(ctx, e)?;
                coerce(ctx, w, to);
                Ok(())
            };
            let value = exp_sigty(argv.first().ok_or(NOT_LOWERED)?)?;
            match (&value, argv.as_slice()) {
                (SigTy::Real | SigTy::Int, [v, format]) => {
                    scalar(ctx, v, value.wty())?;
                    let f = emit_string(ctx, format)?;
                    ctx.emit(I::LocalGet(f));
                    ctx.emit(match value {
                        SigTy::Real => runtime_call(
                            "modelica_real_to_modelica_string_format",
                            &[VTy::F64, VTy::Ptr],
                            Some(VTy::Ptr),
                        ),
                        _ => runtime_call(
                            "modelica_integer_to_modelica_string_format",
                            &[VTy::I32, VTy::Ptr],
                            Some(VTy::Ptr),
                        ),
                    });
                    ctx.emit(I::LocalSet(out));
                    release_string(ctx, f);
                    return Ok(out);
                }
                (SigTy::Real, [v, min_len, left]) => {
                    scalar(ctx, v, WTy::F64)?;
                    scalar(ctx, min_len, WTy::I32)?;
                    scalar(ctx, left, WTy::I32)?;
                    ctx.emit(I::I32Const(6));
                    ctx.emit(runtime_call(
                        "modelica_real_to_modelica_string",
                        &[VTy::F64, VTy::I32, VTy::I32, VTy::I32],
                        Some(VTy::Ptr),
                    ));
                }
                (SigTy::Int | SigTy::Bool, [v, min_len, left]) if !exp_is_enumeration(v) => {
                    scalar(ctx, v, WTy::I32)?;
                    scalar(ctx, min_len, WTy::I32)?;
                    scalar(ctx, left, WTy::I32)?;
                    ctx.emit(runtime_call(
                        match value {
                            SigTy::Int => "modelica_integer_to_modelica_string",
                            _ => "modelica_boolean_to_modelica_string",
                        },
                        &[VTy::I32, VTy::I32, VTy::I32],
                        Some(VTy::Ptr),
                    ));
                }
                (SigTy::Real, [v, digits, min_len, left]) => {
                    scalar(ctx, v, WTy::F64)?;
                    scalar(ctx, digits, WTy::I32)?;
                    scalar(ctx, min_len, WTy::I32)?;
                    scalar(ctx, left, WTy::I32)?;
                    ctx.emit(runtime_call(
                        "modelica_real_to_modelica_string",
                        &[VTy::F64, VTy::I32, VTy::I32, VTy::I32],
                        Some(VTy::Ptr),
                    ));
                }
                _ => return Err("CodegenWasmJit: String() of these arguments not lowered for a C model"),
            }
        }
        _ => return Err(NOT_LOWERED),
    }
    ctx.emit(I::LocalSet(out));
    Ok(out)
}

static ASSERT_SITES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// `assertCommon` of the C templates in an equation: the message goes through
/// `omc_assert_equation` (util/omc_error.h).
pub(super) fn emit_assert(
    ctx: &mut FnCtx,
    cond: &metamodelica::Ref<DAE::Exp>,
    msg: &DAE::Exp,
    level: &DAE::Exp,
    source: &DAE::ElementSource,
) -> Result<()> {
    use we::Instruction as I;
    let warning = matches!(level, DAE::Exp::ENUM_LITERAL { index: 1, .. });
    let never_held = ctx.sim()?.when_body && !warning;
    let triggered = warning.then(|| ASSERT_SITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    if let Some(n) = triggered {
        ctx.emit(Op::CStatic(n));
        ctx.emit(I::I32Load(mem_arg(0, 2)));
        ctx.emit(I::I32Eqz);
        ctx.emit(I::If(we::BlockType::Empty));
    }
    let c = compile_exp(ctx, cond)?;
    coerce(ctx, c, WTy::I32);
    ctx.emit(I::I32Eqz);
    emit_unlikely_if(ctx, we::BlockType::Empty);
    let message = emit_string(ctx, msg)?;
    // `<name>=<format>` per value of the condition, and the values as doubles.
    let mut format = String::new();
    let mut values = Vec::new();
    let condition_values = Expression::assertConditionValues(cond.clone())?;
    for v in condition_values.iter() {
        let conversion = match exp_sigty(&v) {
            Ok(SigTy::Real) => "%.16g",
            Ok(SigTy::Int) => "%d",
            _ => "%s",
        };
        format.push_str(&format!(", {}={conversion}", dumped_exp(&v)?.replace('%', "%%")));
        values.push(v);
    }
    let scratch = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(Op::CScratch(8 * values.len().max(1) as u32));
    ctx.emit(I::LocalSet(scratch));
    for (k, v) in values.iter().enumerate() {
        ctx.emit(I::LocalGet(scratch));
        let w = compile_exp(ctx, v)?;
        coerce(ctx, w, WTy::F64);
        ctx.emit(I::F64Store(mem_arg(8 * k as u32, 3)));
    }
    let info = &source.info;
    let file = openmodelica_util::Testsuite::friendly(info.fileName.clone())?;
    ctx.emit(I::LocalGet(1));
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
    ctx.emit(Op::CInts([1, ctx.eq].into()));
    ctx.emit(I::I32Const(warning as i32 | (never_held as i32) << 1));
    ctx.emit(Op::CSymbol(match warning {
        true => "omc_assert_warning_withEquationIndexes",
        false => "omc_assert_withEquationIndexes",
    }));
    ctx.emit(Op::PtrLoad(0));
    info_field(ctx, NO_THROW_ASSERTS)?;
    ctx.emit_c_base(CRegion::Info)?;
    ctx.emit(I::I32Const(NEED_TO_RETHROW as i32));
    ctx.emit(I::I32Add);
    emit_initial_flag(ctx)?;
    emit_sim_time(ctx)?;
    ctx.emit(Op::CStr(format!("({})", dumped_exp(cond)?).as_str().into()));
    ctx.emit(Op::CStr(format.as_str().into()));
    ctx.emit(I::LocalGet(scratch));
    // `omc_string_data`: the bytes follow the length.
    ctx.emit(I::LocalGet(message));
    ctx.emit(I::I32Const(core::mem::size_of::<usize>() as i32));
    ctx.emit(I::I32Add);
    const PARAMS: &[VTy] = &[
        VTy::Ptr,
        VTy::Ptr,
        VTy::I32,
        VTy::I32,
        VTy::I32,
        VTy::I32,
        VTy::I32,
        VTy::Ptr,
        VTy::I32,
        VTy::Ptr,
        VTy::I32,
        VTy::Ptr,
        VTy::I32,
        VTy::F64,
        VTy::Ptr,
        VTy::Ptr,
        VTy::Ptr,
        VTy::Ptr,
    ];
    ctx.emit(runtime_call("omc_assert_equation", PARAMS, None));
    release_string(ctx, message);
    match triggered {
        Some(n) => {
            ctx.emit(Op::CStatic(n));
            ctx.emit(I::I32Const(1));
            ctx.emit(I::I32Store(mem_arg(0, 2)));
        }
        // A violated assert leaves the equation, as `OMC_ERROR_CHECK` does.
        None => {
            ctx.emit(I::LocalGet(1));
            ctx.emit(I::I32Load(mem_arg(ERROR_STATE, 2)));
            ctx.emit(I::If(we::BlockType::Empty));
            ctx.emit(I::Return);
            ctx.emit(I::End);
        }
    }
    ctx.emit(I::End);
    if triggered.is_some() {
        ctx.emit(I::End);
    }
    Ok(())
}
