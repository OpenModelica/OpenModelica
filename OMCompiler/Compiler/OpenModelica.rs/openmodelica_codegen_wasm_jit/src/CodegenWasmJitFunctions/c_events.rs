//! The event functions of a C model, as the templates `functionInitSample`,
//! `functionZeroCrossing`, `functionRelations` and `functionNextTimeEvent` emit
//! them.

use core::mem::{offset_of, size_of};

use super::c_data::abi::{DATA, MODEL_DATA, SAMPLE_INFO, SIMULATION_INFO};
use super::c_data::{CContext, CRegion};
use super::*;

/// util/rtclock.h.
const SIM_TIMER_ZC: i32 = 11;

fn set_context(ctx: &mut FnCtx, context: CContext) {
    if let Some(sim) = ctx.sim.as_mut() {
        sim.c_context = context;
    }
}

/// `if (measure_time_flag) function(SIM_TIMER_ZC);`.
fn emit_timer(ctx: &mut FnCtx, function: &'static str, result: Option<VTy>) {
    use we::Instruction as I;
    ctx.emit(Op::CSymbol("measure_time_flag"));
    ctx.emit(I::I32Load(mem_arg(0, 2)));
    ctx.emit(I::If(we::BlockType::Empty));
    ctx.emit(I::I32Const(SIM_TIMER_ZC));
    ctx.emit(Op::CCall(Arc::new(CFn::runtime(function, &[VTy::I32], result))));
    if result.is_some() {
        ctx.emit(I::Drop);
    }
    ctx.emit(I::End);
}

/// `function_initSample`: start and interval of each sample
/// `(index, start, interval)`, in the other context.
pub(crate) fn emit_init_sample(
    ctx: &mut FnCtx,
    samples: &[(i32, metamodelica::Ref<DAE::Exp>, metamodelica::Ref<DAE::Exp>)],
) -> Result<()> {
    use we::Instruction as I;
    set_context(ctx, CContext::Other);
    let info = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(0));
    ctx.emit(Op::PtrLoad(offset_of!(DATA, modelData) as u32));
    ctx.emit(Op::PtrLoad(offset_of!(MODEL_DATA, samplesInfo) as u32));
    ctx.emit(I::LocalSet(info));
    for (i, (index, start, interval)) in samples.iter().enumerate() {
        let at = (i * size_of::<SAMPLE_INFO>()) as u32;
        let values = [
            (start, offset_of!(SAMPLE_INFO, start)),
            (interval, offset_of!(SAMPLE_INFO, interval)),
        ];
        // The expressions first, as the statements before the assignments in C.
        let mut locals = Vec::new();
        for (exp, field) in values {
            let w = compile_exp(ctx, exp)?;
            coerce(ctx, w, WTy::F64);
            let value = ctx.alloc_temp(WTy::F64);
            ctx.emit(I::LocalSet(value));
            locals.push((value, field));
        }
        let index_at = at + offset_of!(SAMPLE_INFO, index) as u32;
        ctx.emit(I::LocalGet(info));
        ctx.emit(Op::CLong(*index));
        ctx.emit(match size_of::<core::ffi::c_long>() {
            8 => Op::PtrStore(index_at),
            _ => I::I32Store(mem_arg(index_at, 2)).into(),
        });
        for (value, field) in locals {
            ctx.emit(I::LocalGet(info));
            ctx.emit(I::LocalGet(value));
            ctx.emit(I::F64Store(mem_arg(at + field as u32, 3)));
        }
    }
    Ok(())
}

/// `function_ZeroCrossings`, with `gout` in local 2: `1` or `-1` for each zero
/// crossing; a `sample` has none.
pub(crate) fn emit_zero_crossings(ctx: &mut FnCtx, crossings: &[metamodelica::Ref<DAE::Exp>]) -> Result<()> {
    use we::Instruction as I;
    const NOT_LOWERED: &str = "CodegenWasmJit: zero crossing of this form is not lowered for a C model";
    set_context(ctx, CContext::ZeroCrossings);
    emit_timer(ctx, "rt_tick", None);
    let info = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(0));
    ctx.emit(Op::PtrLoad(offset_of!(DATA, simulationInfo) as u32));
    ctx.emit(I::LocalSet(info));
    emit_count(
        ctx,
        info,
        offset_of!(SIMULATION_INFO, callStatistics.functionZeroCrossings),
    );
    let mut position = 0u32;
    for exp in crossings {
        let condition = ctx.alloc_temp(WTy::I32);
        match &**exp {
            DAE::Exp::RELATION { .. } | DAE::Exp::LBINARY { .. } | DAE::Exp::LUNARY { .. } => {
                let w = compile_exp(ctx, exp)?;
                coerce(ctx, w, WTy::I32);
            }
            DAE::Exp::CALL { path, expLst, .. } => {
                let Absyn::Path::IDENT { name } = &**path else {
                    return Err(NOT_LOWERED);
                };
                let args: Vec<&metamodelica::Ref<DAE::Exp>> = (&**expLst).into_iter().collect();
                match (name.as_str(), args.as_slice()) {
                    ("sample", [_, _, _]) => continue,
                    ("integer" | "floor" | "ceil", [value, index]) => {
                        let DAE::Exp::ICONST { integer: index } = &***index else {
                            return Err(NOT_LOWERED);
                        };
                        let round = if name.as_str() == "ceil" {
                            I::F64Ceil
                        } else {
                            I::F64Floor
                        };
                        let w = compile_exp(ctx, value)?;
                        coerce(ctx, w, WTy::F64);
                        ctx.emit(round.clone());
                        ctx.emit_c_base(CRegion::MathEventsPre)?;
                        ctx.emit(I::F64Load(mem_arg(*index as u32 * 8, 3)));
                        ctx.emit(round);
                        ctx.emit(I::F64Ne);
                    }
                    // floor (mod) or trunc (div) of the quotient now, against
                    // that of the two values kept at the last event.
                    ("mod" | "div", [a, b, index]) => {
                        let DAE::Exp::ICONST { integer: index } = &***index else {
                            return Err(NOT_LOWERED);
                        };
                        let round = if name.as_str() == "mod" {
                            I::F64Floor
                        } else {
                            I::F64Trunc
                        };
                        let integers = matches!((exp_sigty(a)?, exp_sigty(b)?), (SigTy::Int, SigTy::Int));
                        let wa = compile_exp(ctx, a)?;
                        match integers {
                            // C divides two Integer operands as integers.
                            true => {
                                coerce(ctx, wa, WTy::I32);
                                let w = compile_exp(ctx, b)?;
                                coerce(ctx, w, WTy::I32);
                                ctx.emit(I::I32DivS);
                                ctx.emit(I::F64ConvertI32S);
                            }
                            false => {
                                coerce(ctx, wa, WTy::F64);
                                let w = compile_exp(ctx, b)?;
                                coerce(ctx, w, WTy::F64);
                                ctx.emit(I::F64Div);
                            }
                        }
                        ctx.emit(round.clone());
                        ctx.emit_c_base(CRegion::MathEventsPre)?;
                        ctx.emit(I::F64Load(mem_arg(*index as u32 * 8, 3)));
                        ctx.emit_c_base(CRegion::MathEventsPre)?;
                        ctx.emit(I::F64Load(mem_arg(*index as u32 * 8 + 8, 3)));
                        ctx.emit(I::F64Div);
                        ctx.emit(round);
                        ctx.emit(I::F64Ne);
                    }
                    _ => return Err(NOT_LOWERED),
                }
            }
            _ => return Err(NOT_LOWERED),
        }
        ctx.emit(I::LocalSet(condition));
        ctx.emit(I::LocalGet(2));
        ctx.emit(I::F64Const(1.0f64.into()));
        ctx.emit(I::F64Const((-1.0f64).into()));
        ctx.emit(I::LocalGet(condition));
        ctx.emit(I::Select);
        ctx.emit(I::F64Store(mem_arg(position * 8, 3)));
        position += 1;
    }
    emit_timer(ctx, "rt_accumulate", Some(VTy::F64));
    Ok(())
}

/// `base->field++` for a `long`.
fn emit_count(ctx: &mut FnCtx, base: u32, field: usize) {
    use we::Instruction as I;
    let field = field as u32;
    ctx.emit(I::LocalGet(base));
    ctx.emit(I::LocalGet(base));
    match size_of::<core::ffi::c_long>() {
        8 => {
            ctx.emit(Op::PtrLoad(field));
            ctx.emit(I::I32Const(1));
            ctx.emit(I::I32Add);
            ctx.emit(Op::PtrStore(field));
        }
        _ => {
            ctx.emit(I::I32Load(mem_arg(field, 2)));
            ctx.emit(I::I32Const(1));
            ctx.emit(I::I32Add);
            ctx.emit(I::I32Store(mem_arg(field, 2)));
        }
    }
}

/// `function_updateRelations`, with `evalforZeroCross` in local 2:
/// `relations[k]` of each relation, in the zero-crossing context or the other
/// context. An entry that is not a relation keeps its value.
pub(crate) fn emit_update_relations(ctx: &mut FnCtx, relations: &[metamodelica::Ref<DAE::Exp>]) -> Result<()> {
    use we::Instruction as I;
    ctx.emit(I::LocalGet(2));
    ctx.emit(I::If(we::BlockType::Empty));
    for context in [CContext::ZeroCrossings, CContext::Other] {
        set_context(ctx, context);
        for (k, exp) in relations.iter().enumerate() {
            if !matches!(&**exp, DAE::Exp::RELATION { .. }) {
                continue;
            }
            let value = ctx.alloc_temp(WTy::I32);
            let w = compile_exp(ctx, exp)?;
            coerce(ctx, w, WTy::I32);
            ctx.emit(I::LocalSet(value));
            ctx.emit_c_base(CRegion::Relations)?;
            ctx.emit(I::LocalGet(value));
            ctx.emit(I::I32Store(mem_arg(k as u32 * 4, 2)));
        }
        if context == CContext::ZeroCrossings {
            ctx.emit(I::Else);
        }
    }
    ctx.emit(I::End);
    Ok(())
}

/// `function_nextTimeEvent`: the earliest trigger `(time, after)` later than
/// now, or `DBL_MAX`; the value is left on the stack.
pub(crate) fn emit_next_time_event(ctx: &mut FnCtx, triggers: &[(metamodelica::Ref<DAE::Exp>, bool)]) -> Result<()> {
    use we::Instruction as I;
    set_context(ctx, CContext::Other);
    let (now, event, next) = (
        ctx.alloc_temp(WTy::F64),
        ctx.alloc_temp(WTy::F64),
        ctx.alloc_temp(WTy::F64),
    );
    ctx.emit(I::F64Const(f64::MAX.into()));
    ctx.emit(I::LocalSet(next));
    if !triggers.is_empty() {
        emit_sim_time(ctx)?;
        ctx.emit(I::LocalSet(now));
    }
    for (trigger, after) in triggers {
        let w = compile_exp(ctx, trigger)?;
        coerce(ctx, w, WTy::F64);
        if *after {
            ctx.emit(I::F64Const(f64::MAX.into()));
            ctx.emit(Op::CCall(Arc::new(CFn::runtime(
                "nextafter",
                &[VTy::F64, VTy::F64],
                Some(VTy::F64),
            ))));
        }
        ctx.emit(I::LocalTee(event));
        ctx.emit(I::LocalGet(now));
        ctx.emit(I::F64Gt);
        ctx.emit(I::LocalGet(event));
        ctx.emit(I::LocalGet(next));
        ctx.emit(I::F64Lt);
        ctx.emit(I::I32And);
        ctx.emit(I::If(we::BlockType::Empty));
        ctx.emit(I::LocalGet(event));
        ctx.emit(I::LocalSet(next));
        ctx.emit(I::End);
    }
    ctx.emit(I::LocalGet(next));
    Ok(())
}
