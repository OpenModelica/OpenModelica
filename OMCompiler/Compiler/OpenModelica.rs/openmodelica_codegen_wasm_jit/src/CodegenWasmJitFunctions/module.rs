//! Wasm function indices and signatures of the generated functions.

use super::*;

/// Everything the second pass needs to resolve a `CALL` to another generated
/// function: its final wasm function index and signature.
pub(crate) struct FnInfo {
    pub(crate) index: u32,
    pub(crate) sig: FnSig,
}

/// The mangled name and wasm signature of a generated function.
pub(crate) fn function_signature(f: &SimCodeFunction::Function::Function) -> Result<(String, FnSig)> {
    use SimCodeFunction::Function::Function as F;
    match f {
        F::FUNCTION {
            name,
            outVars,
            functionArguments,
            ..
        } => {
            let params = var_sigtys(functionArguments)?;
            let results = var_sigtys(outVars)?;
            Ok((mangle(name)?, FnSig { params, results }))
        }
        // A known scalar-math `external "C"`/"builtin" function is lowered to a
        // wasm function calling the corresponding host import ([Approach C]).
        // A known scalar-math external, or a general external scalar function
        // (routed to an `ext.<extName>` host import). Both expose the Modelica
        // wrapper's own signature (funArgs -> outVars).
        F::EXTERNAL_FUNCTION {
            name, outVars, funArgs, ..
        } if external_known(f) || external_general(f) => {
            let params = var_sigtys(funArgs)?;
            let results = var_sigtys(outVars)?;
            Ok((mangle(name)?, FnSig { params, results }))
        }
        _ => {
            return Err(
                "CodegenWasmJit: only plain Modelica/MetaModelica FUNCTIONs and known scalar-math external functions are supported",
            );
        }
    }
}
