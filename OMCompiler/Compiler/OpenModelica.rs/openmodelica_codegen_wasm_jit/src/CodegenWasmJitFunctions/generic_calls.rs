//! The new backend's non-scalarized array equations: a `SimGenericCall` body
//! plus the iterators to run it over. C emits the body as `genericCall_<n>` and
//! calls it from the loops (`equation_generic_assign` of `CCodegen`); here it is
//! inlined, the way `SES_IFEQUATION` inlines its branches.

use metamodelica::Result;

use openmodelica_backend_types::BackendDAE;
use openmodelica_frontend_types::DAE;
use openmodelica_simcode_types::SimCode;
use wasm_encoder as we;

use super::*;

/// `SES_RESIZABLE_ASSIGN`: run call `call_index` over the equation's `iters`.
pub(crate) fn emit_resizable_assign(
    ctx: &mut FnCtx,
    call_index: i32,
    iters: &List<BackendDAE::SimIterator>,
) -> Result<()> {
    let call = lookup_call(ctx, call_index)?;
    let iters: Vec<&BackendDAE::SimIterator> = (&**iters).into_iter().collect();
    emit_loops(ctx, &iters, &mut |ctx, _| emit_call_body(ctx, &call))
}

/// `SES_GENERIC_ASSIGN`: run call `call_index` for each index in `scal_indices`.
pub(crate) fn emit_generic_assign(ctx: &mut FnCtx, call_index: i32, scal_indices: &List<i32>) -> Result<()> {
    let call = lookup_call(ctx, call_index)?;
    let indices: Vec<i32> = (&**scal_indices).into_iter().copied().collect();
    let iters: Vec<BackendDAE::SimIterator> = (&**call_iters(&call)).into_iter().cloned().collect();
    emit_index_list_loop(ctx, &iters, &indices, &mut |ctx, _| emit_call_body(ctx, &call))
}

/// `SES_ENTWINED_ASSIGN`: calls interleaved in `call_order`, each consuming its
/// own index list in turn. The order is constant, so C's switch unrolls.
pub(crate) fn emit_entwined_assign(
    ctx: &mut FnCtx,
    call_order: &List<i32>,
    single_calls: &List<metamodelica::Ref<SimCode::SimEqSystem>>,
    eq_index: &HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>>,
) -> Result<()> {
    use SimCode::SimEqSystem as E;
    let calls: Vec<metamodelica::Ref<SimCode::SimEqSystem>> = (&**single_calls).into_iter().cloned().collect();
    let mut consumed = vec![0usize; calls.len()];
    for slot in (&**call_order).into_iter() {
        let eq = calls
            .get(usize::try_from(*slot).map_err(|_| "CodegenWasmJit: negative entwined call index")?)
            .ok_or("CodegenWasmJit: entwined call order names a missing call")?;
        match &**eq {
            E::SES_GENERIC_ASSIGN {
                call_index,
                scal_indices,
                ..
            } => {
                let n = &mut consumed[*slot as usize];
                let idx = (&**scal_indices)
                    .into_iter()
                    .nth(*n)
                    .ok_or("CodegenWasmJit: entwined call order overruns its index list")?;
                *n += 1;
                let call = lookup_call(ctx, *call_index)?;
                let local = ctx.alloc_temp(WTy::I32);
                ctx.emit(we::Instruction::I32Const(*idx));
                ctx.emit(we::Instruction::LocalSet(local));
                emit_index_body(ctx, &call, local)?;
            }
            // No index list: a turn runs the whole equation.
            other => crate::CodegenWasmJit::lower_equation(ctx, other, eq_index)?,
        }
    }
    Ok(())
}

/// `SES_ENTWINED_ASSIGN` with a `direction`: `call_order` is one period `k` and
/// each call runs its equation's body for `i = direction * k + offset` if `i` is
/// within its bounds, like `equation_entwined_assign` of `CCodegen`. A scalar call
/// runs before or after the call of its period entry for one iteration value,
/// relative to the start (`position >= 0`) or stop of that entry's range.
pub(crate) fn emit_resizable_entwined_assign(
    ctx: &mut FnCtx,
    call_order: &List<i32>,
    single_calls: &List<metamodelica::Ref<SimCode::SimEqSystem>>,
    direction: i32,
    offsets: &List<i32>,
    shifts: (&List<i32>, &List<i32>),
    scalars: (&List<i32>, &List<i32>, &List<i32>, &List<bool>),
    eq_index: &HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>>,
) -> Result<()> {
    use SimCode::SimEqSystem as E;
    use we::Instruction as I;
    let start_shifts: Vec<i32> = (&**shifts.0).into_iter().copied().collect();
    let stop_shifts: Vec<i32> = (&**shifts.1).into_iter().copied().collect();
    let single_calls: Vec<metamodelica::Ref<SimCode::SimEqSystem>> = (&**single_calls).into_iter().cloned().collect();
    // per scalar call: single call, period entry, position and whether it runs after the entry
    let scalars: Vec<(usize, i32, i32, bool)> = (&**scalars.0)
        .into_iter()
        .zip((&**scalars.1).into_iter())
        .zip((&**scalars.2).into_iter().zip((&**scalars.3).into_iter()))
        .map(|((c, e), (p, a))| usize::try_from(*c).map(|c| (c, *e, *p, *a)))
        .collect::<std::result::Result<_, _>>()
        .map_err(|_| "CodegenWasmJit: negative entwined scalar call index")?;
    if scalars.iter().any(|(c, ..)| *c >= single_calls.len()) {
        return Err("CodegenWasmJit: entwined scalar call names a missing call");
    }
    // per loop call: its body, iterator name and the locals of its range and bounds
    let mut calls = Vec::new();
    for (c, eq) in single_calls.iter().enumerate() {
        if scalars.iter().any(|(sc, ..)| *sc == c) {
            calls.push(None);
            continue;
        }
        let E::SES_RESIZABLE_ASSIGN { call_index, iters, .. } = &**eq else {
            return Err("CodegenWasmJit: resizable entwined call is no resizable assignment");
        };
        let iters: Vec<&BackendDAE::SimIterator> = (&**iters).into_iter().collect();
        let [BackendDAE::SimIterator::SIM_ITERATOR_RANGE { name, start, stop, .. }] = iters.as_slice() else {
            return Err("CodegenWasmJit: resizable entwined call needs a single range iterator");
        };
        let s = ctx.alloc_temp(WTy::I32);
        let e = ctx.alloc_temp(WTy::I32);
        let lo = ctx.alloc_temp(WTy::I32);
        let hi = ctx.alloc_temp(WTy::I32);
        let w = compile_exp(ctx, start)?;
        coerce(ctx, w, WTy::I32);
        ctx.emit(I::LocalTee(s));
        ctx.emit(I::I32Const(
            *start_shifts
                .get(c)
                .ok_or("CodegenWasmJit: missing entwined start shift")?,
        ));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(lo));
        let w = compile_exp(ctx, stop)?;
        coerce(ctx, w, WTy::I32);
        ctx.emit(I::LocalTee(e));
        ctx.emit(I::I32Const(
            *stop_shifts
                .get(c)
                .ok_or("CodegenWasmJit: missing entwined stop shift")?,
        ));
        ctx.emit(I::I32Sub);
        ctx.emit(I::LocalSet(hi));
        calls.push(Some((lookup_call(ctx, *call_index)?, (*name).clone(), (s, e), lo, hi)));
    }
    let period: Vec<(usize, i32)> = (&**call_order)
        .into_iter()
        .zip((&**offsets).into_iter())
        .map(|(c, o)| usize::try_from(*c).map(|c| (c, *o)))
        .collect::<std::result::Result<_, _>>()
        .map_err(|_| "CodegenWasmJit: negative entwined call index")?;
    if period.iter().any(|(c, _)| calls.get(*c).map_or(true, Option::is_none)) {
        return Err("CodegenWasmJit: entwined call order names a missing call");
    }
    let loop_call = |c: usize| calls[c].as_ref().expect("checked above");

    // the periods k_lo..k_hi cover every iteration, the calls check their bounds
    let k_lo = ctx.alloc_temp(WTy::I32);
    let k_hi = ctx.alloc_temp(WTy::I32);
    let a = ctx.alloc_temp(WTy::I32);
    let b = ctx.alloc_temp(WTy::I32);
    let m = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::I32Const(i32::MAX));
    ctx.emit(I::LocalSet(k_lo));
    ctx.emit(I::I32Const(i32::MIN));
    ctx.emit(I::LocalSet(k_hi));
    for (c, o) in &period {
        let (_, _, _, lo, hi) = loop_call(*c);
        ctx.emit(I::LocalGet(*lo));
        ctx.emit(I::LocalGet(*hi));
        ctx.emit(I::I32LeS);
        ctx.emit(I::If(we::BlockType::Empty));
        for (bound, local) in [(*lo, a), (*hi, b)] {
            ctx.emit(I::LocalGet(bound));
            ctx.emit(I::I32Const(*o));
            ctx.emit(I::I32Sub);
            ctx.emit(I::I32Const(direction));
            ctx.emit(I::I32DivS);
            ctx.emit(I::LocalSet(local));
        }
        // k_lo = min(k_lo, min(a, b) - 1), k_hi = max(k_hi, max(a, b) + 1)
        for (target, less, delta) in [(k_lo, true, -1), (k_hi, false, 1)] {
            let cmp = || if less { I::I32LtS } else { I::I32GtS };
            ctx.emit(I::LocalGet(a));
            ctx.emit(I::LocalGet(b));
            ctx.emit(I::LocalGet(a));
            ctx.emit(I::LocalGet(b));
            ctx.emit(cmp());
            ctx.emit(I::Select);
            ctx.emit(I::I32Const(delta));
            ctx.emit(I::I32Add);
            ctx.emit(I::LocalSet(m));
            ctx.emit(I::LocalGet(m));
            ctx.emit(I::LocalGet(target));
            ctx.emit(I::LocalGet(m));
            ctx.emit(I::LocalGet(target));
            ctx.emit(cmp());
            ctx.emit(I::Select);
            ctx.emit(I::LocalSet(target));
        }
        ctx.emit(I::End);
    }

    let k = k_lo;
    let it = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::Block(we::BlockType::Empty));
    ctx.emit(I::Loop(we::BlockType::Empty));
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::LocalGet(k_hi));
    ctx.emit(I::I32GtS);
    ctx.emit(I::BrIf(1));
    for (r, (c, o)) in period.iter().enumerate() {
        let (call, name, (s, e), lo, hi) = loop_call(*c);
        ctx.emit(I::LocalGet(k));
        ctx.emit(I::I32Const(direction));
        ctx.emit(I::I32Mul);
        ctx.emit(I::I32Const(*o));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalTee(it));
        ctx.emit(I::LocalGet(*lo));
        ctx.emit(I::I32GeS);
        ctx.emit(I::LocalGet(it));
        ctx.emit(I::LocalGet(*hi));
        ctx.emit(I::I32LeS);
        ctx.emit(I::I32And);
        ctx.emit(I::If(we::BlockType::Empty));
        for after in [false, true] {
            if after {
                let bound = bind_iter(ctx, name, it, SigTy::Int)?;
                emit_call_body(ctx, call)?;
                unbind_iter(ctx, bound);
            }
            for (sc, entry, position, sc_after) in &scalars {
                if *entry != r as i32 || *sc_after != after {
                    continue;
                }
                // i_ == s + position or i_ == e + position + 1
                ctx.emit(I::LocalGet(it));
                if *position < 0 {
                    ctx.emit(I::LocalGet(*e));
                    ctx.emit(I::I32Const(*position + 1));
                } else {
                    ctx.emit(I::LocalGet(*s));
                    ctx.emit(I::I32Const(*position));
                }
                ctx.emit(I::I32Add);
                ctx.emit(I::I32Eq);
                ctx.emit(I::If(we::BlockType::Empty));
                crate::CodegenWasmJit::lower_equation(ctx, &single_calls[*sc], eq_index)?;
                ctx.emit(I::End);
            }
        }
        ctx.emit(I::End);
    }
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(k));
    ctx.emit(I::Br(0));
    ctx.emit(I::End); // loop
    ctx.emit(I::End); // block
    Ok(())
}

fn lookup_call(ctx: &FnCtx, call_index: i32) -> Result<SimCode::SimGenericCall> {
    ctx.sim()?
        .generic_calls
        .get(&call_index)
        .cloned()
        .ok_or("CodegenWasmJit: for-equation names an unknown generic call")
}

fn emit_index_body(ctx: &mut FnCtx, call: &SimCode::SimGenericCall, idx: u32) -> Result<()> {
    let iters: Vec<BackendDAE::SimIterator> = (&**call_iters(call)).into_iter().cloned().collect();
    emit_decoded_iters(ctx, &iters, idx, &mut |ctx| emit_call_body(ctx, call))
}

/// C's `genericIterator`: recover each iterator from `idx` by mixed-radix
/// division (first listed iterator least significant), then run `body`.
pub(crate) fn emit_decoded_iters(
    ctx: &mut FnCtx,
    iters: &[BackendDAE::SimIterator],
    idx: u32,
    body: &mut dyn FnMut(&mut FnCtx) -> Result<()>,
) -> Result<()> {
    use we::Instruction as I;
    let tmp = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::LocalGet(idx));
    ctx.emit(I::LocalSet(tmp));
    let mut bounds = Vec::new();
    for iter in iters {
        let it = ctx.alloc_temp(WTy::I32);
        let (name, size) = match iter {
            BackendDAE::SimIterator::SIM_ITERATOR_RANGE {
                name,
                start,
                step,
                size,
                ..
            } => {
                // it = step * (tmp % size) + start
                let w = compile_exp(ctx, step)?;
                coerce(ctx, w, WTy::I32);
                ctx.emit(I::LocalGet(tmp));
                let w = compile_exp(ctx, size)?;
                coerce(ctx, w, WTy::I32);
                ctx.emit(I::I32RemS);
                ctx.emit(I::I32Mul);
                let w = compile_exp(ctx, start)?;
                coerce(ctx, w, WTy::I32);
                ctx.emit(I::I32Add);
                ctx.emit(I::LocalSet(it));
                (name, size.clone())
            }
            BackendDAE::SimIterator::SIM_ITERATOR_LIST {
                name,
                lst: values,
                size,
                ..
            } => {
                let table = emit_const_int_table(ctx, &int_list(values))?;
                ctx.emit(I::LocalGet(table));
                ctx.emit(I::LocalGet(tmp));
                ctx.emit(I::I32Const(*size));
                ctx.emit(I::I32RemS);
                ctx.emit(I::I32Const(4));
                ctx.emit(I::I32Mul);
                ctx.emit(I::I32Add);
                ctx.emit(I::I32Load(mem_arg(0, 2)));
                ctx.emit(I::LocalSet(it));
                (name, metamodelica::Ref::new(DAE::Exp::ICONST { integer: *size }))
            }
        };
        ctx.emit(I::LocalGet(tmp));
        let w = compile_exp(ctx, &size)?;
        coerce(ctx, w, WTy::I32);
        ctx.emit(I::I32DivS);
        ctx.emit(I::LocalSet(tmp));
        bounds.push(bind_iter(ctx, name, it, SigTy::Int)?);
        bounds.extend(emit_sub_iters(ctx, iter_sub_iter(iter), it)?);
    }
    body(ctx)?;
    for b in bounds.into_iter().rev() {
        unbind_iter(ctx, b);
    }
    Ok(())
}

/// C's `for(i_ …) { tmp = idx_lst[i_]; … }`: [`emit_decoded_iters`] per index in
/// `scal_indices`, with `body` handed the local holding the position `i_`.
pub(crate) fn emit_index_list_loop(
    ctx: &mut FnCtx,
    iters: &[BackendDAE::SimIterator],
    scal_indices: &[i32],
    body: &mut dyn FnMut(&mut FnCtx, u32) -> Result<()>,
) -> Result<()> {
    use we::Instruction as I;
    if scal_indices.is_empty() {
        return Ok(());
    }
    let table = emit_const_int_table(ctx, scal_indices)?;
    let k = ctx.alloc_temp(WTy::I32);
    let idx = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(k));
    ctx.emit(I::Block(we::BlockType::Empty));
    ctx.emit(I::Loop(we::BlockType::Empty));
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::I32Const(scal_indices.len() as i32));
    ctx.emit(I::I32GeS);
    ctx.emit(I::BrIf(1));
    ctx.emit(I::LocalGet(table));
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::I32Const(4));
    ctx.emit(I::I32Mul);
    ctx.emit(I::I32Add);
    ctx.emit(I::I32Load(mem_arg(0, 2)));
    ctx.emit(I::LocalSet(idx));
    emit_decoded_iters(ctx, iters, idx, &mut |ctx| body(ctx, k))?;
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(k));
    ctx.emit(I::Br(0));
    ctx.emit(I::End); // loop
    ctx.emit(I::End); // block
    Ok(())
}

/// A constant `Integer[:]` table as a module-wide object; leaves its element-data
/// address in a fresh local.
fn emit_const_int_table(ctx: &mut FnCtx, values: &[i32]) -> Result<u32> {
    {
        let table = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(Op::CConst(
            values.iter().flat_map(|v| v.to_ne_bytes()).collect::<Vec<u8>>().into(),
        ));
        ctx.emit(we::Instruction::LocalSet(table));
        return Ok(table);
    }
}

fn int_list(values: &List<i32>) -> Vec<i32> {
    (&**values).into_iter().copied().collect()
}

fn call_iters(call: &SimCode::SimGenericCall) -> &List<BackendDAE::SimIterator> {
    use SimCode::SimGenericCall as G;
    match call {
        G::SINGLE_GENERIC_CALL { iters, .. }
        | G::IF_GENERIC_CALL { iters, .. }
        | G::WHEN_GENERIC_CALL { iters, .. } => iters,
    }
}

type SubIters = List<(
    metamodelica::Ref<DAE::ComponentRef>,
    metamodelica::Array<metamodelica::Ref<DAE::Exp>>,
)>;

fn iter_sub_iter(iter: &BackendDAE::SimIterator) -> &SubIters {
    use BackendDAE::SimIterator as S;
    match iter {
        S::SIM_ITERATOR_RANGE { sub_iter, .. } | S::SIM_ITERATOR_LIST { sub_iter, .. } => sub_iter,
    }
}

/// The iteration of one loop of [`emit_loops`].
#[derive(Clone, Copy)]
pub(crate) enum LoopPosition {
    Range { it: u32, start: u32, step: u32 },
    List { counter: u32 },
}

impl LoopPosition {
    /// C's `forIteratorBody`: the zero-based iteration.
    pub(crate) fn emit(self, ctx: &mut FnCtx) {
        use we::Instruction as I;
        match self {
            LoopPosition::Range { it, start, step } => {
                ctx.emit(I::LocalGet(it));
                ctx.emit(I::LocalGet(start));
                ctx.emit(I::I32Sub);
                ctx.emit(I::LocalGet(step));
                ctx.emit(I::I32DivS);
            }
            LoopPosition::List { counter } => ctx.emit(I::LocalGet(counter)),
        }
    }
}

type LoopBody<'a> = dyn FnMut(&mut FnCtx, &[LoopPosition]) -> Result<()> + 'a;

/// C's `forIterator`: nested loops over `iters`, outermost first.
/// C's `forIteratorBody` chain in the body of [`emit_loops`]: the zero-based
/// position of the iteration, the first iterator the fastest, in a new local.
pub(crate) fn emit_flat_position(
    ctx: &mut FnCtx,
    iters: &[&BackendDAE::SimIterator],
    positions: &[LoopPosition],
) -> Result<u32> {
    use we::Instruction as I;
    let tmp = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(tmp));
    for (iter, position) in iters.iter().zip(positions).rev() {
        position.emit(ctx);
        emit_iter_size(ctx, iter)?;
        ctx.emit(I::LocalGet(tmp));
        ctx.emit(I::I32Mul);
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(tmp));
    }
    Ok(tmp)
}

/// The number of iterations of `iter`.
pub(crate) fn emit_iter_size(ctx: &mut FnCtx, iter: &BackendDAE::SimIterator) -> Result<()> {
    match iter {
        BackendDAE::SimIterator::SIM_ITERATOR_RANGE { size, .. } => {
            let w = compile_exp(ctx, size)?;
            coerce(ctx, w, WTy::I32);
        }
        BackendDAE::SimIterator::SIM_ITERATOR_LIST { size, .. } => ctx.emit(we::Instruction::I32Const(*size)),
    }
    Ok(())
}

pub(crate) fn emit_loops(ctx: &mut FnCtx, iters: &[&BackendDAE::SimIterator], body: &mut LoopBody) -> Result<()> {
    emit_loops_at(ctx, iters, &mut Vec::new(), body)
}

fn emit_loops_at(
    ctx: &mut FnCtx,
    iters: &[&BackendDAE::SimIterator],
    positions: &mut Vec<LoopPosition>,
    body: &mut LoopBody,
) -> Result<()> {
    use we::Instruction as I;
    let Some((iter, rest)) = iters.split_first() else {
        return body(ctx, positions);
    };
    let BackendDAE::SimIterator::SIM_ITERATOR_RANGE {
        name,
        start,
        step,
        stop,
        sub_iter,
        ..
    } = iter
    else {
        return emit_list_loop(ctx, iter, rest, positions, body);
    };
    let it = ctx.alloc_temp(WTy::I32);
    let start_l = ctx.alloc_temp(WTy::I32);
    let step_l = ctx.alloc_temp(WTy::I32);
    let stop_l = ctx.alloc_temp(WTy::I32);
    let w = compile_exp(ctx, start)?;
    coerce(ctx, w, WTy::I32);
    ctx.emit(I::LocalTee(start_l));
    ctx.emit(I::LocalSet(it));
    let w = compile_exp(ctx, step)?;
    coerce(ctx, w, WTy::I32);
    ctx.emit(I::LocalSet(step_l));
    let w = compile_exp(ctx, stop)?;
    coerce(ctx, w, WTy::I32);
    ctx.emit(I::LocalSet(stop_l));

    let bound = bind_iter(ctx, name, it, SigTy::Int)?;
    ctx.emit(I::Block(we::BlockType::Empty));
    ctx.emit(I::Loop(we::BlockType::Empty));
    emit_in_range(ctx, it, step_l, stop_l);
    ctx.emit(I::I32Eqz);
    ctx.emit(I::BrIf(1));
    let sub_bounds = emit_sub_iters(ctx, sub_iter, it)?;
    positions.push(LoopPosition::Range {
        it,
        start: start_l,
        step: step_l,
    });
    emit_loops_at(ctx, rest, positions, body)?;
    positions.pop();
    for b in sub_bounds.into_iter().rev() {
        unbind_iter(ctx, b);
    }
    ctx.emit(I::LocalGet(it));
    ctx.emit(I::LocalGet(step_l));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(it));
    ctx.emit(I::Br(0));
    ctx.emit(I::End); // loop
    ctx.emit(I::End); // block
    unbind_iter(ctx, bound);
    Ok(())
}

/// The index-list arm of [`emit_loops`]: `for (k = 0; k < size; k++) it = lst[k]`.
fn emit_list_loop(
    ctx: &mut FnCtx,
    iter: &BackendDAE::SimIterator,
    rest: &[&BackendDAE::SimIterator],
    positions: &mut Vec<LoopPosition>,
    body: &mut LoopBody,
) -> Result<()> {
    use we::Instruction as I;
    let BackendDAE::SimIterator::SIM_ITERATOR_LIST {
        name,
        lst: values,
        size,
        sub_iter,
    } = iter
    else {
        return Err("CodegenWasmJit: for-equation iterator is neither a range nor a list");
    };
    let table = emit_const_int_table(ctx, &int_list(values))?;
    let k = ctx.alloc_temp(WTy::I32);
    let it = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(k));
    let bound = bind_iter(ctx, name, it, SigTy::Int)?;
    ctx.emit(I::Block(we::BlockType::Empty));
    ctx.emit(I::Loop(we::BlockType::Empty));
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::I32Const(*size));
    ctx.emit(I::I32GeS);
    ctx.emit(I::BrIf(1));
    ctx.emit(I::LocalGet(table));
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::I32Const(4));
    ctx.emit(I::I32Mul);
    ctx.emit(I::I32Add);
    ctx.emit(I::I32Load(mem_arg(0, 2)));
    ctx.emit(I::LocalSet(it));
    // C indexes a list iterator's dependent tables by the counter + 1.
    let counter = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(counter));
    let sub_bounds = emit_sub_iters(ctx, sub_iter, counter)?;
    positions.push(LoopPosition::List { counter: k });
    emit_loops_at(ctx, rest, positions, body)?;
    positions.pop();
    for b in sub_bounds.into_iter().rev() {
        unbind_iter(ctx, b);
    }
    ctx.emit(I::LocalGet(k));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(k));
    ctx.emit(I::Br(0));
    ctx.emit(I::End); // loop
    ctx.emit(I::End); // block
    unbind_iter(ctx, bound);
    Ok(())
}

/// `step > 0 ? it <= stop : it >= stop`, so that a range like 2:1 is empty.
fn emit_in_range(ctx: &mut FnCtx, it: u32, step_l: u32, stop_l: u32) {
    use we::Instruction as I;
    ctx.emit(I::LocalGet(it));
    ctx.emit(I::LocalGet(stop_l));
    ctx.emit(I::I32LeS);
    ctx.emit(I::LocalGet(it));
    ctx.emit(I::LocalGet(stop_l));
    ctx.emit(I::I32GeS);
    ctx.emit(I::LocalGet(step_l));
    ctx.emit(I::I32Const(0));
    ctx.emit(I::I32GtS);
    ctx.emit(I::Select);
}

/// C's `subIterator`: `name = name_arr[parent - 1]`.
fn emit_sub_iters(
    ctx: &mut FnCtx,
    sub_iter: &List<(
        metamodelica::Ref<DAE::ComponentRef>,
        metamodelica::Array<metamodelica::Ref<DAE::Exp>>,
    )>,
    parent: u32,
) -> Result<Vec<IterBinding>> {
    use we::Instruction as I;
    let mut bounds = Vec::new();
    for (name, range) in &**sub_iter {
        let elems: Vec<metamodelica::Ref<DAE::Exp>> = range.borrow().clone();
        if elems.is_empty() {
            return Err("CodegenWasmJit: dependent for-equation iterator over an empty range");
        }
        let ty = exp_sigty(&elems[0])?;
        let wty = ty.wty();
        let local = ctx.alloc_temp(wty);
        // Constant table: select with a chain of `if`s rather than
        // materializing it.
        for (k, exp) in elems.iter().enumerate() {
            let w = compile_exp(ctx, exp)?;
            coerce(ctx, w, wty);
            ctx.emit(I::LocalSet(local));
            if k + 1 == elems.len() {
                break;
            }
            ctx.emit(I::LocalGet(parent));
            ctx.emit(I::I32Const(k as i32 + 1));
            ctx.emit(I::I32Ne);
            ctx.emit(I::If(we::BlockType::Empty));
        }
        for _ in 0..elems.len() - 1 {
            ctx.emit(I::End);
        }
        bounds.push(bind_iter(ctx, name, local, ty)?);
    }
    Ok(bounds)
}

/// An iterator bound as a wasm local, with whatever binding it displaced.
struct IterBinding {
    ident: String,
    prev: Option<(u32, SigTy)>,
}

/// Bind `name` to `local`, shadowing a model variable of the same name.
fn bind_iter(ctx: &mut FnCtx, name: &DAE::ComponentRef, local: u32, ty: SigTy) -> Result<IterBinding> {
    let ident = cref_ident(name)?;
    let prev = ctx.locals.insert(ident.clone(), (local, ty));
    Ok(IterBinding { ident, prev })
}

fn unbind_iter(ctx: &mut FnCtx, b: IterBinding) {
    match b.prev {
        Some(p) => {
            ctx.locals.insert(b.ident, p);
        }
        None => {
            ctx.locals.remove(&b.ident);
        }
    }
}

/// The shared loop body: C's `genericCallBodies`.
fn emit_call_body(ctx: &mut FnCtx, call: &SimCode::SimGenericCall) -> Result<()> {
    use SimCode::SimGenericCall as G;
    match call {
        G::SINGLE_GENERIC_CALL { lhs, rhs, .. } => ctx.sim_assign(lhs, rhs),
        G::IF_GENERIC_CALL { branches, .. } | G::WHEN_GENERIC_CALL { branches, .. } => emit_branches(ctx, branches),
    }
}

/// C's `genericBranch` chain; a branch with no condition is the trailing `else`.
fn emit_branches(ctx: &mut FnCtx, branches: &List<SimCode::SimBranch>) -> Result<()> {
    use SimCode::SimBranch as B;
    let mut depth = 0;
    for branch in &**branches {
        let cond = match branch {
            B::SIM_BRANCH { condition, .. } | B::SIM_BRANCH_STMT { condition, .. } => condition,
        };
        if let Some(c) = cond {
            ctx.sim_if_cond(c)?;
        }
        match branch {
            B::SIM_BRANCH { body, .. } => {
                for (lhs, rhs) in &**body {
                    ctx.sim_assign(lhs, rhs)?;
                }
            }
            B::SIM_BRANCH_STMT { body, .. } => ctx.sim_stmts(body)?,
        }
        if cond.is_none() {
            break;
        }
        ctx.sim_else();
        depth += 1;
    }
    for _ in 0..depth {
        ctx.sim_end_block();
    }
    Ok(())
}
