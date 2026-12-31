//! The order in which the constructor of a record sets the members.

use super::super::*;
use metamodelica::{List, Ref};
use std::collections::HashMap;

/// The positions of `members` such that each member comes after the members
/// that its default value and sizes use; the declaration order if that is
/// cyclic.
pub fn record_init_order(members: &List<Ref<SimCodeFunction::Variable::Variable>>) -> Result<Vec<usize>> {
    let mut defaults = Vec::new();
    for member in members.iter() {
        let name = match &**member {
            SimCodeFunction::Variable::Variable::VARIABLE { name, .. } => {
                ComponentReferenceBasics::crefFirstIdent(name)?
            }
            SimCodeFunction::Variable::Variable::FUNCTION_PTR { name, .. } => name.clone(),
        };
        defaults.push((name, default_expressions(member)));
    }
    default_init_order(&defaults)
}

/// [`record_init_order`] of the names of the members with the expressions that
/// their defaults have.
pub fn default_init_order(members: &[(ArcStr, Vec<Ref<DAE::Exp>>)]) -> Result<Vec<usize>> {
    let position: HashMap<&ArcStr, usize> = members.iter().enumerate().map(|(k, (name, _))| (name, k)).collect();
    let mut uses = Vec::with_capacity(members.len());
    for (k, (_, exps)) in members.iter().enumerate() {
        let mut used = Vec::new();
        for exp in exps {
            for cref in Expression::extractCrefsFromExp(exp.clone())?.iter() {
                if matches!(
                    &**cref,
                    DAE::ComponentRef::CREF_IDENT { .. } | DAE::ComponentRef::CREF_QUAL { .. }
                ) && let Some(&j) = position.get(&ComponentReferenceBasics::crefFirstIdent(cref)?)
                    && j != k
                {
                    used.push(j);
                }
            }
        }
        uses.push(used);
    }
    let mut order = Vec::with_capacity(uses.len());
    let mut states = vec![State::New; uses.len()];
    for k in 0..uses.len() {
        if !visit(k, &uses, &mut states, &mut order) {
            return Ok((0..uses.len()).collect());
        }
    }
    Ok(order)
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    New,
    Active,
    Done,
}

/// `false` for a cycle.
fn visit(k: usize, uses: &[Vec<usize>], states: &mut [State], order: &mut Vec<usize>) -> bool {
    if states[k] != State::New {
        return states[k] == State::Done;
    }
    states[k] = State::Active;
    if !uses[k].iter().all(|j| visit(*j, uses, states, order)) {
        return false;
    }
    states[k] = State::Done;
    order.push(k);
    true
}

/// What the constructor evaluates for `member`: a binding from outside is an
/// argument.
fn default_expressions(member: &SimCodeFunction::Variable::Variable) -> Vec<Ref<DAE::Exp>> {
    let SimCodeFunction::Variable::Variable::VARIABLE {
        ty,
        value,
        bind_from_outside,
        ..
    } = member
    else {
        return Vec::new();
    };
    let mut exps: Vec<_> = value.iter().filter(|_| !bind_from_outside).cloned().collect();
    match &**ty {
        DAE::Type::T_ARRAY { dims, .. } => exps.extend(dims.iter().filter_map(|d| match &**d {
            DAE::Dimension::DIM_EXP { exp } => Some(exp.clone()),
            _ => None,
        })),
        DAE::Type::T_COMPLEX { varLst, .. } => exps.extend(varLst.iter().filter_map(|m| match &*m.binding {
            DAE::Binding::EQBOUND { exp, .. } if m.bind_from_outside => Some(exp.clone()),
            _ => None,
        })),
        _ => {}
    }
    exps
}
