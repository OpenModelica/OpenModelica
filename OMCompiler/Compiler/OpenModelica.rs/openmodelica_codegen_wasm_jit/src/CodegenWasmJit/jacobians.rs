//! Symbolic Jacobians: the linearization plan, per-system Jacobian
//! functions, slot registration, linear-system CSC patterns.

use super::*;

/// C's `modelNamePrefix`: the linearization frames quote it as the model's
/// description, and it is the FMU's modelIdentifier.
pub(super) fn model_name_prefix(sim_code: &SimCode::SimCode) -> String {
    openmodelica_util::System::makeC89Identifier(sim_code.fileNamePrefix.clone()).to_string()
}

/// The matrix's own `generic_loop_calls` (C's `genericCall_jac_<i>`) in front of
/// `calls`: a Jacobian numbers its calls from 0, as the model does.
pub(super) fn jac_generic_calls(
    calls: &Arc<HashMap<i32, SimCode::SimGenericCall>>,
    jm: &SimCode::JacobianMatrix,
) -> Arc<HashMap<i32, SimCode::SimGenericCall>> {
    if lst(&jm.generic_loop_calls).next().is_none() {
        return calls.clone();
    }
    let mut out = (**calls).clone();
    for c in lst(&jm.generic_loop_calls) {
        out.insert(generic_call_index(c), c.clone());
    }
    Arc::new(out)
}
