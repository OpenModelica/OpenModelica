//! The model's auxiliary exported functions: init/sample, synchronous,
//! bound attributes, zero crossings, relations, delay and spatialDistribution.

use super::*;

/// The model's `spatialDistribution(...)` operators, lowest index first (the
/// backend collects them in reverse).
pub(super) fn spatial_ops(sim_code: &SimCode::SimCode) -> Vec<SimCode::SpatialDistribution> {
    let mut ops: Vec<SimCode::SpatialDistribution> = lst(&sim_code.spatialInfo.spatialDistributions).cloned().collect();
    ops.sort_by_key(|sd| sd.index);
    ops
}

/// Lower a single `SimEqSystem` into the current equation function.
pub(crate) fn lower_equation(
    ctx: &mut FnCtx,
    eq: &SimCode::SimEqSystem,
    eq_index: &HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>>,
) -> Result<()> {
    let _g = crate::Codegen::lower::PartGuard::new(format!("equation {}", eq_index_of(eq)));
    let outer = ctx.eq;
    if eq_index_of(eq) > 0 {
        ctx.eq = eq_index_of(eq);
    }
    let r = lower_equation_inner(ctx, eq, eq_index);
    ctx.eq = outer;
    r
}
