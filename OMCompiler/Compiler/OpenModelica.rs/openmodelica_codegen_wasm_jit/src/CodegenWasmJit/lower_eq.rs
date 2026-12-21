//! Lowering one `SimEqSystem`: assignments, arrays, dynamic tearing and
//! linear systems.

use super::*;

pub(super) fn lower_equation_inner(
    ctx: &mut FnCtx,
    eq: &SimCode::SimEqSystem,
    eq_index: &HashMap<i32, metamodelica::Ref<SimCode::SimEqSystem>>,
) -> Result<()> {
    use SimCode::SimEqSystem as E;
    if let Some(info) = eq_info(eq) {
        ctx.set_src_loc(info);
    }
    match eq {
        E::SES_SIMPLE_ASSIGN { cref, exp, .. } => {
            let lhs = DAE::Exp::CREF {
                componentRef: cref.clone(),
                ty: t_real(),
            };
            ctx.sim_assign(&lhs, exp)
        }
        // Dynamic tearing: C's `createLocalConstraints` checks the `localCon`
        // constraints *before* the assignment, and only in the casual set's residual.
        E::SES_SIMPLE_ASSIGN_CONSTRAINTS { cref, exp, cons, .. } => {
            if ctx.dt_local_cons() {
                for (_c, local) in dt_constraints(cons) {
                    if local {
                        crate::CodegenWasmJitFunctions::unsupported::<()>("emit_dt_local_constraint")?;
                    }
                }
            }
            let lhs = DAE::Exp::CREF {
                componentRef: cref.clone(),
                ty: t_real(),
            };
            ctx.sim_assign(&lhs, exp)
        }
        // A whole-array assignment `lhs := exp` (lhs is already a cref expression,
        // exp an array-valued expression). For a model array variable this routes
        // through the whole-array scatter in `compile_sim_cref_assign`.
        E::SES_ARRAY_CALL_ASSIGN { lhs, exp, .. } => ctx.sim_assign(lhs, exp),
        // C's `equationGenericAssign`.
        E::SES_RESIZABLE_ASSIGN { call_index, iters, .. } => emit_resizable_assign(ctx, *call_index, iters),
        E::SES_GENERIC_ASSIGN {
            call_index,
            scal_indices,
            ..
        } => emit_generic_assign(ctx, *call_index, scal_indices),
        E::SES_ENTWINED_ASSIGN {
            call_order,
            single_calls,
            direction: 0,
            ..
        } => emit_entwined_assign(ctx, call_order, single_calls, eq_index),
        E::SES_ENTWINED_ASSIGN {
            call_order,
            single_calls,
            direction,
            offsets,
            start_shifts,
            stop_shifts,
            scalar_calls,
            scalar_entries,
            scalar_positions,
            scalar_after,
            ..
        } => emit_resizable_entwined_assign(
            ctx,
            call_order,
            single_calls,
            *direction,
            offsets,
            (start_shifts, stop_shifts),
            (scalar_calls, scalar_entries, scalar_positions, scalar_after),
            eq_index,
        ),
        // `native` lowers the systems where C has them.
        E::SES_LINEAR { .. } | E::SES_NONLINEAR { .. } => {
            crate::CodegenWasmJitFunctions::unsupported("a linear or nonlinear system nested here")
        }
        E::SES_ALGORITHM { statements, .. } => ctx.sim_stmts(statements),
        // Inside a nonlinear system the residual function backs the known outputs
        // up around the body; standalone this is C's `equationAlgorithm`.
        E::SES_INVERSE_ALGORITHM {
            statements,
            knownOutputCrefs,
            insideNonLinearSystem,
            ..
        } => {
            if *insideNonLinearSystem {
                return ctx.sim_stmts(statements);
            }
            let known: Vec<metamodelica::Ref<DAE::ComponentRef>> = lst(knownOutputCrefs).cloned().collect();
            let saved = backup_known_outputs(ctx, &known)?;
            ctx.sim_stmts(statements)?;
            restore_known_outputs(ctx, &known, &saved)
        }
        E::SES_WHEN {
            conditions,
            whenStmtLst,
            elseWhen,
            ..
        } => ctx.sim_when(conditions, whenStmtLst, elseWhen),
        // C's `equationIfEquationAssign`.
        E::SES_IFEQUATION {
            ifbranches, elsebranch, ..
        } => {
            let mut depth = 0;
            for (cond, eqs) in lst(ifbranches) {
                ctx.sim_if_cond(cond)?;
                for e in lst(eqs) {
                    lower_equation(ctx, e, eq_index)?;
                }
                ctx.sim_else();
                depth += 1;
            }
            for e in lst(elsebranch) {
                lower_equation(ctx, e, eq_index)?;
            }
            for _ in 0..depth {
                ctx.sim_end_block();
            }
            Ok(())
        }
        // An alias equation re-runs another equation (by index): inline it.
        E::SES_ALIAS { aliasOf, .. } => {
            let Some(target) = eq_index.get(aliasOf).cloned() else {
                crate::CodegenWasmJitFunctions::note_decline(|| format!("alias of equation {aliasOf}"));
                return Err("SES_ALIAS references unknown equation index");
            };
            lower_equation(ctx, &target, eq_index)
        }
        other => Err(eq_kind_name(other)),
    }
}

/// Every `CONSTRAINT_DT` of an equation's constraint list, as `(condition, local)`.
pub(crate) fn dt_constraints(cons: &List<DAE::Constraint>) -> Vec<(metamodelica::Ref<DAE::Exp>, bool)> {
    lst(cons)
        .filter_map(|c| match c {
            DAE::Constraint::CONSTRAINT_DT { constraint, localCon } => Some((constraint.clone(), *localCon)),
            _ => None,
        })
        .collect()
}
