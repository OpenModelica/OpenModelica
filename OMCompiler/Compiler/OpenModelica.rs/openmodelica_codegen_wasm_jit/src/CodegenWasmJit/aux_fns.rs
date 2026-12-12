//! The model's auxiliary exported functions: init/sample, synchronous,
//! bound attributes, zero crossings, relations, delay and spatialDistribution.

use super::*;

/// The `delay(...)` expressions as `(index, expression, delay, delayMax)`, the
/// delays of for-loops unrolled.
pub(super) fn delayed_exps(sim_code: &SimCode::SimCode) -> Result<Vec<DelayedExp>> {
    let mut delayed: Vec<DelayedExp> = lst(&sim_code.delayedExps.delayedExps)
        .map(|(i, (e, d, dmax))| (*i, e.clone(), d.clone(), dmax.clone()))
        .collect();
    for (idx, (e, d, dmax), iters) in lst(&sim_code.delayedExps.delayedLoops) {
        let mut combos: Vec<Vec<(String, metamodelica::Ref<DAE::Exp>)>> = vec![Vec::new()];
        for iter in lst(iters) {
            let (name, values, sub_iters) = iterator_bindings(iter)?;
            let mut next = Vec::with_capacity(combos.len() * values.len());
            for (pos, value) in values.iter().enumerate() {
                for combo in &combos {
                    let mut combo = combo.clone();
                    combo.push((name.clone(), value.clone()));
                    for (sub_name, table) in &sub_iters {
                        let v = table
                            .get(pos)
                            .ok_or("CodegenWasmJit: dependent iterator range is too short")?;
                        combo.push((sub_name.clone(), v.clone()));
                    }
                    next.push(combo);
                }
            }
            combos = next;
        }
        for combo in &combos {
            let bind = |x: &metamodelica::Ref<DAE::Exp>| -> Result<metamodelica::Ref<DAE::Exp>> {
                let mut x = x.clone();
                for (name, value) in combo {
                    x = subst_iterator(&x, name, value)?;
                }
                Ok(x)
            };
            let Some(i) = crate::CodegenWasmJitFunctions::fold_int(&bind(idx)?) else {
                return Err("CodegenWasmJit: `delay` index of a for-loop is not constant");
            };
            delayed.push((i, bind(e)?, bind(d)?, bind(dmax)?));
        }
    }
    Ok(delayed)
}

pub(super) type DelayedExp = (
    i32,
    metamodelica::Ref<DAE::Exp>,
    metamodelica::Ref<DAE::Exp>,
    metamodelica::Ref<DAE::Exp>,
);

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
    let _g = crate::CodegenWasmJitFunctions::PartGuard::new(format!("equation {}", eq_index_of(eq)));
    let outer = ctx.eq;
    if eq_index_of(eq) > 0 {
        ctx.eq = eq_index_of(eq);
    }
    let r = lower_equation_inner(ctx, eq, eq_index);
    ctx.eq = outer;
    r
}
