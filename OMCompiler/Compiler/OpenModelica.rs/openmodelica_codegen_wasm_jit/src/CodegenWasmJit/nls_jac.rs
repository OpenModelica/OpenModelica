//! Symbolic Jacobian usability for NLS/linear systems: result rows, seeds,
//! dimensions, scratch sizes.

use super::*;

/// Every variable a Jacobian matrix lists: the column variables and the entries
/// of its hash table.
pub(super) fn jac_listed_vars(jm: &SimCode::JacobianMatrix) -> Vec<metamodelica::Ref<SimCodeVar::SimVar>> {
    let columns = lst(&jm.columns)
        .next()
        .into_iter()
        .flat_map(|c| lst(&c.columnVars).cloned());
    let ht = jm
        .crefsHT
        .iter()
        .flat_map(|(_, (_, _, entries), _, _)| {
            entries
                .borrow()
                .iter()
                .flatten()
                .map(|e| e.1.clone())
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    columns.chain(ht).collect()
}

/// C's `getNumElems`.
pub(super) fn sim_var_scalar_count(sv: &SimCodeVar::SimVar) -> Option<usize> {
    if !matches!(&*sv.type_, DAE::Type::T_ARRAY { .. }) {
        return Some(1);
    }
    lst(&sv.numArrayElement).map(|d| d.parse::<usize>().ok()).product()
}

/// C's `numScalarElems(seedVars)`.
pub(super) fn jac_seed_scalar_count(jm: &SimCode::JacobianMatrix) -> Option<usize> {
    svs(&jm.seedVars).map(sim_var_scalar_count).sum()
}
