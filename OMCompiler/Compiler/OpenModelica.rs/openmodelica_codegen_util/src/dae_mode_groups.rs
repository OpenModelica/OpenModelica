//! The order and the stages of the equations in `evaluateDAEResiduals`.

use super::super::*;
use super::equation_dependencies::{Dependencies, Edge, dependencies, path_of};
use metamodelica::Ref;
use std::collections::{BTreeMap, HashMap, VecDeque};

use SimCode::SimEqSystem as Eq;

/// `EVAL_DYNAMIC` and `EVAL_COLOR` (simulation/solver/dae_mode.h).
const DYNAMIC: i32 = 1;
const FIRST_COLOR: usize = 4;
const COLOR_STAGES: usize = 27;
const ALL_COLORS: i32 = ((1 << COLOR_STAGES) - 1) << FIRST_COLOR;

/// Equations that are evaluated in the same stages.
pub struct DaeModeGroup {
    /// The bits of `currentEvalStage` that need the equations.
    pub stages: i32,
    /// Only evaluated if `currentEvalStage` is `EVAL_DISCRETE`.
    pub discrete: bool,
    pub equations: Vec<Ref<Eq>>,
}

/// The equations of `evaluateDAEResiduals` in the order of their evaluation. The
/// stage of a color has what the residuals in its columns need. If this is not
/// known, it has all equations of `EVAL_DYNAMIC`.
pub fn dae_mode_groups(dae: &SimCode::DaeModeData, sim_code: &Ref<SimCode::SimCode>) -> Result<Vec<DaeModeGroup>> {
    let (mut equations, mut keys) = (Vec::new(), Vec::new());
    for eq in dae.daeEquations.iter().flat_map(|part| part.iter()) {
        if matches!(&**eq, Eq::SES_ALGORITHM { statements, .. } if statements.is_empty()) {
            continue;
        }
        equations.push(eq.clone());
        keys.push(match equation_attributes(eq) {
            Some(attr) => {
                let ev = &attr.evalStages;
                let stages = ev.dynamicEval as i32
                    | (ev.algebraicEval as i32) << 1
                    | (ev.zerocrossEval as i32) << 2
                    | (ev.discreteEval as i32) << 3;
                let discrete = matches!(attr.kind, BackendDAE::EquationKind::DISCRETE_EQUATION);
                (stages, discrete)
            }
            None => (15, false),
        });
    }
    let order = match color_stages(dae, &equations, &keys, sim_code)? {
        Some((colors, edges)) => {
            for (key, colors) in keys.iter_mut().zip(colors) {
                key.0 |= colors;
            }
            group_order(&keys, &edges)
        }
        None => {
            for key in keys.iter_mut().filter(|key| key.0 & DYNAMIC != 0) {
                key.0 |= ALL_COLORS;
            }
            (0..keys.len()).collect()
        }
    };
    let mut groups: Vec<DaeModeGroup> = Vec::new();
    for i in order {
        let (stages, discrete) = keys[i];
        match groups.last_mut() {
            Some(group) if (group.stages, group.discrete) == keys[i] => group.equations.push(equations[i].clone()),
            _ => groups.push(DaeModeGroup {
                stages,
                discrete,
                equations: vec![equations[i].clone()],
            }),
        }
    }
    Ok(groups)
}

fn equation_attributes(eq: &Eq) -> Option<&BackendDAE::EquationAttributes> {
    match eq {
        Eq::SES_RESIDUAL { eqAttr, .. }
        | Eq::SES_FOR_RESIDUAL { eqAttr, .. }
        | Eq::SES_GENERIC_RESIDUAL { eqAttr, .. }
        | Eq::SES_SIMPLE_ASSIGN { eqAttr, .. }
        | Eq::SES_SIMPLE_ASSIGN_CONSTRAINTS { eqAttr, .. }
        | Eq::SES_ARRAY_CALL_ASSIGN { eqAttr, .. }
        | Eq::SES_RESIZABLE_ASSIGN { eqAttr, .. }
        | Eq::SES_GENERIC_ASSIGN { eqAttr, .. }
        | Eq::SES_ENTWINED_ASSIGN { eqAttr, .. }
        | Eq::SES_IFEQUATION { eqAttr, .. }
        | Eq::SES_ALGORITHM { eqAttr, .. }
        | Eq::SES_INVERSE_ALGORITHM { eqAttr, .. }
        | Eq::SES_LINEAR { eqAttr, .. }
        | Eq::SES_NONLINEAR { eqAttr, .. }
        | Eq::SES_MIXED { eqAttr, .. }
        | Eq::SES_WHEN { eqAttr, .. }
        | Eq::SES_FOR_LOOP { eqAttr, .. }
        | Eq::SES_FOR_EQUATION { eqAttr, .. } => Some(eqAttr),
        Eq::SES_ALIAS { .. } => None,
    }
}

/// The stages of the colors that need each equation, and which equations must
/// stay in their order. `None` if this is not known.
fn color_stages(
    dae: &SimCode::DaeModeData,
    equations: &[Ref<Eq>],
    keys: &[(i32, bool)],
    sim_code: &Ref<SimCode::SimCode>,
) -> Result<Option<(Vec<i32>, Vec<Edge>)>> {
    let Some(jacobian) = &dae.sparsityPattern else {
        return Ok(None);
    };
    // The runtime calculates the colors of a model with resizable arrays.
    if jacobian.coloredCols.is_empty()
        || matches!(jacobian.sparsityMatrix, SimCode::Sparsity::SPARSITY { .. })
        || !dae.residualVars.iter().all(|var| var.numArrayElement.is_empty())
    {
        return Ok(None);
    }
    let mut stage_of_column = HashMap::new();
    for (color, columns) in jacobian.coloredCols.iter().enumerate() {
        for column in columns.iter() {
            stage_of_column.insert(*column, 1 << (FIRST_COLOR + color % COLOR_STAGES));
        }
    }
    let mut rows: HashMap<i32, i32> = HashMap::new();
    for (column, column_rows) in jacobian.sparsity.iter() {
        let Some(stage) = stage_of_column.get(column) else {
            return Ok(None);
        };
        for row in column_rows.iter() {
            *rows.entry(*row).or_default() |= stage;
        }
    }

    let Some(Dependencies { writers, edges, .. }) = dependencies(equations, sim_code)? else {
        return Ok(None);
    };

    let mut colors = vec![0; equations.len()];
    let mut found = Vec::new();
    for var in dae.residualVars.iter() {
        let Some(stages) = rows.remove(&var.index) else {
            continue;
        };
        found.clear();
        writers.overlapping(&path_of(&var.name), &mut found);
        let [writer] = found[..] else {
            return Ok(None);
        };
        colors[writer] |= stages;
    }
    if !rows.is_empty() {
        return Ok(None);
    }

    for i in (0..equations.len()).rev() {
        let first = edges.partition_point(|edge| edge.from < i);
        for edge in edges[first..].iter().take_while(|edge| edge.from == i) {
            if edge.value {
                colors[i] |= colors[edge.to];
            }
        }
        let (stages, discrete) = keys[i];
        if stages & DYNAMIC == 0 || discrete {
            colors[i] = 0;
        }
    }
    Ok(Some((colors, edges)))
}

/// An order with few groups, in which the groups of a color are close to each
/// other: by the Gray code of the colors, as far as the edges allow it.
fn group_order(keys: &[(i32, bool)], edges: &[Edge]) -> Vec<usize> {
    let rank = |i: usize| {
        let (stages, discrete) = keys[i];
        let mut gray = stages >> FIRST_COLOR;
        for shift in [1, 2, 4, 8, 16] {
            gray ^= gray >> shift;
        }
        (gray, stages, discrete)
    };
    let mut before = vec![0; keys.len()];
    for edge in edges {
        before[edge.to] += 1;
    }
    let mut ready: BTreeMap<(i32, i32, bool), VecDeque<usize>> = BTreeMap::new();
    for i in (0..keys.len()).filter(|&i| before[i] == 0) {
        ready.entry(rank(i)).or_default().push_back(i);
    }
    let mut order = Vec::with_capacity(keys.len());
    while let Some((&group, _)) = ready.first_key_value() {
        while let Some(next) = ready.get_mut(&group).and_then(|equations| equations.pop_front()) {
            order.push(next);
            let first = edges.partition_point(|edge| edge.from < next);
            for edge in edges[first..].iter().take_while(|edge| edge.from == next) {
                before[edge.to] -= 1;
                if before[edge.to] == 0 {
                    ready.entry(rank(edge.to)).or_default().push_back(edge.to);
                }
            }
        }
        ready.remove(&group);
    }
    order
}
