//! The event functions of a C model, as the templates `functionInitSample`,
//! `functionZeroCrossing`, `functionRelations` and `functionNextTimeEvent` emit
//! them.

use core::mem::size_of;

use super::c_data::abi::{DATA, MODEL_DATA, SAMPLE_INFO, SIMULATION_INFO};
use super::c_data::{CContext, CRegion};
use super::*;
use crate::CodegenWasmJitFunctions::c_layout::{c_offset, c_size};

/// util/rtclock.h.
const SIM_TIMER_ZC: i32 = 11;

fn set_context(ctx: &mut FnCtx, context: CContext) {
    if let Some(sim) = ctx.sim.as_mut() {
        sim.c_context = context;
    }
}

/// `if (measure_time_flag) function(SIM_TIMER_ZC);`, without the test when
/// profiling.
fn emit_timer(ctx: &mut FnCtx, function: &'static str, result: Option<VTy>) {
    use we::Instruction as I;
    let profiling = c_runtime::profiling().functions;
    if !profiling {
        ctx.emit(Op::CSymbol("measure_time_flag"));
        ctx.emit(I::I32Load(mem_arg(0, 2)));
        ctx.emit(I::If(we::BlockType::Empty));
    }
    ctx.emit(I::I32Const(SIM_TIMER_ZC));
    ctx.emit(Op::CCall(Arc::new(CFn::runtime(function, &[VTy::I32], result))));
    if result.is_some() {
        ctx.emit(I::Drop);
    }
    if !profiling {
        ctx.emit(I::End);
    }
}

/// A sample of `function_initSample`: index, start, interval and the
/// iterators of the for-loop around it.
pub(crate) type Sample = (
    i32,
    metamodelica::Ref<DAE::Exp>,
    metamodelica::Ref<DAE::Exp>,
    Vec<openmodelica_backend_types::BackendDAE::SimIterator>,
);

/// `function_initSample`. A sample in a for-loop takes one entry per iteration,
/// at its flattened iteration after the entries before it.
pub(crate) fn emit_init_sample(ctx: &mut FnCtx, samples: &[Sample]) -> Result<()> {
    use openmodelica_backend_types::BackendDAE::SimIterator as S;
    use we::Instruction as I;
    set_context(ctx, CContext::Other);
    let info = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(0));
    ctx.emit(Op::PtrLoad(c_offset!(DATA, modelData) as u32));
    ctx.emit(Op::PtrLoad(c_offset!(MODEL_DATA, samplesInfo) as u32));
    ctx.emit(I::LocalSet(info));
    let i = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(i));
    for (index, start, interval, iters) in samples {
        if iters.is_empty() {
            emit_sample(ctx, info, i, None, *index, start, interval)?;
            emit_increment(ctx, i);
            continue;
        }
        let base = ctx.alloc_temp(WTy::I32);
        ctx.emit(I::LocalGet(i));
        ctx.emit(I::LocalSet(base));
        let iters: Vec<&S> = iters.iter().collect();
        set_context(ctx, CContext::ZeroCrossings);
        generic_calls::emit_loops(ctx, &iters, &mut |ctx, positions| {
            let tmp = ctx.alloc_temp(WTy::I32);
            ctx.emit(I::I32Const(0));
            ctx.emit(I::LocalSet(tmp));
            for (iter, position) in iters.iter().zip(positions).rev() {
                position.emit(ctx);
                match iter {
                    S::SIM_ITERATOR_RANGE { size, .. } => {
                        let w = compile_exp(ctx, size)?;
                        coerce(ctx, w, WTy::I32);
                    }
                    S::SIM_ITERATOR_LIST { size, .. } => ctx.emit(I::I32Const(*size)),
                }
                ctx.emit(I::LocalGet(tmp));
                ctx.emit(I::I32Mul);
                ctx.emit(I::I32Add);
                ctx.emit(I::LocalSet(tmp));
            }
            set_context(ctx, CContext::Other);
            emit_sample(ctx, info, base, Some(tmp), *index, start, interval)?;
            emit_increment(ctx, i);
            set_context(ctx, CContext::ZeroCrossings);
            Ok(())
        })?;
        set_context(ctx, CContext::Other);
    }
    Ok(())
}

fn emit_increment(ctx: &mut FnCtx, local: u32) {
    use we::Instruction as I;
    ctx.emit(I::LocalGet(local));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(local));
}

/// `samplesInfo[at + tmp] = {index + tmp, start, interval}`.
fn emit_sample(
    ctx: &mut FnCtx,
    info: u32,
    at: u32,
    tmp: Option<u32>,
    index: i32,
    start: &metamodelica::Ref<DAE::Exp>,
    interval: &metamodelica::Ref<DAE::Exp>,
) -> Result<()> {
    use we::Instruction as I;
    // The expressions first, as the statements before the assignments in C.
    let mut values = Vec::new();
    for (exp, field) in [
        (start, c_offset!(SAMPLE_INFO, start)),
        (interval, c_offset!(SAMPLE_INFO, interval)),
    ] {
        let w = compile_exp(ctx, exp)?;
        coerce(ctx, w, WTy::F64);
        let value = ctx.alloc_temp(WTy::F64);
        ctx.emit(I::LocalSet(value));
        values.push((value, field as u32));
    }
    let entry = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(info));
    ctx.emit(I::LocalGet(at));
    if let Some(tmp) = tmp {
        ctx.emit(I::LocalGet(tmp));
        ctx.emit(I::I32Add);
    }
    ctx.emit(Op::PtrIndex(c_size::<SAMPLE_INFO>() as u32));
    ctx.emit(I::LocalSet(entry));
    ctx.emit(I::LocalGet(entry));
    ctx.emit(Op::CLong(index));
    if let Some(tmp) = tmp {
        ctx.emit(I::LocalGet(tmp));
        ctx.emit(I::I32Add);
    }
    let index_at = c_offset!(SAMPLE_INFO, index) as u32;
    ctx.emit(match size_of::<core::ffi::c_long>() {
        8 => Op::PtrStore(index_at),
        _ => I::I32Store(mem_arg(index_at, 2)).into(),
    });
    for (value, field) in values {
        ctx.emit(I::LocalGet(entry));
        ctx.emit(I::LocalGet(value));
        ctx.emit(I::F64Store(mem_arg(field, 3)));
    }
    Ok(())
}

/// The most zero crossings or relations in one function: the SSA construction
/// of Cranelift needs memory for each local in each block of a function, so
/// a model with many of them gets functions for pieces of them.
pub(crate) const ENTRIES_MAX: usize = 256;

const PIECE_PARAMS: &[VTy] = &[VTy::Ptr; 3];

/// `function_ZeroCrossings`, with `gout` in local 2: `1` or `-1` for each zero
/// crossing; a `sample` has none. With `pieces`, the functions that compute
/// them, called with the same arguments.
pub(crate) fn emit_zero_crossings(
    ctx: &mut FnCtx,
    crossings: &[metamodelica::Ref<DAE::Exp>],
    pieces: &[String],
) -> Result<()> {
    use we::Instruction as I;
    set_context(ctx, CContext::ZeroCrossings);
    emit_timer(ctx, "rt_tick", None);
    let info = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(0));
    ctx.emit(Op::PtrLoad(c_offset!(DATA, simulationInfo) as u32));
    ctx.emit(I::LocalSet(info));
    emit_count(
        ctx,
        info,
        c_offset!(SIMULATION_INFO, callStatistics.functionZeroCrossings),
    );
    if pieces.is_empty() {
        emit_zero_crossing_values(ctx, crossings, 0)?;
    }
    for name in pieces {
        for local in 0..3 {
            ctx.emit(I::LocalGet(local));
        }
        ctx.emit(Op::CCall(Arc::new(CFn {
            name: name.clone().into(),
            params: PIECE_PARAMS.into(),
            result: None,
            agg: None,
        })));
    }
    emit_timer(ctx, "rt_accumulate", Some(VTy::F64));
    Ok(())
}

/// The zero crossings of `function_ZeroCrossings` from `gout[position]` on;
/// the position after them.
pub(crate) fn emit_zero_crossing_values(
    ctx: &mut FnCtx,
    crossings: &[metamodelica::Ref<DAE::Exp>],
    mut position: u32,
) -> Result<u32> {
    use we::Instruction as I;
    const NOT_LOWERED: &str = "CodegenWasmJit: zero crossing of this form is not lowered for a C model";
    set_context(ctx, CContext::ZeroCrossings);
    // `&mathEventsValuePre[index + extra]`; in a loop the index is an
    // expression of the iterator's value.
    let pre_at = |ctx: &mut FnCtx, index: &DAE::Exp, extra: i32| -> Result<()> {
        ctx.emit_c_base(CRegion::MathEventsPre)?;
        let w = compile_exp(ctx, index)?;
        coerce(ctx, w, WTy::I32);
        ctx.emit(I::I32Const(extra));
        ctx.emit(I::I32Add);
        ctx.emit(Op::PtrIndex(8));
        Ok(())
    };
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
                        let round = if name.as_str() == "ceil" {
                            I::F64Ceil
                        } else {
                            I::F64Floor
                        };
                        let w = compile_exp(ctx, value)?;
                        coerce(ctx, w, WTy::F64);
                        ctx.emit(round.clone());
                        pre_at(ctx, index, 0)?;
                        ctx.emit(I::F64Load(mem_arg(0, 3)));
                        ctx.emit(round);
                        ctx.emit(I::F64Ne);
                    }
                    // floor (mod) or trunc (div) of the quotient now, against
                    // that of the two values kept at the last event.
                    ("mod" | "div", [a, b, index]) => {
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
                        pre_at(ctx, index, 0)?;
                        ctx.emit(I::F64Load(mem_arg(0, 3)));
                        pre_at(ctx, index, 1)?;
                        ctx.emit(I::F64Load(mem_arg(0, 3)));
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
    Ok(position)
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
/// context. With `pieces`, the functions `(data, threadData)` that compute
/// them in each context.
pub(crate) fn emit_update_relations(
    ctx: &mut FnCtx,
    relations: &[metamodelica::Ref<DAE::Exp>],
    pieces: &[(String, String)],
) -> Result<()> {
    use we::Instruction as I;
    ctx.emit(I::LocalGet(2));
    ctx.emit(I::If(we::BlockType::Empty));
    for context in [CContext::ZeroCrossings, CContext::Other] {
        if pieces.is_empty() {
            emit_relations(ctx, relations, 0, context)?;
        }
        for (zero_crossings, other) in pieces {
            let name = match context {
                CContext::ZeroCrossings => zero_crossings,
                _ => other,
            };
            ctx.emit(I::LocalGet(0));
            ctx.emit(I::LocalGet(1));
            ctx.emit(Op::CCall(Arc::new(CFn {
                name: name.clone().into(),
                params: [VTy::Ptr; 2].as_slice().into(),
                result: None,
                agg: None,
            })));
        }
        if context == CContext::ZeroCrossings {
            ctx.emit(I::Else);
        }
    }
    ctx.emit(I::End);
    Ok(())
}

/// `relations[first + k]` of each relation in `context`. An entry that is not
/// a relation keeps its value.
pub(crate) fn emit_relations(
    ctx: &mut FnCtx,
    relations: &[metamodelica::Ref<DAE::Exp>],
    first: usize,
    context: CContext,
) -> Result<()> {
    use we::Instruction as I;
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
        ctx.emit(I::I32Store(mem_arg((first + k) as u32 * 4, 2)));
    }
    Ok(())
}

/// `function_nextTimeEvent`: the earliest trigger `(time, after)` later than
/// now, or `DBL_MAX`, in the returned local.
pub(crate) fn emit_next_time_event(ctx: &mut FnCtx, triggers: &[(metamodelica::Ref<DAE::Exp>, bool)]) -> Result<u32> {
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
    Ok(next)
}
