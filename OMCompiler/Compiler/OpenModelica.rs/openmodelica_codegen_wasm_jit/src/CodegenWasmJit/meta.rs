//! `SimMeta` construction: units, start/parameter tables, attribute logs and
//! the relation/zero-crossing descriptions.

use super::*;

/// The mangled name of an external object's destructor (`<class>.destructor`), for
/// looking up its compiled wasm function. `sv` must be an `extObjVars` entry
/// (`T_COMPLEX`/`EXTERNAL_OBJ`); mirrors `SimCodeFunctionUtil.addDestructor`.
pub(super) fn extobj_destructor_key(sv: &SimCodeVar::SimVar) -> Result<String> {
    let path = match &*sv.type_ {
        DAE::Type::T_COMPLEX {
            complexClassType: openmodelica_frontend_types::ClassInf::State::EXTERNAL_OBJ { path },
            ..
        } => path.clone(),
        _ => return Err("CodegenWasmJit: external object variable has a non-EXTERNAL_OBJ type"),
    };
    let dpath = openmodelica_frontend_dump::AbsynUtil::joinPaths(
        path,
        metamodelica::Ref::new(openmodelica_ast::Absyn::Path::IDENT {
            name: arcstr::literal!("destructor"),
        }),
    )?;
    crate::CodegenWasmJitFunctions::mangle(&dpath)
}
