//! `initialResizableAnalyticJacobian<M>` of a model with resizable arrays: the
//! sparsity pattern from its symbolic rows ([`SymPattern`]) with the sizes of
//! the run, as [`SymPattern::expand`] makes it.

use super::native::{Job, State, Work};
use super::*;
use crate::CodegenWasmJitFunctions::c_layout::{c_offset, c_size, ptr_size};
use crate::CodegenWasmJitFunctions::{CFn, Op, VTy, mem_arg};
use openmodelica_sim_meta::sym_sparsity::{Affine, SymPattern, SymRef, SymRow, SymSub, SymVar};
use we::Instruction as I;

/// A call of the C function `name`.
fn c_call(name: &'static str, params: &'static [VTy], result: Option<VTy>) -> Op {
    Op::CCall(Arc::new(CFn {
        name: name.into(),
        params: params.into(),
        result,
        agg: None,
    }))
}

/// `initJacobian(jacobian, n, n, tmp_vars, NULL, column, constantEqns, NULL,
/// FALSE)`, the pairs of `pat`, then `jacobian->sparsePattern` and its coloring.
/// The pairs of a pattern: from its symbolic rows, or known at compile time
/// with the numbers of columns and rows.
pub(super) enum Pairs<'a> {
    Sym(&'a SymPattern),
    Fixed(Vec<(u32, u32)>, u32, u32),
}

pub(super) fn init_job(
    state: &State,
    name: String,
    source: Pairs,
    tmp_vars: &Sz,
    (column, constant): (Option<String>, Option<String>),
) -> Result<Work> {
    use crate::CodegenWasmJitFunctions::c_data::abi;
    let mut ctx = FnCtx::new_native_params(state.sim.clone(), 3);
    let (n, rows) = (ctx.alloc_temp(WTy::I32), ctx.alloc_temp(WTy::I32));
    match &source {
        Pairs::Sym(pat) => {
            ctx.emit_size(&pat.n)?;
            ctx.emit(I::LocalTee(n));
            ctx.emit(I::LocalSet(rows));
        }
        Pairs::Fixed(_, cols, r) => {
            ctx.emit(I::I32Const(*cols as i32));
            ctx.emit(I::LocalSet(n));
            ctx.emit(I::I32Const(*r as i32));
            ctx.emit(I::LocalSet(rows));
        }
    }
    ctx.emit(I::LocalGet(2));
    ctx.emit(I::LocalGet(n));
    ctx.emit(I::LocalGet(rows));
    ctx.emit_size(tmp_vars)?;
    ctx.emit(Op::CSize(0));
    for f in [column, constant] {
        match f {
            Some(f) => ctx.emit(Op::CFnAddr(Arc::new(CFn {
                name: f.into(),
                params: vec![VTy::Ptr; 4].into(),
                result: Some(VTy::I32),
                agg: None,
            }))),
            None => ctx.emit(Op::CSize(0)),
        }
    }
    ctx.emit(Op::CSize(0));
    ctx.emit(I::I32Const(0));
    const INIT: &[VTy] = &[
        VTy::Ptr,
        VTy::I32,
        VTy::I32,
        VTy::I32,
        VTy::Ptr,
        VTy::Ptr,
        VTy::Ptr,
        VTy::Ptr,
        VTy::I32,
    ];
    ctx.emit(c_call("initJacobian", INIT, None));
    let pairs = ctx.alloc_temp(VTy::Ptr);
    let size = c_size::<abi::SPARSE_PAIRS>() as u32;
    ctx.emit(Op::CScratch(size));
    ctx.emit(I::LocalSet(pairs));
    for word in 0..size / ptr_size() {
        ctx.emit(I::LocalGet(pairs));
        ctx.emit(Op::CSize(0));
        ctx.emit(Op::PtrStore(ptr_size() * word));
    }
    match source {
        Pairs::Sym(pat) => emit_pairs(&mut ctx, pat, pairs, n)?,
        Pairs::Fixed(list, ..) => {
            for (c, r) in list {
                ctx.emit(I::LocalGet(pairs));
                ctx.emit(I::I32Const(c as i32));
                ctx.emit(I::I32Const(r as i32));
                ctx.emit(c_call("addSparsePair", &[VTy::Ptr, VTy::I32, VTy::I32], None));
            }
        }
    }
    let sp = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(pairs));
    ctx.emit(I::LocalGet(n));
    ctx.emit(c_call("sparsePatternFromPairs", &[VTy::Ptr, VTy::I32], Some(VTy::Ptr)));
    ctx.emit(I::LocalSet(sp));
    ctx.emit(I::LocalGet(2));
    ctx.emit(I::LocalGet(sp));
    ctx.emit(Op::PtrStore(c_offset!(abi::JACOBIAN, sparsePattern) as u32));
    ctx.emit(I::LocalGet(sp));
    ctx.emit(I::LocalGet(rows));
    ctx.emit(I::LocalGet(n));
    ctx.emit(c_call("computeColumnColoring", &[VTy::Ptr, VTy::I32, VTy::I32], None));
    ctx.emit(I::I32Const(0));
    let (locals, ops) = ctx.finish_native();
    Ok(Work::Function(Job {
        name,
        params: vec![VTy::Ptr; 3],
        result: Some(VTy::I32),
        locals,
        ops,
        agg: None,
    }))
}

/// The subscripts of a dimension once the iterators are bound.
enum Pos {
    All,
    One(u32),
    Slice { v: u32, step: i64, stop: u32 },
}

/// A row or column variable with its subscripts: locals of its base and
/// dimensions, and what each dimension takes.
struct Bound {
    base: u32,
    dims: Vec<(u32, Pos)>,
}

impl Bound {
    fn whole_1d(&self) -> bool {
        self.dims.len() == 1 && matches!(self.dims[0].1, Pos::All)
    }

    fn all(&self) -> bool {
        self.dims.iter().all(|(_, p)| matches!(p, Pos::All))
    }
}

/// `addSparsePair(pairs, c, r)` for the entries of `pat`, `r < n` and `c < n`.
/// With algebraic loops, as C's `initialResizableAnalyticJacobian`: the entries
/// of the virtual variables from `n` on, replaced by `resolveLoopPairs`.
fn emit_pairs(ctx: &mut FnCtx, pat: &SymPattern, pairs: u32, n: u32) -> Result<()> {
    if pat.loops.is_empty() {
        for row in &pat.rows {
            emit_row(ctx, pat, row, pairs, n)?;
        }
        return Ok(());
    }
    let (n_virt, bound, k) = (
        local_of(ctx, &pat.n_virt)?,
        ctx.alloc_temp(WTy::I32),
        ctx.alloc_temp(WTy::I32),
    );
    ctx.emit(I::LocalGet(n));
    ctx.emit(I::LocalGet(n_virt));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(bound));
    // `vloop`: the loop of each virtual variable, -1 for none.
    let vloop = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(Op::CSize(1));
    ctx.emit(Op::CSize(0));
    ctx.emit(I::LocalGet(n_virt));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::LocalGet(n_virt));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32GtS);
    ctx.emit(I::Select);
    ctx.emit(Op::PtrIndex(4));
    ctx.emit(Op::CCall(Arc::new(CFn::runtime(
        "calloc",
        &[VTy::Ptr, VTy::Ptr],
        Some(VTy::Ptr),
    ))));
    ctx.emit(I::LocalSet(vloop));
    let mark = |ctx: &mut FnCtx, from: u32, end: u32, loop_: i32| {
        ctx.emit(I::LocalGet(from));
        ctx.emit(I::LocalSet(k));
        emit_loop(ctx, k, end, |ctx| {
            ctx.emit(I::LocalGet(vloop));
            ctx.emit(I::LocalGet(k));
            ctx.emit(Op::PtrIndex(4));
            ctx.emit(I::I32Const(loop_));
            ctx.emit(I::I32Store(mem_arg(0, 2)));
            Ok(())
        })
    };
    let zero = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(zero));
    mark(ctx, zero, n_virt, -1)?;
    for (index, members) in pat.loops.iter().enumerate() {
        let mut elements = false;
        for row in members {
            match (row.iters.is_empty(), row.solved.as_slice()) {
                (true, [sc]) if sc.subs.is_empty() => {
                    // A whole variable of the loop.
                    let var = pat
                        .rows_vars
                        .get(sc.var as usize)
                        .ok_or("CodegenNative: a loop names an unknown variable (internal error)")?;
                    let (from, end) = (local_of(ctx, &var.base)?, ctx.alloc_temp(WTy::I32));
                    ctx.emit(I::LocalGet(from));
                    ctx.emit(I::LocalGet(n));
                    ctx.emit(I::I32Sub);
                    ctx.emit(I::LocalTee(from));
                    ctx.emit_size(&var.dims.iter().fold(Sz::lit(1), |a, d| a * d.clone()))?;
                    ctx.emit(I::I32Add);
                    ctx.emit(I::LocalSet(end));
                    mark(ctx, from, end, index as i32)?;
                }
                _ => {
                    emit_row(ctx, pat, row, pairs, bound)?;
                    elements = true;
                }
            }
        }
        if elements {
            ctx.emit(I::LocalGet(pairs));
            ctx.emit(I::LocalGet(n));
            ctx.emit(I::LocalGet(n_virt));
            ctx.emit(I::LocalGet(vloop));
            ctx.emit(I::I32Const(index as i32));
            ctx.emit(c_call(
                "markLoopPairs",
                &[VTy::Ptr, VTy::I32, VTy::I32, VTy::Ptr, VTy::I32],
                None,
            ));
        }
    }
    for row in &pat.rows {
        emit_row(ctx, pat, row, pairs, bound)?;
    }
    ctx.emit(I::LocalGet(pairs));
    for v in [n, n, n, n_virt] {
        ctx.emit(I::LocalGet(v));
    }
    ctx.emit(I::LocalGet(vloop));
    ctx.emit(c_call(
        "resolveLoopPairs",
        &[VTy::Ptr, VTy::I32, VTy::I32, VTy::I32, VTy::I32, VTy::Ptr],
        None,
    ));
    ctx.emit(I::LocalGet(vloop));
    ctx.emit(Op::CCall(Arc::new(CFn::runtime("free", &[VTy::Ptr], None))));
    Ok(())
}

/// The entries of one row of `pat`, `r < n` and `c < n`.
fn emit_row(ctx: &mut FnCtx, pat: &SymPattern, row: &SymRow, pairs: u32, n: u32) -> Result<()> {
    let flat = ctx.alloc_temp(WTy::I32);
    let total = ctx.alloc_temp(WTy::I32);
    {
        let sizes: Vec<u32> = row
            .iters
            .iter()
            .map(|it| local_of(ctx, &it.size))
            .collect::<Result<_>>()?;
        let vals: Vec<u32> = row.iters.iter().map(|_| ctx.alloc_temp(WTy::I32)).collect();
        // The iterators run over `flat`, the first one fastest.
        ctx.emit(I::I32Const(1));
        for s in &sizes {
            ctx.emit(I::LocalGet(*s));
            ctx.emit(I::I32Const(0));
            ctx.emit(I::LocalGet(*s));
            ctx.emit(I::I32Const(0));
            ctx.emit(I::I32GtS);
            ctx.emit(I::Select);
            ctx.emit(I::I32Mul);
        }
        ctx.emit(I::LocalSet(total));
        ctx.emit(I::I32Const(0));
        ctx.emit(I::LocalSet(flat));
        emit_loop(ctx, flat, total, |ctx| {
            let rest = ctx.alloc_temp(WTy::I32);
            ctx.emit(I::LocalGet(flat));
            ctx.emit(I::LocalSet(rest));
            for ((it, s), v) in row.iters.iter().zip(&sizes).zip(&vals) {
                ctx.emit_size(&it.start)?;
                ctx.emit(I::LocalGet(rest));
                ctx.emit(I::LocalGet(*s));
                ctx.emit(I::I32RemU);
                ctx.emit(I::I32Const(it.step as i32));
                ctx.emit(I::I32Mul);
                ctx.emit(I::I32Add);
                ctx.emit(I::LocalSet(*v));
                ctx.emit(I::LocalGet(rest));
                ctx.emit(I::LocalGet(*s));
                ctx.emit(I::I32DivU);
                ctx.emit(I::LocalSet(rest));
            }
            for sc in &row.solved {
                let sc = bind(ctx, sc, &pat.rows_vars, &vals)?;
                let iter_row = !row.iters.is_empty() && !sc.dims.is_empty() && sc.all();
                let whole_2d = sc.dims.len() == 2 && sc.all();
                let pairs_regular = sc.whole_1d() || (iter_row && !whole_2d);
                for (seed, may_pair) in &row.deps {
                    let seed = bind(ctx, seed, &pat.cols_vars, &vals)?;
                    if *may_pair && seed.whole_1d() && pairs_regular {
                        match row.iters.is_empty() {
                            true => {
                                let (k, end) = (ctx.alloc_temp(WTy::I32), sc.dims[0].0);
                                ctx.emit(I::I32Const(0));
                                ctx.emit(I::LocalSet(k));
                                emit_loop(ctx, k, end, |ctx| {
                                    emit_add(ctx, pairs, n, (sc.base, k), (seed.base, k));
                                    Ok(())
                                })?;
                            }
                            false => emit_add(ctx, pairs, n, (sc.base, flat), (seed.base, flat)),
                        }
                        continue;
                    }
                    emit_offsets(ctx, &seed, &mut |ctx, c| {
                        if iter_row {
                            emit_add(ctx, pairs, n, (sc.base, flat), (seed.base, c));
                            return Ok(());
                        }
                        emit_offsets(ctx, &sc, &mut |ctx, r| {
                            emit_add(ctx, pairs, n, (sc.base, r), (seed.base, c));
                            Ok(())
                        })
                    })?;
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// A local holding the value of `v`.
fn local_of(ctx: &mut FnCtx, v: &Sz) -> Result<u32> {
    let l = ctx.alloc_temp(WTy::I32);
    ctx.emit_size(v)?;
    ctx.emit(I::LocalSet(l));
    Ok(l)
}

/// `while (i < end) { body; i++; }` with `i` set before.
fn emit_loop(ctx: &mut FnCtx, i: u32, end: u32, body: impl FnOnce(&mut FnCtx) -> Result<()>) -> Result<()> {
    ctx.emit(I::Block(we::BlockType::Empty));
    ctx.emit(I::Loop(we::BlockType::Empty));
    ctx.emit(I::LocalGet(i));
    ctx.emit(I::LocalGet(end));
    ctx.emit(I::I32GeS);
    ctx.emit(I::BrIf(1));
    body(ctx)?;
    ctx.emit(I::LocalGet(i));
    ctx.emit(I::I32Const(1));
    ctx.emit(I::I32Add);
    ctx.emit(I::LocalSet(i));
    ctx.emit(I::Br(0));
    ctx.emit(I::End);
    ctx.emit(I::End);
    Ok(())
}

/// `addSparsePair(pairs, c_base + c, r_base + r)` when both are below `n`.
fn emit_add(ctx: &mut FnCtx, pairs: u32, n: u32, (r_base, r): (u32, u32), (c_base, c): (u32, u32)) {
    let (row, col) = (ctx.alloc_temp(WTy::I32), ctx.alloc_temp(WTy::I32));
    for (dst, base, off) in [(row, r_base, r), (col, c_base, c)] {
        ctx.emit(I::LocalGet(base));
        ctx.emit(I::LocalGet(off));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(dst));
    }
    ctx.emit(I::LocalGet(row));
    ctx.emit(I::LocalGet(n));
    ctx.emit(I::I32LtU);
    ctx.emit(I::LocalGet(col));
    ctx.emit(I::LocalGet(n));
    ctx.emit(I::I32LtU);
    ctx.emit(I::I32And);
    ctx.emit(I::If(we::BlockType::Empty));
    ctx.emit(I::LocalGet(pairs));
    ctx.emit(I::LocalGet(col));
    ctx.emit(I::LocalGet(row));
    ctx.emit(c_call("addSparsePair", &[VTy::Ptr, VTy::I32, VTy::I32], None));
    ctx.emit(I::End);
}

/// `a` with the iterator values `vals`.
fn emit_affine(ctx: &mut FnCtx, a: &Affine, vals: &[u32]) -> Result<()> {
    ctx.emit_size(&a.c)?;
    for (k, v) in a.k.iter().zip(vals) {
        if *k != 0 {
            ctx.emit(I::LocalGet(*v));
            ctx.emit(I::I32Const(*k as i32));
            ctx.emit(I::I32Mul);
            ctx.emit(I::I32Add);
        }
    }
    Ok(())
}

fn emit_index(ctx: &mut FnCtx, s: &SymSub, vals: &[u32]) -> Result<()> {
    use openmodelica_sim_meta::sym_sparsity::RelOp;
    match s {
        SymSub::Index(a) => emit_affine(ctx, a, vals),
        SymSub::IndexIf { cond, then, els } => {
            emit_index(ctx, then, vals)?;
            emit_index(ctx, els, vals)?;
            ctx.emit(I::I32Const(1));
            for r in cond {
                emit_affine(ctx, &r.lhs, vals)?;
                emit_affine(ctx, &r.rhs, vals)?;
                ctx.emit(match r.op {
                    RelOp::Lt => I::I32LtS,
                    RelOp::Le => I::I32LeS,
                    RelOp::Gt => I::I32GtS,
                    RelOp::Ge => I::I32GeS,
                    RelOp::Eq => I::I32Eq,
                    RelOp::Ne => I::I32Ne,
                });
                ctx.emit(I::I32And);
            }
            ctx.emit(I::Select);
            Ok(())
        }
        _ => Err("CodegenNative: a subscript that is not an index (internal error)"),
    }
}

/// The variable of `r` with its subscripts evaluated.
fn bind(ctx: &mut FnCtx, r: &SymRef, vars: &[SymVar], vals: &[u32]) -> Result<Bound> {
    let var = vars
        .get(r.var as usize)
        .ok_or("CodegenNative: a sparsity row names an unknown variable (internal error)")?;
    let base = local_of(ctx, &var.base)?;
    let mut dims = Vec::with_capacity(var.dims.len());
    for (k, d) in var.dims.iter().enumerate() {
        let dim = local_of(ctx, d)?;
        let pos = match r.subs.get(k).unwrap_or(&SymSub::All) {
            SymSub::All => Pos::All,
            s @ (SymSub::Index(_) | SymSub::IndexIf { .. }) => {
                let p = ctx.alloc_temp(WTy::I32);
                emit_index(ctx, s, vals)?;
                ctx.emit(I::I32Const(1));
                ctx.emit(I::I32Sub);
                ctx.emit(I::LocalSet(p));
                Pos::One(p)
            }
            SymSub::Slice { start, step, stop } => {
                let (v, s) = (ctx.alloc_temp(WTy::I32), ctx.alloc_temp(WTy::I32));
                emit_affine(ctx, start, vals)?;
                ctx.emit(I::LocalSet(v));
                emit_affine(ctx, stop, vals)?;
                ctx.emit(I::LocalSet(s));
                Pos::Slice {
                    v,
                    step: *step,
                    stop: s,
                }
            }
        };
        dims.push((dim, pos));
    }
    Ok(Bound { base, dims })
}

/// `body(offset)` for each row-major offset of the elements `b` selects.
fn emit_offsets(ctx: &mut FnCtx, b: &Bound, body: &mut dyn FnMut(&mut FnCtx, u32) -> Result<()>) -> Result<()> {
    let off = ctx.alloc_temp(WTy::I32);
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(off));
    emit_dims(ctx, &b.dims, off, body)
}

fn emit_dims(
    ctx: &mut FnCtx,
    dims: &[(u32, Pos)],
    outer: u32,
    body: &mut dyn FnMut(&mut FnCtx, u32) -> Result<()>,
) -> Result<()> {
    let Some(((dim, pos), rest)) = dims.split_first() else {
        return body(ctx, outer);
    };
    let (q, off) = (ctx.alloc_temp(WTy::I32), ctx.alloc_temp(WTy::I32));
    // `off = outer * dim + q`, then the next dimension.
    let mut inner = |ctx: &mut FnCtx| -> Result<()> {
        ctx.emit(I::LocalGet(outer));
        ctx.emit(I::LocalGet(*dim));
        ctx.emit(I::I32Mul);
        ctx.emit(I::LocalGet(q));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(off));
        emit_dims(ctx, rest, off, body)
    };
    // `0 <= q < dim`
    let in_range = |ctx: &mut FnCtx| {
        ctx.emit(I::LocalGet(q));
        ctx.emit(I::LocalGet(*dim));
        ctx.emit(I::I32LtU);
    };
    match pos {
        Pos::All => {
            ctx.emit(I::I32Const(0));
            ctx.emit(I::LocalSet(q));
            emit_loop(ctx, q, *dim, inner)
        }
        Pos::One(p) => {
            ctx.emit(I::LocalGet(*p));
            ctx.emit(I::LocalSet(q));
            in_range(ctx);
            ctx.emit(I::If(we::BlockType::Empty));
            inner(ctx)?;
            ctx.emit(I::End);
            Ok(())
        }
        Pos::Slice { v, step, stop } => {
            if *step == 0 {
                return Ok(());
            }
            let cur = ctx.alloc_temp(WTy::I32);
            ctx.emit(I::LocalGet(*v));
            ctx.emit(I::LocalSet(cur));
            ctx.emit(I::Block(we::BlockType::Empty));
            ctx.emit(I::Loop(we::BlockType::Empty));
            ctx.emit(I::LocalGet(cur));
            ctx.emit(I::LocalGet(*stop));
            ctx.emit(if *step > 0 { I::I32GtS } else { I::I32LtS });
            ctx.emit(I::BrIf(1));
            ctx.emit(I::LocalGet(cur));
            ctx.emit(I::I32Const(1));
            ctx.emit(I::I32Sub);
            ctx.emit(I::LocalSet(q));
            in_range(ctx);
            ctx.emit(I::If(we::BlockType::Empty));
            inner(ctx)?;
            ctx.emit(I::End);
            ctx.emit(I::LocalGet(cur));
            ctx.emit(I::I32Const(*step as i32));
            ctx.emit(I::I32Add);
            ctx.emit(I::LocalSet(cur));
            ctx.emit(I::Br(0));
            ctx.emit(I::End);
            ctx.emit(I::End);
            Ok(())
        }
    }
}

/// `updateSizeNLS<index>` or `updateSizeLS<index>` (`name`): the number of
/// doubles of the iteration variables.
pub(super) fn size_job(state: &State, name: String, crefs: &[metamodelica::Ref<DAE::ComponentRef>]) -> Result<Work> {
    let mut ctx = FnCtx::new_native_params(state.sim.clone(), 2);
    let n = crate::CodegenWasmJitFunctions::c_systems::emit_iter_count(&mut ctx, crefs)?;
    ctx.emit(I::LocalGet(n));
    let (locals, ops) = ctx.finish_native();
    Ok(Work::Function(Job {
        name,
        params: vec![VTy::Ptr; 2],
        result: Some(VTy::I32),
        locals,
        ops,
        agg: None,
    }))
}

/// `initializeStaticDataNLS<index>(data, threadData, sysData, initSparsePattern,
/// initNonlinearPattern)` of a system with arrays of runtime size: the
/// attributes of each element, `getXFromScalarIdx(.., <t>VarsIndex[e] + k)`,
/// and the pattern from `pat`.
pub(super) fn nls_static_job(
    state: &State,
    index: i32,
    crefs: &[metamodelica::Ref<DAE::ComponentRef>],
    pat: Option<&SymPattern>,
) -> Result<Work> {
    use crate::CodegenWasmJitFunctions::c_data::abi;
    use abi::NONLINEAR_SYSTEM_DATA as S;
    let mut ctx = FnCtx::new_native_params(state.sim.clone(), 5);
    emit_nls_attributes(&mut ctx, crefs)?;
    if let Some(pat) = pat {
        let cols = ctx.alloc_temp(WTy::I32);
        ctx.emit_size(&pat.n)?;
        ctx.emit(I::LocalSet(cols));
        ctx.emit(I::LocalGet(3));
        ctx.emit(I::If(we::BlockType::Empty));
        let pairs = ctx.alloc_temp(VTy::Ptr);
        let size = c_size::<abi::SPARSE_PAIRS>() as u32;
        ctx.emit(Op::CScratch(size));
        ctx.emit(I::LocalSet(pairs));
        for word in 0..size / ptr_size() {
            ctx.emit(I::LocalGet(pairs));
            ctx.emit(Op::CSize(0));
            ctx.emit(Op::PtrStore(ptr_size() * word));
        }
        emit_pairs(&mut ctx, pat, pairs, cols)?;
        let sp = ctx.alloc_temp(VTy::Ptr);
        ctx.emit(I::LocalGet(pairs));
        ctx.emit(I::LocalGet(cols));
        ctx.emit(c_call("sparsePatternFromPairs", &[VTy::Ptr, VTy::I32], Some(VTy::Ptr)));
        ctx.emit(I::LocalSet(sp));
        ctx.emit(I::LocalGet(2));
        ctx.emit(I::LocalGet(sp));
        ctx.emit(Op::PtrStore(c_offset!(S, sparsePattern) as u32));
        ctx.emit(I::LocalGet(sp));
        ctx.emit(I::LocalGet(2));
        ctx.emit(I::I32Load(mem_arg(c_offset!(S, size) as u32, 2)));
        ctx.emit(I::LocalGet(cols));
        ctx.emit(c_call("computeColumnColoring", &[VTy::Ptr, VTy::I32, VTy::I32], None));
        ctx.emit(I::End);
    }
    let (locals, ops) = ctx.finish_native();
    Ok(Work::Function(Job {
        name: format!("initializeStaticDataNLS{index}"),
        params: vec![VTy::Ptr, VTy::Ptr, VTy::Ptr, VTy::I32, VTy::I32],
        result: None,
        locals,
        ops,
        agg: None,
    }))
}

/// `updateStructuralParameters(data, threadData)` (`functionUpdateStructuralParameters`):
/// the start value of each derived size parameter from the start values of
/// the others, and `nInputVars` with inputs of runtime size; `None` when the
/// model has neither.
pub(super) fn structural_job(state: &State, sim_code: &SimCode::SimCode, name: String) -> Result<Option<Work>> {
    use crate::CodegenWasmJitFunctions::c_data::abi;
    use openmodelica_codegen_util::SimCodeCodegenUtil;
    let vars = &sim_code.modelInfo.vars;
    let mut params = Vec::new();
    for sv in lst(&vars.intParamVars) {
        if let Some(e) = &sv.initialValue
            && SimCodeCodegenUtil::isStructuralParameter(sv)?
        {
            params.push((sv.index, e.clone()));
        }
    }
    let numeric = SimCodeCodegenUtil::numericInputVars(vars.inputVars.clone());
    let inputs: Vec<&metamodelica::Ref<SimCodeVar::SimVar>> = lst(&numeric).collect();
    let dyn_inputs = inputs
        .iter()
        .any(|sv| SimCodeCodegenUtil::isSymbolicArrayVar(sv).unwrap_or(false));
    if params.is_empty() && !dyn_inputs {
        return Ok(None);
    }
    let start_of: HashMap<String, i32> = lst(&vars.intParamVars)
        .filter_map(|sv| Some((sim_cref_key(&sv.name).ok()?, sv.index)))
        .collect();
    let mut ctx = FnCtx::new_native_params(state.sim.clone(), 2);
    let model = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(0));
    ctx.emit(Op::PtrLoad(c_offset!(abi::DATA, modelData) as u32));
    ctx.emit(I::LocalSet(model));
    for (index, e) in &params {
        emit_start_data(&mut ctx, model, *index)?;
        emit_structural(&mut ctx, model, e, &start_of)?;
        ctx.emit(I::I32Store(mem_arg(0, 2)));
    }
    if dyn_inputs {
        let n = SimCodeCodegenUtil::numScalarElemsBeforeExp(numeric.clone(), inputs.len() as i32)?;
        let field = c_offset!(abi::MODEL_DATA, nInputVars) as u32;
        ctx.emit(I::LocalGet(model));
        match crate::CodegenWasmJitFunctions::c_layout::long_size() {
            8 => {
                ctx.emit(Op::CSize(0));
                emit_structural(&mut ctx, model, &n, &start_of)?;
                ctx.emit(Op::PtrIndex(1));
                ctx.emit(Op::PtrStore(field));
            }
            _ => {
                emit_structural(&mut ctx, model, &n, &start_of)?;
                ctx.emit(I::I32Store(mem_arg(field, 2)));
            }
        }
    }
    let (locals, ops) = ctx.finish_native();
    Ok(Some(Work::Function(Job {
        name,
        params: vec![VTy::Ptr; 2],
        result: None,
        locals,
        ops,
        agg: None,
    })))
}

/// The address of the start value of Integer parameter `index`:
/// `integerParameterData[index].attribute.start.data`.
fn emit_start_data(ctx: &mut FnCtx, model: u32, index: i32) -> Result<()> {
    use crate::CodegenWasmJitFunctions::c_data::abi;
    let index = u32::try_from(index).map_err(|_| "CodegenNative: size parameter without an index")?;
    ctx.emit(I::LocalGet(model));
    ctx.emit(Op::PtrLoad(c_offset!(abi::MODEL_DATA, integerParameterData) as u32));
    ctx.emit(Op::PtrLoad(
        index * c_size::<abi::STATIC_INTEGER_DATA>() as u32
            + c_offset!(abi::STATIC_INTEGER_DATA, attribute.start.data) as u32,
    ));
    Ok(())
}

/// `structuralParameterExp`: a dimension expression over the start values of
/// Integer parameters.
fn emit_structural(ctx: &mut FnCtx, model: u32, e: &DAE::Exp, start_of: &HashMap<String, i32>) -> Result<()> {
    use DAE::Exp as E;
    use DAE::Operator as O;
    const NOT_LOWERED: &str = "CodegenNative: dimension expression of a resizable array not lowered";
    match e {
        E::ICONST { integer } => ctx.emit(I::I32Const(*integer)),
        E::CAST { exp, .. } => emit_structural(ctx, model, exp, start_of)?,
        E::CREF { componentRef, .. } => {
            let index = *start_of.get(&sim_cref_key(componentRef)?).ok_or(NOT_LOWERED)?;
            emit_start_data(ctx, model, index)?;
            ctx.emit(I::I32Load(mem_arg(0, 2)));
        }
        E::UNARY {
            operator: O::UMINUS { .. },
            exp,
        } => {
            ctx.emit(I::I32Const(0));
            emit_structural(ctx, model, exp, start_of)?;
            ctx.emit(I::I32Sub);
        }
        E::BINARY { exp1, operator, exp2 } => {
            emit_structural(ctx, model, exp1, start_of)?;
            emit_structural(ctx, model, exp2, start_of)?;
            ctx.emit(match operator {
                O::ADD { .. } => I::I32Add,
                O::SUB { .. } => I::I32Sub,
                O::MUL { .. } => I::I32Mul,
                _ => return Err(NOT_LOWERED),
            });
        }
        E::CALL { path, expLst, .. } => {
            let name =
                openmodelica_frontend_dump::AbsynUtil::pathString(path.clone(), arcstr::literal!("."), true, false)?;
            let args: Vec<&metamodelica::Ref<DAE::Exp>> = lst(expLst).collect();
            let [a, b] = args.as_slice() else {
                return Err(NOT_LOWERED);
            };
            let (x, y) = (ctx.alloc_temp(WTy::I32), ctx.alloc_temp(WTy::I32));
            emit_structural(ctx, model, a, start_of)?;
            ctx.emit(I::LocalSet(x));
            emit_structural(ctx, model, b, start_of)?;
            ctx.emit(I::LocalSet(y));
            match name.as_str() {
                "max" | "min" => {
                    let cmp = if name.as_str() == "max" { I::I32GtS } else { I::I32LtS };
                    for op in [
                        I::LocalGet(x),
                        I::LocalGet(y),
                        I::LocalGet(x),
                        I::LocalGet(y),
                        cmp,
                        I::Select,
                    ] {
                        ctx.emit(op);
                    }
                }
                "div" => {
                    ctx.emit(I::LocalGet(x));
                    ctx.emit(I::LocalGet(y));
                    ctx.emit(I::I32DivS);
                }
                _ => return Err(NOT_LOWERED),
            }
        }
        _ => return Err(NOT_LOWERED),
    }
    Ok(())
}

/// `getXFromScalarIdx(.., <t>VarsIndex[e] + k)` of each element of the
/// iteration variables `crefs` into the attribute arrays of the system in
/// parameter 2, with `data` in parameter 0.
fn emit_nls_attributes(ctx: &mut FnCtx, crefs: &[metamodelica::Ref<DAE::ComponentRef>]) -> Result<()> {
    use super::native_glue::{VAR_KIND_PARAMETER, VAR_KIND_VARIABLE, VAR_TYPE_REAL};
    use crate::CodegenWasmJitFunctions::c_data::{CRegion, abi};
    use abi::NONLINEAR_SYSTEM_DATA as S;
    const NOT_LOWERED: &str = "CodegenNative: static data of a nonlinear system of runtime size not lowered";
    let c = ctx.sim()?.c_data.clone();
    let (info, model, i, k, n, pos) = (
        ctx.alloc_temp(VTy::Ptr),
        ctx.alloc_temp(VTy::Ptr),
        ctx.alloc_temp(WTy::I32),
        ctx.alloc_temp(WTy::I32),
        ctx.alloc_temp(WTy::I32),
        ctx.alloc_temp(VTy::Ptr),
    );
    ctx.emit(I::LocalGet(0));
    ctx.emit(Op::PtrLoad(c_offset!(abi::DATA, simulationInfo) as u32));
    ctx.emit(I::LocalSet(info));
    ctx.emit(I::LocalGet(0));
    ctx.emit(Op::PtrLoad(c_offset!(abi::DATA, modelData) as u32));
    ctx.emit(I::LocalSet(model));
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(i));
    for cref in crefs {
        let key = sim_cref_key(cref)?;
        let &(region, entry, elem) = c.keys.get(&key).ok_or(NOT_LOWERED)?;
        let (index_field, kind) = match region {
            CRegion::RealVars => (c_offset!(abi::SIMULATION_INFO, realVarsIndex), VAR_KIND_VARIABLE),
            CRegion::RealParameter => (c_offset!(abi::SIMULATION_INFO, realParamsIndex), VAR_KIND_PARAMETER),
            _ => return Err(NOT_LOWERED),
        };
        match crate::CodegenWasmJitFunctions::c_systems::dyn_iter_group(ctx, cref)? {
            Some(group) => ctx.emit_size(&group.total)?,
            None => ctx.emit(I::I32Const(1)),
        }
        ctx.emit(I::LocalSet(n));
        ctx.emit(I::I32Const(elem.unwrap_or(0) as i32));
        ctx.emit(I::LocalSet(k));
        ctx.emit(I::LocalGet(n));
        ctx.emit(I::LocalGet(k));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(n));
        ctx.emit(I::Block(we::BlockType::Empty));
        ctx.emit(I::Loop(we::BlockType::Empty));
        ctx.emit(I::LocalGet(k));
        ctx.emit(I::LocalGet(n));
        ctx.emit(I::I32GeS);
        ctx.emit(I::BrIf(1));
        ctx.emit(I::LocalGet(info));
        ctx.emit(Op::PtrLoad(index_field as u32));
        ctx.emit(Op::PtrLoad(ptr_size() * entry));
        ctx.emit(I::LocalGet(k));
        ctx.emit(Op::PtrIndex(1));
        ctx.emit(I::LocalSet(pos));
        for (field, getter, typed) in [
            (c_offset!(S, positiveNominal), "getPositiveNominalFromScalarIdx", false),
            (c_offset!(S, nominalSign), "getNominalSignFromScalarIdx", false),
            (c_offset!(S, min), "getMinFromScalarIdx", true),
            (c_offset!(S, max), "getMaxFromScalarIdx", true),
        ] {
            ctx.emit(I::LocalGet(2));
            ctx.emit(Op::PtrLoad(field as u32));
            ctx.emit(I::LocalGet(i));
            ctx.emit(Op::PtrIndex(8));
            ctx.emit(I::LocalGet(info));
            ctx.emit(I::LocalGet(model));
            if typed {
                ctx.emit(I::I32Const(VAR_TYPE_REAL));
            }
            ctx.emit(I::I32Const(kind));
            ctx.emit(I::LocalGet(pos));
            const TYPED: &[VTy] = &[VTy::Ptr, VTy::Ptr, VTy::I32, VTy::I32, VTy::Ptr];
            const UNTYPED: &[VTy] = &[VTy::Ptr, VTy::Ptr, VTy::I32, VTy::Ptr];
            ctx.emit(c_call(getter, if typed { TYPED } else { UNTYPED }, Some(VTy::F64)));
            ctx.emit(I::F64Store(mem_arg(0, 3)));
        }
        for l in [i, k] {
            ctx.emit(I::LocalGet(l));
            ctx.emit(I::I32Const(1));
            ctx.emit(I::I32Add);
            ctx.emit(I::LocalSet(l));
        }
        ctx.emit(I::Br(0));
        ctx.emit(I::End);
        ctx.emit(I::End);
    }
    Ok(())
}

/// A function of `functionInput` (`what` 0 to 3 as `c_runtime::emit_inputs`)
/// for inputs of which some are arrays of runtime size: the values of each
/// input one after the other in `inputVars`, its size from the start values
/// of the size parameters, as C does.
pub(super) fn dyn_inputs_job(state: &State, sim_code: &SimCode::SimCode, name: String, what: u32) -> Result<Work> {
    use crate::CodegenWasmJitFunctions::c_data::abi;
    use crate::CodegenWasmJitFunctions::c_runtime::emit_start_array;
    const NOT_LOWERED: &str = "CodegenNative: input of runtime size not lowered";
    let vars = &sim_code.modelInfo.vars;
    let start_of: HashMap<String, i32> = lst(&vars.intParamVars)
        .filter_map(|sv| Some((sim_cref_key(&sv.name).ok()?, sv.index)))
        .collect();
    let mut ctx = FnCtx::new_native_params(state.sim.clone(), 2);
    let (model, inputs, o, k, n) = (
        ctx.alloc_temp(VTy::Ptr),
        ctx.alloc_temp(VTy::Ptr),
        ctx.alloc_temp(WTy::I32),
        ctx.alloc_temp(WTy::I32),
        ctx.alloc_temp(WTy::I32),
    );
    ctx.emit(I::LocalGet(0));
    ctx.emit(Op::PtrLoad(c_offset!(abi::DATA, modelData) as u32));
    ctx.emit(I::LocalSet(model));
    ctx.emit(I::LocalGet(0));
    ctx.emit(Op::PtrLoad(c_offset!(abi::DATA, simulationInfo) as u32));
    ctx.emit(Op::PtrLoad(c_offset!(abi::SIMULATION_INFO, inputVars) as u32));
    ctx.emit(I::LocalSet(inputs));
    ctx.emit(I::I32Const(0));
    ctx.emit(I::LocalSet(o));
    let numeric = openmodelica_codegen_util::SimCodeCodegenUtil::numericInputVars(vars.inputVars.clone());
    for sv in lst(&numeric) {
        let mut dims = Vec::new();
        let mut t = &*sv.type_;
        while let DAE::Type::T_ARRAY { ty, dims: ds } = t {
            for d in lst(ds) {
                dims.push(match &**d {
                    DAE::Dimension::DIM_EXP { exp } => exp.clone(),
                    DAE::Dimension::DIM_INTEGER { integer } => {
                        metamodelica::Ref::new(DAE::Exp::ICONST { integer: *integer })
                    }
                    _ => return Err(NOT_LOWERED),
                });
            }
            t = ty;
        }
        if !matches!(t, DAE::Type::T_REAL { .. }) {
            return Err(NOT_LOWERED);
        }
        let key = sim_cref_key(&sv.name)?;
        let base_off = match dims.is_empty() {
            true => state.sim.vars.get(&key).map(|s| s.off),
            false => state.sim.array_groups.get(&key).map(|g| g.base_off),
        }
        .ok_or(NOT_LOWERED)?;
        let shown = cref_display(&sv.name)?;
        ctx.emit(I::I32Const(1));
        for d in &dims {
            emit_structural(&mut ctx, model, d, &start_of)?;
            ctx.emit(I::I32Mul);
        }
        ctx.emit(I::LocalSet(n));
        let start = match what {
            1 | 2 => Some(emit_start_array(&mut ctx, &sv.name)?),
            _ => None,
        };
        if let (2, Some(start)) = (what, start) {
            ctx.emit(I::LocalGet(start));
            ctx.emit(I::LocalGet(n));
            ctx.emit(c_call("real_array_ensure_size", &[VTy::Ptr, VTy::I32], None));
        }
        let dims_at = ctx.alloc_temp(VTy::Ptr);
        if what == 3 && !dims.is_empty() {
            ctx.emit(Op::CScratch(4 * dims.len() as u32));
            ctx.emit(I::LocalSet(dims_at));
            for (j, d) in dims.iter().enumerate() {
                ctx.emit(I::LocalGet(dims_at));
                emit_structural(&mut ctx, model, d, &start_of)?;
                ctx.emit(I::I32Store(mem_arg(4 * j as u32, 2)));
            }
        }
        ctx.emit(I::I32Const(0));
        ctx.emit(I::LocalSet(k));
        emit_loop(&mut ctx, k, n, |ctx| {
            // The slot of `inputVars` or `names`: `o + k`.
            let slot = |ctx: &mut FnCtx, buf: u32| {
                ctx.emit(I::LocalGet(buf));
                ctx.emit(I::LocalGet(o));
                ctx.emit(I::LocalGet(k));
                ctx.emit(I::I32Add);
                ctx.emit(Op::PtrIndex(8));
            };
            let var = |ctx: &mut FnCtx| -> Result<()> {
                ctx.emit_sim_addr(base_off)?;
                ctx.emit(I::LocalGet(k));
                ctx.emit(Op::PtrIndex(8));
                Ok(())
            };
            // `start.data[nr_of_elements(start) == 1 ? 0 : k]`
            let start_value = |ctx: &mut FnCtx, start: u32| {
                ctx.emit(I::LocalGet(start));
                ctx.emit(Op::PtrLoad(crate::CodegenWasmJitFunctions::c_arrays::data_off()));
                ctx.emit(I::LocalGet(start));
                ctx.emit(c_call("omc_array_nr_of_elements_p", &[VTy::Ptr], Some(VTy::I32)));
                ctx.emit(I::I32Const(1));
                ctx.emit(I::I32Ne);
                ctx.emit(I::LocalGet(k));
                ctx.emit(I::I32Mul);
                ctx.emit(Op::PtrIndex(8));
                ctx.emit(I::F64Load(mem_arg(0, 3)));
            };
            match (what, start) {
                (0, _) => {
                    var(ctx)?;
                    slot(ctx, inputs);
                    ctx.emit(I::F64Load(mem_arg(0, 3)));
                    ctx.emit(I::F64Store(mem_arg(0, 3)));
                }
                (1, Some(start)) => {
                    slot(ctx, inputs);
                    start_value(ctx, start);
                    ctx.emit(I::F64Store(mem_arg(0, 3)));
                }
                (2, Some(start)) => {
                    slot(ctx, inputs);
                    ctx.emit(I::F64Load(mem_arg(0, 3)));
                    ctx.emit(I::LocalGet(k));
                    ctx.emit(I::LocalGet(start));
                    ctx.emit(c_call("put_real_element", &[VTy::F64, VTy::I32, VTy::Ptr], None));
                }
                _ => {
                    slot(ctx, 1);
                    match dims.is_empty() {
                        true => ctx.emit(Op::CStr(shown.as_str().into())),
                        false => {
                            ctx.emit(Op::CStr(shown.as_str().into()));
                            ctx.emit(I::I32Const(dims.len() as i32));
                            ctx.emit(I::LocalGet(dims_at));
                            ctx.emit(Op::CSize(0));
                            ctx.emit(I::LocalGet(k));
                            ctx.emit(Op::PtrIndex(1));
                            let params: &'static [VTy] = &[VTy::Ptr, VTy::I32, VTy::Ptr, VTy::Ptr];
                            ctx.emit(c_call("omc_array_element_name", params, Some(VTy::Ptr)));
                        }
                    }
                    ctx.emit(Op::PtrStore(0));
                }
            }
            Ok(())
        })?;
        ctx.emit(I::LocalGet(o));
        ctx.emit(I::LocalGet(n));
        ctx.emit(I::I32Add);
        ctx.emit(I::LocalSet(o));
    }
    ctx.emit(I::I32Const(0));
    let (locals, ops) = ctx.finish_native();
    Ok(Work::Function(Job {
        name,
        params: vec![VTy::Ptr; 2],
        result: Some(VTy::I32),
        locals,
        ops,
        agg: None,
    }))
}
