//! Nonlinear systems: parts, jobs, nominal map, the residual/Jacobian
//! functions (`build_nls_fns`) and start-value emission.

use super::*;

thread_local! {
    static ARRAY_DIMS: std::cell::RefCell<HashMap<String, Vec<u32>>> = std::cell::RefCell::new(HashMap::default());
}

/// The shapes of the array variables [`scalarize_sim_vars`] expanded, for
/// [`nls_crefs`], while alive.
pub(super) struct ArrayDimsScope;

impl ArrayDimsScope {
    pub(super) fn new(runs: &ArrayRuns) -> ArrayDimsScope {
        ARRAY_DIMS.with(|d| *d.borrow_mut() = runs.values().map(|r| (r.base.clone(), r.dims.clone())).collect());
        ArrayDimsScope
    }
}

impl ArrayDimsScope {
    /// Also the arrays whose elements are scalar variables, from the
    /// `numArrayElement` that each element keeps.
    pub(super) fn add_elements(&self, vars: &SimCodeVar::SimVars) {
        ARRAY_DIMS.with(|d| {
            let mut d = d.borrow_mut();
            for list in super::resizable::all_var_lists(vars) {
                for sv in lst(list) {
                    // `numArrayElement` also has the dimensions of the arrays
                    // of the prefix: the last ones are the variable's.
                    let mut node = &sv.name;
                    while let DAE::ComponentRef::CREF_QUAL { componentRef, .. } = &**node {
                        node = componentRef;
                    }
                    let DAE::ComponentRef::CREF_IDENT { subscriptLst, .. } = &**node else {
                        continue;
                    };
                    let n = lst(subscriptLst).count();
                    if n == 0 {
                        continue;
                    }
                    let Ok(mut key) = sim_cref_key(&sv.name) else {
                        continue;
                    };
                    // The key of the array: without the last subscripts.
                    key.truncate(key.rfind('[').unwrap_or(key.len()));
                    if d.contains_key(&key) {
                        continue;
                    }
                    let Some(all) = lst(&sv.numArrayElement)
                        .map(|s| s.trim().parse::<u32>().ok())
                        .collect::<Option<Vec<u32>>>()
                    else {
                        continue;
                    };
                    if all.len() >= n {
                        d.insert(key, all[all.len() - n..].to_vec());
                    }
                }
            }
        });
    }
}

impl Drop for ArrayDimsScope {
    fn drop(&mut self) {
        ARRAY_DIMS.with(|d| d.borrow_mut().clear());
    }
}

/// The dimensions of the array variable `cr`, if [`ArrayDimsScope`] has them.
pub(crate) fn model_array_dims(cr: &DAE::ComponentRef) -> Option<Vec<u32>> {
    let key = sim_cref_key(cr).ok()?;
    ARRAY_DIMS.with(|d| d.borrow().get(&key).cloned())
}

/// The real variables after the states and their derivatives, in C's
/// `realVars` order: the algebraics, then the discrete ones, then an
/// `optimization` model's path and final constraint variables (C's
/// `nVariablesReal` counts those last, which is what the optimizer's
/// `index_con = nReal - (nc + ncf)` relies on).
pub(super) fn real_alg_vars(vars: &SimCodeVar::SimVars) -> Vec<&SimCodeVar::SimVar> {
    svs(&vars.algVars)
        .chain(svs(&vars.discreteAlgVars))
        .chain(svs(&vars.realOptimizeConstraintsVars))
        .chain(svs(&vars.realOptimizeFinalConstraintsVars))
        .collect()
}
