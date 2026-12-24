//! The equations that each derivative needs: `EVAL_DAG` (simulation/eval_dep.h).

use super::super::*;
use super::equation_dependencies::{Dependencies, dependencies, path_of};
use metamodelica::Ref;
use std::collections::HashMap;

use SimCode::SimEqSystem as Eq;
use SimCodeVar::SimVar;

pub struct EvalDag {
    /// The equation that calculates each row, or -1.
    pub row_eq: Vec<i32>,
    /// Equation `i` needs the equations `eq_dep[dep_index[i]..dep_index[i + 1]]`.
    pub dep_index: Vec<i32>,
    pub eq_dep: Vec<i32>,
}

/// The graph of `functionODE`: a row for each state derivative. `None` if it is
/// not known.
pub fn ode_eval_dag(sim_code: &Ref<SimCode::SimCode>) -> Result<Option<EvalDag>> {
    let mut systems = sim_code.odeEquations.iter();
    let (Some(system), None) = (systems.next(), systems.next()) else {
        return Ok(None);
    };
    let mut equations: Vec<Ref<Eq>> = system.iter().cloned().collect();
    if equations.iter().any(|eq| matches!(&**eq, Eq::SES_ALIAS { .. })) {
        let mut by_index = HashMap::new();
        for eq in sim_code.allEquations.iter() {
            by_index.insert(simEqSystemIndex(eq)?, eq);
        }
        for eq in equations.iter_mut() {
            if let Eq::SES_ALIAS { aliasOf, .. } = &**eq
                && let Some(original) = by_index.get(aliasOf)
            {
                *eq = (*original).clone();
            }
        }
    }
    let derivatives: Vec<&Ref<SimVar>> = sim_code.modelInfo.vars.derivativeVars.iter().collect();
    eval_dag(
        &equations,
        derivatives,
        sim_code.modelInfo.varInfo.numStateVars,
        sim_code,
    )
}

/// The graph of the column function of a Jacobian. `None` if it is not known.
pub fn jacobian_eval_dag(
    jacobian: &SimCode::JacobianMatrix,
    sim_code: &Ref<SimCode::SimCode>,
) -> Result<Option<EvalDag>> {
    let mut columns = jacobian.columns.iter();
    let (Some(column), None) = (columns.next(), columns.next()) else {
        return Ok(None);
    };
    let equations: Vec<Ref<Eq>> = column.columnEqns.iter().cloned().collect();
    let rows = column
        .columnVars
        .iter()
        .filter(|var| matches!(var.varKind, BackendDAE::VarKind::JAC_VAR { .. }))
        .collect();
    eval_dag(&equations, rows, column.numberOfResultVars, sim_code)
}

fn eval_dag(
    equations: &[Ref<Eq>],
    mut rows: Vec<&Ref<SimVar>>,
    n_rows: i32,
    sim_code: &Ref<SimCode::SimCode>,
) -> Result<Option<EvalDag>> {
    // Arrays that are not scalarized have fewer variables than rows.
    if equations.is_empty() || rows.len() != n_rows as usize {
        return Ok(None);
    }
    let Some(Dependencies { writers, edges }) = dependencies(equations, sim_code)? else {
        return Ok(None);
    };
    rows.sort_by_key(|var| var.index);
    let mut found = Vec::new();
    let row_eq = rows
        .iter()
        .map(|var| {
            found.clear();
            writers.overlapping(&path_of(&var.name), &mut found);
            // It depends on the equations that write the variable before it.
            found.iter().max().map_or(-1, |&eq| eq as i32)
        })
        .collect();

    let mut needs = vec![Vec::new(); equations.len()];
    for edge in edges.iter().filter(|edge| edge.value) {
        needs[edge.to].push(edge.from as i32);
    }
    let (mut dep_index, mut eq_dep) = (vec![0], Vec::new());
    for needed in needs {
        eq_dep.extend(needed);
        dep_index.push(eq_dep.len() as i32);
    }
    Ok(Some(EvalDag {
        row_eq,
        dep_index,
        eq_dep,
    }))
}
