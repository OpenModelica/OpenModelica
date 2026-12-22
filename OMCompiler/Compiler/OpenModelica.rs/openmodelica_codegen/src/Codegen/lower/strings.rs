//! Enumerations in `String()`: the literal names of an expression's type.

use super::*;

/// The enumeration literal names of `exp`'s type (unqualified, indexed 1-based
/// by the enum value), or `None` if `exp` is not an enumeration carried by a
/// type we can read the names from.
pub(super) fn exp_enum_names(exp: &DAE::Exp) -> Option<Vec<ArcStr>> {
    use DAE::Exp as E;
    let names_of = |ty: &DAE::Type| match ty {
        DAE::Type::T_ENUMERATION { names, .. } => Some((&**names).into_iter().cloned().collect()),
        _ => None,
    };
    match exp {
        E::CREF { ty, .. } | E::CAST { ty, .. } => names_of(ty),
        E::CALL { attr, .. } => names_of(&attr.ty),
        E::SHARED_LITERAL { exp, .. } => exp_enum_names(exp),
        _ => None,
    }
}

pub(super) fn exp_is_enumeration(exp: &DAE::Exp) -> bool {
    use DAE::Exp as E;
    let is_enum = |ty: &DAE::Type| matches!(ty, DAE::Type::T_ENUMERATION { .. });
    match exp {
        E::ENUM_LITERAL { .. } => true,
        E::CREF { ty, .. } | E::CAST { ty, .. } => is_enum(ty),
        E::CALL { attr, .. } => is_enum(&attr.ty),
        E::SHARED_LITERAL { exp, .. } => exp_is_enumeration(exp),
        _ => false,
    }
}
