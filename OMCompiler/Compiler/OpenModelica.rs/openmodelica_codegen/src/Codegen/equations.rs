//! Equation-list utilities: flattening, nested equations, parameter
//! bindings, assigned crefs, equation indices/kinds, parmod task graph.

use super::*;

/// `SimCodeUtil.eqInfo`.
pub(super) fn eq_info(eq: &SimCode::SimEqSystem) -> Option<&metamodelica::SourceInfo> {
    use SimCode::SimEqSystem as E;
    match eq {
        E::SES_RESIDUAL { source, .. }
        | E::SES_FOR_RESIDUAL { source, .. }
        | E::SES_GENERIC_RESIDUAL { source, .. }
        | E::SES_SIMPLE_ASSIGN { source, .. }
        | E::SES_SIMPLE_ASSIGN_CONSTRAINTS { source, .. }
        | E::SES_ARRAY_CALL_ASSIGN { source, .. }
        | E::SES_RESIZABLE_ASSIGN { source, .. }
        | E::SES_GENERIC_ASSIGN { source, .. }
        | E::SES_ENTWINED_ASSIGN { source, .. }
        | E::SES_IFEQUATION { source, .. }
        | E::SES_WHEN { source, .. }
        | E::SES_FOR_LOOP { source, .. }
        | E::SES_FOR_EQUATION { source, .. } => Some(&source.info),
        _ => None,
    }
}

/// The equation's `BackendDAE.EquationAttributes`, absent for the few systems that
/// carry none (`SES_ALIAS` and friends).
pub(super) fn eq_attr_of(
    eq: &SimCode::SimEqSystem,
) -> Option<&openmodelica_backend_types::BackendDAE::EquationAttributes> {
    use SimCode::SimEqSystem as E;
    match eq {
        E::SES_RESIDUAL { eqAttr, .. }
        | E::SES_FOR_RESIDUAL { eqAttr, .. }
        | E::SES_GENERIC_RESIDUAL { eqAttr, .. }
        | E::SES_SIMPLE_ASSIGN { eqAttr, .. }
        | E::SES_SIMPLE_ASSIGN_CONSTRAINTS { eqAttr, .. }
        | E::SES_ARRAY_CALL_ASSIGN { eqAttr, .. }
        | E::SES_RESIZABLE_ASSIGN { eqAttr, .. }
        | E::SES_GENERIC_ASSIGN { eqAttr, .. }
        | E::SES_ENTWINED_ASSIGN { eqAttr, .. }
        | E::SES_IFEQUATION { eqAttr, .. }
        | E::SES_ALGORITHM { eqAttr, .. }
        | E::SES_INVERSE_ALGORITHM { eqAttr, .. }
        | E::SES_LINEAR { eqAttr, .. }
        | E::SES_NONLINEAR { eqAttr, .. }
        | E::SES_MIXED { eqAttr, .. }
        | E::SES_WHEN { eqAttr, .. }
        | E::SES_FOR_LOOP { eqAttr, .. }
        | E::SES_FOR_EQUATION { eqAttr, .. } => Some(eqAttr),
        E::SES_ALIAS { .. } => None,
    }
}

pub(super) fn generic_call_index(call: &SimCode::SimGenericCall) -> i32 {
    use SimCode::SimGenericCall as G;
    match call {
        G::SINGLE_GENERIC_CALL { index, .. }
        | G::IF_GENERIC_CALL { index, .. }
        | G::WHEN_GENERIC_CALL { index, .. } => *index,
    }
}

pub(crate) fn eq_kind_name(eq: &SimCode::SimEqSystem) -> &'static str {
    use SimCode::SimEqSystem as E;
    match eq {
        E::SES_RESIDUAL { .. } => "SES_RESIDUAL",
        E::SES_FOR_RESIDUAL { .. } => "SES_FOR_RESIDUAL",
        E::SES_GENERIC_RESIDUAL { .. } => "SES_GENERIC_RESIDUAL",
        E::SES_SIMPLE_ASSIGN { .. } => "SES_SIMPLE_ASSIGN",
        E::SES_SIMPLE_ASSIGN_CONSTRAINTS { .. } => "SES_SIMPLE_ASSIGN_CONSTRAINTS",
        E::SES_ARRAY_CALL_ASSIGN { .. } => "SES_ARRAY_CALL_ASSIGN",
        E::SES_LINEAR { .. } => "SES_LINEAR",
        E::SES_NONLINEAR { .. } => "SES_NONLINEAR",
        E::SES_MIXED { .. } => "SES_MIXED",
        E::SES_WHEN { .. } => "SES_WHEN",
        E::SES_IFEQUATION { .. } => "SES_IFEQUATION",
        E::SES_ALGORITHM { .. } => "SES_ALGORITHM",
        E::SES_INVERSE_ALGORITHM { .. } => "SES_INVERSE_ALGORITHM",
        E::SES_RESIZABLE_ASSIGN { .. } => "SES_RESIZABLE_ASSIGN",
        E::SES_GENERIC_ASSIGN { .. } => "SES_GENERIC_ASSIGN",
        E::SES_ENTWINED_ASSIGN { .. } => "SES_ENTWINED_ASSIGN",
        E::SES_FOR_LOOP { .. } => "SES_FOR_LOOP",
        E::SES_FOR_EQUATION { .. } => "SES_FOR_EQUATION",
        E::SES_ALIAS { .. } => "SES_ALIAS",
    }
}

pub(super) fn eq_index_of(eq: &SimCode::SimEqSystem) -> i32 {
    use SimCode::SimEqSystem as E;
    match eq {
        E::SES_RESIDUAL { index, .. }
        | E::SES_FOR_RESIDUAL { index, .. }
        | E::SES_GENERIC_RESIDUAL { index, .. }
        | E::SES_SIMPLE_ASSIGN { index, .. }
        | E::SES_SIMPLE_ASSIGN_CONSTRAINTS { index, .. }
        | E::SES_ARRAY_CALL_ASSIGN { index, .. }
        | E::SES_RESIZABLE_ASSIGN { index, .. }
        | E::SES_GENERIC_ASSIGN { index, .. }
        | E::SES_ENTWINED_ASSIGN { index, .. }
        | E::SES_IFEQUATION { index, .. }
        | E::SES_ALGORITHM { index, .. }
        | E::SES_INVERSE_ALGORITHM { index, .. }
        | E::SES_MIXED { index, .. }
        | E::SES_WHEN { index, .. }
        | E::SES_FOR_LOOP { index, .. } => *index,
        // Torn systems carry their index inside the system record, not as a
        // top-level field; an `SES_ALIAS` can point at the whole system.
        E::SES_LINEAR { lSystem, .. } => lSystem.index,
        E::SES_NONLINEAR { nlSystem, .. } => nlSystem.index,
        _ => -1,
    }
}
