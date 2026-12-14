//! Small shared helpers: list iteration, constant folding of literal
//! expressions, expression dumping, file output.

use super::*;

/// Iterate a MetaModelica `List` (which is `IntoIterator` by reference, not via
/// an `.iter()` method).
pub(crate) fn lst<T: Clone>(l: &List<T>) -> impl Iterator<Item = &T> {
    l.iter()
}

/// Iterate a `SimVar` list by the records themselves.
pub(crate) fn svs(l: &List<metamodelica::Ref<SimCodeVar::SimVar>>) -> impl Iterator<Item = &SimCodeVar::SimVar> {
    l.iter().map(|v| &**v)
}

/// Record the reason as an `INTERNAL_ERROR` so `getErrorString()` (and OMEdit)
/// show it and the scripting layer treats the build as failed. Does NOT panic: a
/// panic traps the wasm instance, after which the buffered error can't be read
/// back (the web omc then reports a bare "Translation failed"). Callers return
/// after this instead — an unsupported construct is a normal failure, not a crash.
/// The position is the Rust call site, as `sourceInfo()` gives a MetaModelica
/// `addInternalError`.
#[track_caller]
pub(crate) fn record_error(msg: String) {
    let loc = std::panic::Location::caller();
    let _ = openmodelica_util::Error::addInternalError(
        ArcStr::from(msg.as_str()),
        metamodelica::SourceInfo {
            fileName: ArcStr::from(loc.file()),
            isReadOnly: false,
            lineNumberStart: loc.line() as i32,
            columnNumberStart: loc.column() as i32,
            lineNumberEnd: loc.line() as i32,
            columnNumberEnd: loc.column() as i32,
            lastModification: metamodelica::OrderedFloat(0.0),
        },
    );
}

/// A fresh `T_REAL` type for synthesizing the lhs `CREF` expression of a simple
/// assignment (the type is not consulted on the simulation cref path).
pub(crate) fn t_real() -> metamodelica::Ref<DAE::Type> {
    metamodelica::Ref::new(DAE::Type::T_REAL {
        varLst: metamodelica::nil(),
    })
}

pub(crate) fn count<T: Clone>(list: &List<T>) -> usize {
    lst(list).count()
}
