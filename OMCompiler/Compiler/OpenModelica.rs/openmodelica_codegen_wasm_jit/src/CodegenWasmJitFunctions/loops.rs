//! Ranges, reductions, thread iterators and array comprehensions.

use super::*;

/// Bind a single Integer-range reduction/comprehension iterator: evaluate
/// `start`/`step`/`stop` into fresh locals, register `id` as the iterator local
/// (initialized to `start`), and return `(it, step_l, stop_l)`. A positive step
/// is assumed (matching `compile_for`).
fn emit_range_iter(
    ctx: &mut FnCtx,
    id: &ArcStr,
    start: &DAE::Exp,
    step: &Option<metamodelica::Ref<DAE::Exp>>,
    stop: &DAE::Exp,
) -> Result<(u32, u32, u32)> {
    let it = ctx.alloc_temp(WTy::I32);
    ctx.locals.insert(id.to_string(), (it, SigTy::Int));
    let step_l = ctx.alloc_temp(WTy::I32);
    let stop_l = ctx.alloc_temp(WTy::I32);
    let sw = compile_exp(ctx, start)?;
    coerce(ctx, sw, WTy::I32);
    ctx.emit(we::Instruction::LocalSet(it));
    match step {
        Some(e) => {
            let w = compile_exp(ctx, e)?;
            coerce(ctx, w, WTy::I32);
        }
        None => ctx.emit(we::Instruction::I32Const(1)),
    }
    ctx.emit(we::Instruction::LocalSet(step_l));
    let pw = compile_exp(ctx, stop)?;
    coerce(ctx, pw, WTy::I32);
    ctx.emit(we::Instruction::LocalSet(stop_l));
    emit_step_check(ctx, step, step_l)?;
    Ok((it, step_l, stop_l))
}

fn const_step(step: &Option<metamodelica::Ref<DAE::Exp>>) -> Option<i32> {
    match step {
        None => Some(1),
        Some(e) => match &**e {
            DAE::Exp::ICONST { integer } => Some(*integer),
            _ => None,
        },
    }
}

/// Leave `it` has passed `stop` on the stack — which way, per C's
/// `in_range_integer`, is the step's sign.
pub(super) fn emit_range_done(
    ctx: &mut FnCtx,
    step: &Option<metamodelica::Ref<DAE::Exp>>,
    it: u32,
    step_l: u32,
    stop_l: u32,
) {
    ctx.emit(we::Instruction::LocalGet(it));
    ctx.emit(we::Instruction::LocalGet(stop_l));
    match const_step(step) {
        Some(k) if k < 0 => ctx.emit(we::Instruction::I32LtS),
        Some(_) => ctx.emit(we::Instruction::I32GtS),
        None => {
            ctx.emit(we::Instruction::I32GtS);
            ctx.emit(we::Instruction::LocalGet(it));
            ctx.emit(we::Instruction::LocalGet(stop_l));
            ctx.emit(we::Instruction::I32LtS);
            ctx.emit(we::Instruction::LocalGet(step_l));
            ctx.emit(we::Instruction::I32Const(0));
            ctx.emit(we::Instruction::I32GtS);
            ctx.emit(we::Instruction::Select);
        }
    }
}

const ZERO_STEP: &str = "assertion range step != 0 failed";

/// A zero step never reaches `stop`; C's generated code asserts on it.
pub(super) fn emit_step_check(ctx: &mut FnCtx, step: &Option<metamodelica::Ref<DAE::Exp>>, step_l: u32) -> Result<()> {
    match const_step(step) {
        Some(0) => emit_zero_step(ctx),
        Some(_) => Ok(()),
        None => {
            ctx.emit(we::Instruction::LocalGet(step_l));
            ctx.emit(we::Instruction::I32Eqz);
            ctx.emit(we::Instruction::If(we::BlockType::Empty));
            emit_zero_step(ctx)?;
            ctx.emit(we::Instruction::End);
            Ok(())
        }
    }
}

pub(super) fn emit_zero_step(ctx: &mut FnCtx) -> Result<()> {
    c_runtime::emit_assert_message(ctx, ZERO_STEP)
}

/// Evaluate an Integer range into a fresh local holding its element count,
/// `max(0, (stop - start)/step + 1)`. Used to size an array comprehension.
pub(super) fn emit_range_count(
    ctx: &mut FnCtx,
    start: &DAE::Exp,
    step: &Option<metamodelica::Ref<DAE::Exp>>,
    stop: &DAE::Exp,
) -> Result<u32> {
    let cnt = ctx.alloc_temp(WTy::I32);
    // A zero step would divide by zero below, before any loop asserts on it.
    let step_l = match (const_step(step), step) {
        (Some(0), _) => {
            emit_zero_step(ctx)?;
            None
        }
        (None, Some(e)) => {
            let l = ctx.alloc_temp(WTy::I32);
            let w = compile_exp(ctx, e)?;
            coerce(ctx, w, WTy::I32);
            ctx.emit(we::Instruction::LocalSet(l));
            emit_step_check(ctx, step, l)?;
            Some(l)
        }
        _ => None,
    };
    let pw = compile_exp(ctx, stop)?;
    coerce(ctx, pw, WTy::I32);
    let sw = compile_exp(ctx, start)?;
    coerce(ctx, sw, WTy::I32);
    ctx.emit(we::Instruction::I32Sub);
    match (step_l, step) {
        (Some(l), _) => ctx.emit(we::Instruction::LocalGet(l)),
        (None, Some(e)) => {
            let w = compile_exp(ctx, e)?;
            coerce(ctx, w, WTy::I32);
        }
        (None, None) => ctx.emit(we::Instruction::I32Const(1)),
    }
    ctx.emit(we::Instruction::I32DivS);
    ctx.emit(we::Instruction::I32Const(1));
    ctx.emit(we::Instruction::I32Add);
    ctx.emit(we::Instruction::LocalSet(cnt));
    // clamp a negative count (empty range) to 0.
    ctx.emit(we::Instruction::I32Const(0));
    ctx.emit(we::Instruction::LocalGet(cnt));
    ctx.emit(we::Instruction::LocalGet(cnt));
    ctx.emit(we::Instruction::I32Const(0));
    ctx.emit(we::Instruction::I32LtS);
    ctx.emit(we::Instruction::Select);
    ctx.emit(we::Instruction::LocalSet(cnt));
    Ok(cnt)
}

/// Run `body` once per iteration of a reduction's iterators: over their
/// cartesian product (`COMBINE`, first iterator outermost) or with every
/// iterator advancing together (`THREAD`).
pub(super) fn emit_red_iteration(
    ctx: &mut FnCtx,
    thread: bool,
    iters: &[&metamodelica::Ref<DAE::ReductionIterator>],
    body: &mut dyn FnMut(&mut FnCtx) -> Result<()>,
) -> Result<()> {
    if thread && iters.len() > 1 {
        emit_red_thread(ctx, iters, body)
    } else {
        emit_red_nest(ctx, iters, body)
    }
}

/// `f(u, v)` vectorized over two unknown dimensions becomes
/// `array(f(x, y) thread for x in u, y in v)`.
pub(super) fn red_is_thread(info: &DAE::ReductionInfo) -> bool {
    matches!(info.iterType, Absyn::ReductionIterType::THREAD)
}

/// One pass advances every iterator once. C's `endLoop` odometer throws when
/// only some can advance, so unequal lengths are a runtime error — checked up
/// front here, which leaves one counter to drive them all.
fn emit_red_thread(
    ctx: &mut FnCtx,
    iters: &[&metamodelica::Ref<DAE::ReductionIterator>],
    body: &mut dyn FnMut(&mut FnCtx) -> Result<()>,
) -> Result<()> {
    use we::Instruction as I;
    let saved: Vec<(String, Option<(u32, SigTy)>)> = iters
        .iter()
        .map(|i| (i.id.to_string(), ctx.locals.get(i.id.as_str()).cloned()))
        .collect();
    let mut binds = Vec::with_capacity(iters.len());
    for iter in iters {
        binds.push(bind_thread_iter(ctx, iter)?);
    }
    let n = binds[0].count;
    if binds.len() > 1 {
        return crate::CodegenWasmJitFunctions::unsupported("a threaded reduction over several iterators");
    }
    let k = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(k));
    ctx.emit(I::Block(we::BlockType::Empty));
    ctx.emit(I::Loop(we::BlockType::Empty));
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::LocalGet(n));
    ctx.emit(I::I32GeS);
    ctx.emit(I::BrIf(1));
    emit_red_thread_guarded(ctx, iters, body)?;
    for b in &binds {
        ctx.emit(I::LocalGet(b.it));
        ctx.emit(I::LocalGet(b.step_l));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(b.it));
    }
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(k));
    ctx.emit(I::Br(0));
    ctx.emit(I::End); // loop
    ctx.emit(I::End); // block
    for (name, prev) in saved {
        restore_local(ctx, &name, prev);
    }
    Ok(())
}

/// Loop state for one iterator of a [`emit_red_thread`] pass.
struct ThreadIter {
    it: u32,
    step_l: u32,
    count: u32,
}

/// Bind one `THREAD` iterator ahead of the loop: its iterator local and length.
fn bind_thread_iter(ctx: &mut FnCtx, iter: &metamodelica::Ref<DAE::ReductionIterator>) -> Result<ThreadIter> {
    if let DAE::Exp::RANGE { start, step, stop, .. } = &*iter.exp {
        let (it, step_l, stop_l) = emit_range_iter(ctx, &iter.id, start, step, stop)?;
        // `it` still holds `start`.
        let count = emit_range_count_locals(ctx, it, step_l, stop_l);
        return Ok(ThreadIter { it, step_l, count });
    }
    crate::CodegenWasmJitFunctions::unsupported("a threaded reduction over a non-range iterator")
}

/// The `THREAD` body, run under every iterator's `guardExp`.
fn emit_red_thread_guarded(
    ctx: &mut FnCtx,
    iters: &[&metamodelica::Ref<DAE::ReductionIterator>],
    body: &mut dyn FnMut(&mut FnCtx) -> Result<()>,
) -> Result<()> {
    let Some((iter, rest)) = iters.split_first() else {
        return body(ctx);
    };
    match &iter.guardExp {
        Some(guard) => {
            let w = compile_exp(ctx, guard)?;
            coerce(ctx, w, WTy::I32);
            ctx.emit(we::Instruction::If(we::BlockType::Empty));
            emit_red_thread_guarded(ctx, rest, body)?;
            ctx.emit(we::Instruction::End);
            Ok(())
        }
        None => emit_red_thread_guarded(ctx, rest, body),
    }
}

/// Emit nested `for` loops over the given iterators (the first is the
/// outermost), running `body` at the innermost point. An iterator is either an
/// Integer range or an array expression (`for x in v`, C's non-`RANGE` arm of
/// `daeExpReduction`). Relative branch depths make the nesting compose.
fn emit_red_nest(
    ctx: &mut FnCtx,
    iters: &[&metamodelica::Ref<DAE::ReductionIterator>],
    body: &mut dyn FnMut(&mut FnCtx) -> Result<()>,
) -> Result<()> {
    let Some((iter, rest)) = iters.split_first() else {
        return body(ctx);
    };
    let DAE::Exp::RANGE { start, step, stop, .. } = &*iter.exp else {
        return crate::CodegenWasmJitFunctions::unsupported("a reduction over a non-range iterator");
    };
    let prev = ctx.locals.get(iter.id.as_str()).cloned();
    let (it, step_l, stop_l) = emit_range_iter(ctx, &iter.id, start, step, stop)?;
    ctx.emit(we::Instruction::Block(we::BlockType::Empty));
    ctx.emit(we::Instruction::Loop(we::BlockType::Empty));
    emit_range_done(ctx, step, it, step_l, stop_l);
    ctx.emit(we::Instruction::BrIf(1));
    emit_red_guarded(ctx, iter, rest, body)?;
    ctx.emit(we::Instruction::LocalGet(it));
    ctx.emit(we::Instruction::LocalGet(step_l));
    ctx.emit(we::Instruction::I32Add);
    ctx.emit(we::Instruction::LocalSet(it));
    ctx.emit(we::Instruction::Br(0));
    ctx.emit(we::Instruction::End); // loop
    ctx.emit(we::Instruction::End); // block
    restore_local(ctx, &iter.id, prev);
    Ok(())
}

/// The inner levels of [`emit_red_nest`], run under this iterator's `guardExp`.
fn emit_red_guarded(
    ctx: &mut FnCtx,
    iter: &metamodelica::Ref<DAE::ReductionIterator>,
    rest: &[&metamodelica::Ref<DAE::ReductionIterator>],
    body: &mut dyn FnMut(&mut FnCtx) -> Result<()>,
) -> Result<()> {
    match &iter.guardExp {
        Some(guard) => {
            let w = compile_exp(ctx, guard)?;
            coerce(ctx, w, WTy::I32);
            ctx.emit(we::Instruction::If(we::BlockType::Empty));
            emit_red_nest(ctx, rest, body)?;
            ctx.emit(we::Instruction::End);
            Ok(())
        }
        None => emit_red_nest(ctx, rest, body),
    }
}

/// `max(0, (stop - start)/step + 1)`, in a fresh local, from locals holding a
/// range's start, step and stop.
fn emit_range_count_locals(ctx: &mut FnCtx, start: u32, step_l: u32, stop_l: u32) -> u32 {
    use we::Instruction as I;
    let cnt = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::LocalGet(stop_l));
    ctx.emit(I::LocalGet(start));
    ctx.emit(I::I32Sub);
    ctx.emit(I::LocalGet(step_l));
    ctx.emit(I::I32DivS);
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(cnt));
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalGet(cnt));
    ctx.emit(I::LocalGet(cnt));
    ctx.emit(I::I32Const(0));
    ctx.emit(I::I32LtS);
    ctx.emit(I::Select);
    ctx.emit(I::LocalSet(cnt));
    cnt
}

/// Lower an iterator reduction over Integer ranges or arrays. The folding forms
/// `sum/product/min/max(expr for i in A, j in B, ...)` (`foldExp` present) build
/// `acc = default; for i,j,... { acc = foldExp(acc, expr) }`, where `foldExp`
/// reads the accumulator (`resultName`) and per-iteration value (`foldName`) as
/// locals — so the same mechanism covers all four. Per-iterator `guardExp`s are
/// honored. A heap accumulator and the `array(...)` comprehension (`foldExp`
/// absent) decline.
pub(super) fn compile_reduction(
    ctx: &mut FnCtx,
    info: &DAE::ReductionInfo,
    expr: &DAE::Exp,
    iterators: &DAE::ReductionIterators,
) -> Result<WTy> {
    let iters: Vec<&metamodelica::Ref<DAE::ReductionIterator>> = (&**iterators).into_iter().collect();
    if iters.is_empty() {
        return Err("CodegenWasmJit: reduction with no iterators");
    }
    let thread = red_is_thread(info);

    if let Some(fold) = &info.foldExp {
        // Folding reduction. `info.exprType` is the accumulator type.
        let elem_sty = sig_ty(&info.exprType)?;
        if elem_sty.is_heap() {
            return crate::CodegenWasmJitFunctions::unsupported("a String, array or record reduction");
        }
        let elem_wty = elem_sty.wty();
        let Some(default) = &info.defaultValue else {
            return Err("CodegenWasmJit: reduction without a default value not supported");
        };
        let acc = ctx.alloc_temp(elem_wty);
        let foldval = ctx.alloc_temp(elem_wty);
        ctx.locals.insert(info.resultName.to_string(), (acc, elem_sty.clone()));
        ctx.locals
            .insert(info.foldName.to_string(), (foldval, elem_sty.clone()));
        emit_value_const(ctx, default, elem_wty)?;
        ctx.emit(we::Instruction::LocalSet(acc));
        emit_red_iteration(ctx, thread, &iters, &mut |ctx| {
            let w = compile_exp(ctx, expr)?;
            coerce(ctx, w, elem_wty);
            ctx.emit(we::Instruction::LocalSet(foldval));
            let fw = compile_exp(ctx, fold)?;
            coerce(ctx, fw, elem_wty);
            ctx.emit(we::Instruction::LocalSet(acc));
            Ok(())
        })?;
        ctx.emit(we::Instruction::LocalGet(acc));
        return Ok(elem_wty);
    }

    crate::CodegenWasmJitFunctions::unsupported("an array comprehension as a scalar")
}

/// The `pre(cr)` component reference: `cr` wrapped in a `$PRE` qualifier, as the
/// backend emits it. Reused for reading a variable's pre-value.
pub(crate) fn pre_cref(cr: &DAE::ComponentRef) -> metamodelica::Ref<DAE::ComponentRef> {
    use DAE::ComponentRef as C;
    let identType = match cr {
        C::CREF_IDENT { identType, .. } | C::CREF_QUAL { identType, .. } => identType.clone(),
        _ => crate::CodegenWasmJit::t_real(),
    };
    metamodelica::Ref::new(C::CREF_QUAL {
        ident: arcstr::literal!("$PRE"),
        identType,
        subscriptLst: metamodelica::nil(),
        componentRef: metamodelica::Ref::new(cr.clone()),
    })
}
