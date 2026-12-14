//! The clocks of `simulationFile_syn` (CodegenC.tpl) in a C model.

use super::c_data::abi::{BASECLOCK_DATA, CLOCK_STATS, DATA, MODEL_DATA, RATIONAL, SIMULATION_INFO, SUBCLOCK_DATA};
use super::*;
use crate::CodegenWasmJit::lst;
use crate::CodegenWasmJitFunctions::c_layout::{c_offset, c_size};
use openmodelica_simcode_types::SimCode;
use we::Instruction as I;

/// C's `long`.
pub(crate) fn long_vty() -> VTy {
    match crate::CodegenWasmJitFunctions::c_layout::long_size() {
        8 => VTy::Ptr,
        _ => VTy::I32,
    }
}

fn base_size() -> u32 {
    c_size::<BASECLOCK_DATA>() as u32
}

fn sub_size() -> u32 {
    c_size::<SUBCLOCK_DATA>() as u32
}

fn store_long(ctx: &mut FnCtx, off: u32) {
    ctx.emit(match long_vty() {
        VTy::Ptr => Op::PtrStore(off),
        _ => I::I32Store(mem_arg(off, 2)).into(),
    });
}

fn base_clocks(ctx: &mut FnCtx) {
    ctx.emit(I::LocalGet(0));
    ctx.emit(Op::PtrLoad(c_offset!(DATA, simulationInfo) as u32));
    ctx.emit(Op::PtrLoad(c_offset!(SIMULATION_INFO, baseClocks) as u32));
}

fn sub_clocks(ctx: &mut FnCtx, base: u32) {
    base_clocks(ctx);
    ctx.emit(Op::PtrLoad(
        base * base_size() + c_offset!(BASECLOCK_DATA, subClocks) as u32,
    ));
}

fn calloc(ctx: &mut FnCtx, n: usize, size: u32) {
    ctx.emit(Op::CSize(n as u32));
    ctx.emit(Op::CSize(size));
    ctx.emit(Op::CCall(Arc::new(CFn::runtime(
        "calloc",
        &[VTy::Ptr, VTy::Ptr],
        Some(VTy::Ptr),
    ))));
}

fn is_const(exp: &metamodelica::Ref<DAE::Exp>) -> Result<bool> {
    openmodelica_frontend_base::Expression::isConst(exp.clone())
}

fn store_exp(ctx: &mut FnCtx, exp: &DAE::Exp, wty: WTy, off: u32) -> Result<()> {
    base_clocks(ctx);
    let w = compile_exp(ctx, exp)?;
    coerce(ctx, w, wty);
    ctx.emit(match wty {
        WTy::F64 => I::F64Store(mem_arg(off, 3)),
        _ => I::I32Store(mem_arg(off, 2)),
    });
    Ok(())
}

fn store_const(ctx: &mut FnCtx, value: Op, off: u32) {
    base_clocks(ctx);
    let store = match value {
        Op::Wasm(I::F64Const(_)) => I::F64Store(mem_arg(off, 3)),
        _ => I::I32Store(mem_arg(off, 2)),
    };
    ctx.emit(value);
    ctx.emit(store);
}

/// `interval = DIVISION((double) intervalCounter, (double) resolution, msg)`.
fn emit_rational_interval(ctx: &mut FnCtx, base: u32, msg: &str) -> Result<()> {
    let at = base * base_size();
    base_clocks(ctx);
    for field in [
        c_offset!(BASECLOCK_DATA, intervalCounter),
        c_offset!(BASECLOCK_DATA, resolution),
    ] {
        base_clocks(ctx);
        ctx.emit(I::I32Load(mem_arg(at + field as u32, 2)));
        ctx.emit(I::F64ConvertI32S);
    }
    c_runtime::emit_division_msg(ctx, msg)?;
    ctx.emit(I::F64Store(mem_arg(at + c_offset!(BASECLOCK_DATA, interval) as u32, 3)));
    Ok(())
}

/// `function_initSynchronous`.
pub(crate) fn emit_init_synchronous(ctx: &mut FnCtx, partitions: &[&SimCode::ClockedPartition]) -> Result<()> {
    use DAE::ClockKind as K;
    let f64c = |v: f64| Op::from(I::F64Const(v.into()));
    ctx.emit_thread_data();
    ctx.emit(I::LocalGet(0));
    ctx.emit(Op::PtrLoad(c_offset!(DATA, modelData) as u32));
    let n_base_clocks = c_offset!(MODEL_DATA, nBaseClocks) as u32;
    ctx.emit(match long_vty() {
        VTy::Ptr => Op::PtrLoad(n_base_clocks),
        _ => I::I32Load(mem_arg(n_base_clocks, 2)).into(),
    });
    ctx.emit(Op::CLong(partitions.len() as i32));
    ctx.emit(Op::CCall(Arc::new(CFn::runtime_owned(
        "omc_assert_base_clocks",
        &[VTy::Ptr, long_vty(), long_vty()],
        None,
    ))));
    ctx.emit(I::LocalGet(0));
    ctx.emit(Op::PtrLoad(c_offset!(DATA, simulationInfo) as u32));
    calloc(ctx, partitions.len(), base_size());
    ctx.emit(Op::PtrStore(c_offset!(SIMULATION_INFO, baseClocks) as u32));
    for (b, partition) in partitions.iter().enumerate() {
        let b = b as u32;
        let at = b * base_size();
        let field = |off: usize| at + off as u32;
        let clock = &*partition.baseClock;
        if matches!(clock, K::INFERRED_CLOCK) {
            ctx.emit(Op::CCall(Arc::new(CFn::runtime(
                "omc_inferred_clock_warning",
                &[],
                None,
            ))));
        }
        let resolution = field(c_offset!(BASECLOCK_DATA, resolution));
        let counter = field(c_offset!(BASECLOCK_DATA, intervalCounter));
        let interval = field(c_offset!(BASECLOCK_DATA, interval));
        let previous = field(c_offset!(BASECLOCK_DATA, stats) + c_offset!(CLOCK_STATS, previousInterval));
        match clock {
            K::RATIONAL_CLOCK { resolution: r, .. } => store_exp(ctx, r, WTy::I32, resolution)?,
            _ => store_const(ctx, I::I32Const(1).into(), resolution),
        }
        match clock {
            K::RATIONAL_CLOCK { intervalCounter, .. } if is_const(intervalCounter)? => {
                store_exp(ctx, intervalCounter, WTy::I32, counter)?
            }
            K::INFERRED_CLOCK => store_const(ctx, I::I32Const(1).into(), counter),
            _ => store_const(ctx, I::I32Const(-1).into(), counter),
        }
        match clock {
            K::REAL_CLOCK { interval: i } if is_const(i)? => store_exp(ctx, i, WTy::F64, interval)?,
            K::INFERRED_CLOCK => store_const(ctx, f64c(1.0), interval),
            _ => store_const(ctx, f64c(-1.0), interval),
        }
        let n_sub = lst(&partition.subPartitions).count();
        store_const(
            ctx,
            I::I32Const(n_sub as i32).into(),
            field(c_offset!(BASECLOCK_DATA, nSubClocks)),
        );
        store_const(
            ctx,
            I::I32Const(i32::from(matches!(clock, K::EVENT_CLOCK { .. }))).into(),
            field(c_offset!(BASECLOCK_DATA, isEventClock)),
        );
        match clock {
            K::EVENT_CLOCK { startInterval, .. } => store_exp(ctx, startInterval, WTy::F64, previous)?,
            _ => store_const(ctx, f64c(0.0), previous),
        }
        emit_stats(ctx, base_clocks, field(c_offset!(BASECLOCK_DATA, stats)));
        if let K::RATIONAL_CLOCK { intervalCounter, .. } = clock
            && is_const(intervalCounter)?
        {
            let msg = format!("base-clock[{b}].interval = intervalCounter/resolution");
            emit_rational_interval(ctx, b, &msg)?;
        }
        base_clocks(ctx);
        calloc(ctx, n_sub, sub_size());
        ctx.emit(Op::PtrStore(field(c_offset!(BASECLOCK_DATA, subClocks))));
        for (s, sub) in lst(&partition.subPartitions).enumerate() {
            let at = s as u32 * sub_size();
            let openmodelica_backend_types::BackendDAE::SubClock::SUBCLOCK { factor, shift, solver } = &sub.subClock
            else {
                return Err("CodegenNative: inferred sub-clock");
            };
            for (rational, off) in [
                (shift, c_offset!(SUBCLOCK_DATA, shift)),
                (factor, c_offset!(SUBCLOCK_DATA, factor)),
            ] {
                for (value, field) in [
                    (rational.nom, c_offset!(RATIONAL, num)),
                    (rational.denom, c_offset!(RATIONAL, den)),
                ] {
                    sub_clocks(ctx, b);
                    ctx.emit(Op::CLong(
                        i32::try_from(value).map_err(|_| "CodegenNative: sub-clock rational")?,
                    ));
                    store_long(ctx, at + (off + field) as u32);
                }
            }
            sub_clocks(ctx, b);
            ctx.emit(Op::CStr(if solver.is_some() { "External" } else { "" }.into()));
            ctx.emit(Op::PtrStore(at + c_offset!(SUBCLOCK_DATA, solverMethod) as u32));
            sub_clocks(ctx, b);
            ctx.emit(I::I32Const(i32::from(sub.holdEvents)));
            ctx.emit(I::I32Store(mem_arg(
                at + c_offset!(SUBCLOCK_DATA, holdEvents) as u32,
                2,
            )));
            sub_clocks(ctx, b);
            ctx.emit(I::F64Const(0.0.into()));
            ctx.emit(I::F64Store(mem_arg(
                at + (c_offset!(SUBCLOCK_DATA, stats) + c_offset!(CLOCK_STATS, previousInterval)) as u32,
                3,
            )));
            emit_stats(
                ctx,
                |ctx| sub_clocks(ctx, b),
                at + c_offset!(SUBCLOCK_DATA, stats) as u32,
            );
        }
    }
    Ok(())
}

/// `count = 0; lastActivationTime = -1` of a `CLOCK_STATS` at `off`.
fn emit_stats(ctx: &mut FnCtx, base: impl Fn(&mut FnCtx), off: u32) {
    base(ctx);
    ctx.emit(I::I32Const(0));
    ctx.emit(I::I32Store(mem_arg(off + c_offset!(CLOCK_STATS, count) as u32, 2)));
    base(ctx);
    ctx.emit(I::F64Const((-1.0).into()));
    ctx.emit(I::F64Store(mem_arg(
        off + c_offset!(CLOCK_STATS, lastActivationTime) as u32,
        3,
    )));
}

/// The `updatePartition` arm of base clock `base`.
pub(crate) fn emit_update_partition(ctx: &mut FnCtx, base: u32, clock: &DAE::ClockKind) -> Result<()> {
    use DAE::ClockKind as K;
    let at = base * base_size();
    match clock {
        K::RATIONAL_CLOCK { intervalCounter, .. } if !is_const(intervalCounter)? => {
            store_exp(
                ctx,
                intervalCounter,
                WTy::I32,
                at + c_offset!(BASECLOCK_DATA, intervalCounter) as u32,
            )?;
            emit_rational_interval(ctx, base, "intervalCounter/resolution")
        }
        K::REAL_CLOCK { interval } if !is_const(interval)? => {
            store_exp(ctx, interval, WTy::F64, at + c_offset!(BASECLOCK_DATA, interval) as u32)
        }
        _ => Ok(()),
    }
}

/// `interval()` or `firstTick()` of the sub-clock of the partition being
/// lowered.
pub(super) fn emit_sub_clock_builtin(ctx: &mut FnCtx, first_tick: bool) -> Result<SigTy> {
    let (base, sub) = ctx
        .sim()?
        .c_clock
        .ok_or("CodegenNative: clock builtin outside a clocked partition")?;
    sub_clocks(ctx, base);
    let stats = sub * sub_size() + c_offset!(SUBCLOCK_DATA, stats) as u32;
    if first_tick {
        ctx.emit(I::I32Load(mem_arg(stats + c_offset!(CLOCK_STATS, count) as u32, 2)));
        ctx.emit(I::I32Const(1));
        ctx.emit(I::I32Eq);
        Ok(SigTy::Bool)
    } else {
        ctx.emit(I::F64Load(mem_arg(
            stats + c_offset!(CLOCK_STATS, previousInterval) as u32,
            3,
        )));
        Ok(SigTy::Real)
    }
}
