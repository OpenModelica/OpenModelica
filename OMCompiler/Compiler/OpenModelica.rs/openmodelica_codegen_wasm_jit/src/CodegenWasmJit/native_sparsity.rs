//! `initialResizableAnalyticJacobian<M>` of a model with resizable arrays: the
//! sparsity pattern from its symbolic rows ([`SymPattern`]) with the sizes of
//! the run, as [`SymPattern::expand`] makes it.

use super::native::{Job, State, Work};
use super::*;
use crate::CodegenWasmJitFunctions::{CFn, Op, VTy};
use openmodelica_sim_meta::sym_sparsity::{Affine, SymPattern, SymRef, SymSub, SymVar};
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
pub(super) fn init_job(
    state: &State,
    by_name: &HashMap<String, FnInfo>,
    literals: &mut Literals,
    name: String,
    pat: &SymPattern,
    tmp_vars: i32,
    (column, constant): (Option<String>, Option<String>),
) -> Result<Work> {
    use crate::CodegenWasmJitFunctions::c_data::abi;
    let mut ctx = FnCtx::new_native_params(state.sim.clone(), by_name, literals, 3);
    let n = ctx.alloc_temp(WTy::I32);
    ctx.emit_size(&pat.n)?;
    ctx.emit(I::LocalSet(n));
    ctx.emit(I::LocalGet(2));
    ctx.emit(I::LocalGet(n));
    ctx.emit(I::LocalGet(n));
    ctx.emit(I::I32Const(tmp_vars));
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
    let size = core::mem::size_of::<abi::SPARSE_PAIRS>() as u32;
    ctx.emit(Op::CScratch(size));
    ctx.emit(I::LocalSet(pairs));
    for word in 0..size / 8 {
        ctx.emit(I::LocalGet(pairs));
        ctx.emit(Op::CSize(0));
        ctx.emit(Op::PtrStore(8 * word));
    }
    emit_pairs(&mut ctx, pat, pairs, n)?;
    let sp = ctx.alloc_temp(VTy::Ptr);
    ctx.emit(I::LocalGet(pairs));
    ctx.emit(I::LocalGet(n));
    ctx.emit(c_call("sparsePatternFromPairs", &[VTy::Ptr, VTy::I32], Some(VTy::Ptr)));
    ctx.emit(I::LocalSet(sp));
    ctx.emit(I::LocalGet(2));
    ctx.emit(I::LocalGet(sp));
    ctx.emit(Op::PtrStore(core::mem::offset_of!(abi::JACOBIAN, sparsePattern) as u32));
    ctx.emit(I::LocalGet(sp));
    ctx.emit(I::LocalGet(n));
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
fn emit_pairs(ctx: &mut FnCtx, pat: &SymPattern, pairs: u32, n: u32) -> Result<()> {
    let flat = ctx.alloc_temp(WTy::I32);
    let total = ctx.alloc_temp(WTy::I32);
    for row in &pat.rows {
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
            SymSub::Index(a) => {
                let p = ctx.alloc_temp(WTy::I32);
                emit_affine(ctx, a, vals)?;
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
