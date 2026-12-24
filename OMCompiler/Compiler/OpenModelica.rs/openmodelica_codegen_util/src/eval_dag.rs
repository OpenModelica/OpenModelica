//! The equations that each derivative needs: `EVAL_DAG` (simulation/eval_dep.h).

use super::super::*;
use super::equation_dependencies::{Dependencies, Writers, dependencies, path_of};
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
    /// The equations `state_eq[state_index[k]..state_index[k + 1]]` read state `k`.
    /// Empty for a Jacobian, and if the runtime cannot restore the variables.
    pub state_index: Vec<i32>,
    pub state_eq: Vec<i32>,
    /// About the time of each equation, in ns.
    pub cost: Vec<i32>,
}

impl EvalDag {
    /// The arguments of `allocEvalDAG` after the number of equations.
    pub fn arrays(&self) -> [(&'static str, &Vec<i32>); 6] {
        [
            ("rowEq", &self.row_eq),
            ("depIndex", &self.dep_index),
            ("eqDep", &self.eq_dep),
            ("stateIndex", &self.state_index),
            ("stateEq", &self.state_eq),
            ("cost", &self.cost),
        ]
    }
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
    let vars = &sim_code.modelInfo.vars;
    eval_dag(
        &equations,
        vars.derivativeVars.iter().collect(),
        vars.stateVars.iter().collect(),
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
    eval_dag(&equations, rows, Vec::new(), column.numberOfResultVars, sim_code)
}

fn eval_dag(
    equations: &[Ref<Eq>],
    mut rows: Vec<&Ref<SimVar>>,
    mut states: Vec<&Ref<SimVar>>,
    n_rows: i32,
    sim_code: &Ref<SimCode::SimCode>,
) -> Result<Option<EvalDag>> {
    // Arrays that are not scalarized have fewer variables than rows.
    let scalar = |vars: &[&Ref<SimVar>]| vars.len() == n_rows as usize;
    if equations.is_empty() || !scalar(&rows) || !(states.is_empty() || scalar(&states)) {
        return Ok(None);
    }
    let Some(dependencies) = dependencies(equations, sim_code)? else {
        return Ok(None);
    };
    let Dependencies {
        writers,
        reads,
        costs,
        strings,
        edges,
    } = dependencies;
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
    let (dep_index, eq_dep) = compressed(needs);

    let mut dag = EvalDag {
        row_eq,
        dep_index,
        eq_dep,
        state_index: Vec::new(),
        state_eq: Vec::new(),
        cost: Vec::new(),
    };
    if !states.is_empty() && !strings {
        states.sort_by_key(|var| var.index);
        let mut names = Writers::default();
        for (k, var) in states.iter().enumerate() {
            names.insert(&path_of(&var.name), k);
        }
        let mut readers = vec![Vec::new(); states.len()];
        for (i, paths) in reads.iter().enumerate() {
            found.clear();
            for path in paths {
                names.overlapping(path, &mut found);
            }
            found.sort_unstable();
            found.dedup();
            for &k in &found {
                readers[k].push(i as i32);
            }
        }
        (dag.state_index, dag.state_eq) = compressed(readers);
        dag.cost = costs;
    }
    Ok(Some(dag))
}

/// The start of each list, and all lists in one.
fn compressed(lists: Vec<Vec<i32>>) -> (Vec<i32>, Vec<i32>) {
    let (mut index, mut values) = (vec![0], Vec::new());
    for list in lists {
        values.extend(list);
        index.push(values.len() as i32);
    }
    (index, values)
}
