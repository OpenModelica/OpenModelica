// The types of function references (`function f(w=3)` passed to a
// `partialScalarFunction` formal): what the holder may call. `c_closures`
// lowers the references themselves.

use std::sync::Arc;

use arcstr::ArcStr;
use metamodelica::{List, Result};
use openmodelica_frontend_types::DAE;
use openmodelica_simcode_types::SimCodeFunction;

use super::{SigTy, sig_ty, var_sigtys};

/// The `SigTy` of a `FUNCTION_PTR` function argument — what its holder may call.
pub(crate) fn function_ptr_sigty(
    tys: &List<metamodelica::Ref<DAE::Type>>,
    args: &List<metamodelica::Ref<SimCodeFunction::Variable::Variable>>,
) -> Result<SigTy> {
    let results: Result<Vec<SigTy>> = (&**tys).into_iter().map(|t| sig_ty(t)).collect();
    Ok(SigTy::Func {
        params: Arc::new(var_sigtys(args)?),
        results: Arc::new(results?),
    })
}

/// The `T_FUNCTION` inside a `T_FUNCTION_REFERENCE_VAR`/`_FUNC` wrapper.
fn function_type(ty: &DAE::Type) -> Result<&DAE::Type> {
    match ty {
        DAE::Type::T_FUNCTION_REFERENCE_VAR { functionType }
        | DAE::Type::T_FUNCTION_REFERENCE_FUNC { functionType, .. } => Ok(functionType),
        DAE::Type::T_FUNCTION { .. } => Ok(ty),
        _other => Err("Codegen: not a function-reference type"),
    }
}

/// Whether a partial application with this `origType` applies a function variable.
pub(crate) fn applies_variable(orig: &DAE::Type) -> bool {
    matches!(function_type(orig), Ok(DAE::Type::T_FUNCTION { functionAttributes, .. })
        if functionAttributes.isFunctionPointer)
}

/// The formal-argument names of a function type, in declaration order.
pub(crate) fn func_arg_names(ty: &DAE::Type) -> Result<Vec<ArcStr>> {
    let DAE::Type::T_FUNCTION { funcArg, .. } = function_type(ty)? else {
        return Err("Codegen: function reference without a function type");
    };
    Ok((&**funcArg).into_iter().map(|a| a.name.clone()).collect())
}

/// The residual signature a function-reference expression's value is called with.
pub(crate) fn reference_sigty(ty: &DAE::Type) -> Result<SigTy> {
    let DAE::Type::T_FUNCTION {
        funcArg,
        funcResultType,
        ..
    } = function_type(ty)?
    else {
        return Err("Codegen: function reference without a function type");
    };
    let params: Result<Vec<SigTy>> = (&**funcArg).into_iter().map(|a| sig_ty(&a.ty)).collect();
    let results = match &**funcResultType {
        DAE::Type::T_NORETCALL { .. } => Vec::new(),
        DAE::Type::T_TUPLE { types, .. } => (&**types).into_iter().map(|t| sig_ty(t)).collect::<Result<Vec<_>>>()?,
        other => vec![sig_ty(other)?],
    };
    Ok(SigTy::Func {
        params: Arc::new(params?),
        results: Arc::new(results),
    })
}
