//! Scalar indexing helpers, the array builtins' names, numeric coercion.

use super::*;

/// Whether a subscript list is a full scalar index — exactly one `INDEX` per
/// dimension — and so yields a scalar element. Anything else (a `WHOLEDIM` /
/// `SLICE`, or fewer subscripts than the rank, i.e. trailing whole dimensions)
/// slices the array to a lower-rank sub-array.
pub(super) fn is_scalar_index(subs: &List<metamodelica::Ref<DAE::Subscript>>, rank: u32) -> bool {
    let mut n = 0u32;
    let mut all_index = true;
    for s in &**subs {
        n += 1;
        if !matches!(&**s, DAE::Subscript::INDEX { .. }) {
            all_index = false;
        }
    }
    all_index && n == rank
}

/// Extract one `INDEX` expression per dimension from a subscript list. Callers
/// gate on [`is_scalar_index`] first, so anything else is a codegen bug.
pub(super) fn index_subscripts(
    subs: &List<metamodelica::Ref<DAE::Subscript>>,
    rank: u32,
) -> Result<Vec<metamodelica::Ref<DAE::Exp>>> {
    let subs: Vec<&metamodelica::Ref<DAE::Subscript>> = (&**subs).into_iter().collect();
    if subs.len() as u32 != rank {
        return Err("Codegen: partial indexing on the scalar-index path");
    }
    let mut out = Vec::with_capacity(subs.len());
    for s in subs {
        match &**s {
            DAE::Subscript::INDEX { exp } => out.push(exp.clone()),
            _other => return Err("Codegen: non-scalar subscript on the scalar-index path"),
        }
    }
    Ok(out)
}

/// One subscript expression as a 1-based `i32` index: [`const_index_value`]'s
/// run-time counterpart, [`BOOL_SUB_BIAS`] included.
pub(super) fn emit_subscript_index(ctx: &mut FnCtx, exp: &DAE::Exp) -> Result<()> {
    let w = compile_exp(ctx, exp)?;
    coerce(ctx, w, WTy::I32);
    if matches!(exp_sigty(exp), Ok(SigTy::Bool)) {
        ctx.emit(we::Instruction::I32Const(BOOL_SUB_BIAS));
        ctx.emit(we::Instruction::I32Add);
    }
    Ok(())
}

/// The scalar element type of an array-typed expression, or `None` if it is not
/// an array (so an overloaded builtin can fall through to its scalar form).
fn array_elem(e: &DAE::Exp) -> Result<Option<Arc<SigTy>>> {
    Ok(match exp_sigty(e)? {
        SigTy::Array { elem, .. } => Some(elem),
        _ => None,
    })
}

/// The builtins that make or reduce an array: `min`/`max`/`sum`/`product` only
/// with one array argument.
pub(super) fn is_array_builtin(name: &str, argv: &[&metamodelica::Ref<DAE::Exp>]) -> Result<bool> {
    Ok(match (name, argv.len()) {
        ("fill" | "zeros" | "ones", _) => true,
        ("argmin" | "argmax", 1) => true,
        ("sum" | "product" | "min" | "max", 1) => array_elem(argv[0])?.is_some(),
        (
            "identity" | "diagonal" | "transpose" | "ndims" | "scalar" | "vector" | "matrix" | "symmetric" | "skew",
            1,
        )
        | ("cross" | "outerProduct" | "promote", 2)
        | ("linspace", 3) => true,
        ("cat", n) => n >= 2,
        _ => false,
    })
}

pub(super) fn unary_f64(
    ctx: &mut FnCtx,
    argv: &[&metamodelica::Ref<DAE::Exp>],
    instr: we::Instruction<'static>,
) -> Result<()> {
    need_args(argv, 1, "<f64 builtin>")?;
    let w = compile_exp(ctx, argv[0])?;
    coerce(ctx, w, WTy::F64);
    ctx.emit(instr);
    Ok(())
}

pub(super) fn need_args(argv: &[&metamodelica::Ref<DAE::Exp>], n: usize, _name: &str) -> Result<()> {
    if argv.len() != n {
        return Err("Codegen: builtin argument count mismatch");
    }
    Ok(())
}

/// Emit a numeric conversion if the value on the stack is not already the
/// wanted type. Integer/Boolean both live in `i32`, so I32<->I32 is a no-op.
pub(super) fn coerce(ctx: &mut FnCtx, from: WTy, to: WTy) {
    match (from, to) {
        (WTy::I32, WTy::F64) => ctx.emit(we::Instruction::F64ConvertI32S),
        // Saturating (non-trapping): a transient NaN/out-of-range value from an NLS
        // probe must not trap the module.
        (WTy::F64, WTy::I32) => ctx.emit(we::Instruction::I32TruncSatF64S),
        _ => {}
    }
}
