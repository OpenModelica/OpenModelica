//! External function classification: known, shared and general externals,
//! declined reasons, import signatures.

use super::*;

/// The declared-output slot an `extArgs` entry writes, 1-based as `SimExtArg`
/// records it; 0 for an input-side argument. `isInput` does *not* answer this: a
/// protected `biVars` local is `isInput = false, outputIndex = 0` and passed in.
pub(super) fn ext_arg_output_index(a: &SimCodeFunction::SimExtArg::SimExtArg) -> usize {
    use SimCodeFunction::SimExtArg::SimExtArg as A;
    match a {
        A::SIMEXTARG { outputIndex, .. } | A::SIMEXTARGSIZE { outputIndex, .. } => (*outputIndex).max(0) as usize,
        _ => 0,
    }
}

/// The external calling convention of `language`, or `None` for one we do not
/// lower. `"BUILTIN"` shares C's convention, as in `extFunCall`.
fn ext_lang(language: &str) -> Option<ExtLang> {
    match language {
        "C" | "BUILTIN" => Some(ExtLang::C),
        "FORTRAN 77" => Some(ExtLang::Fortran77),
        _ => None,
    }
}

thread_local! {
    /// Externals left out of the module, by Modelica identifier, with why. A call
    /// to one reports that instead of failing as an unknown builtin — the name
    /// reaching [`compile_math_builtin`] looks the same either way.
    static DECLINED_EXTERNALS: std::cell::RefCell<HashMap<String, String>> =
        std::cell::RefCell::new(HashMap::default());
}

pub(super) fn declined_external_reason(ident: &str) -> Option<String> {
    DECLINED_EXTERNALS.with(|d| d.borrow().get(ident).cloned())
}

/// The C-call shape ([`ExtCallSig`]) of a general external function, for its
/// `ext.<extName>` import. Distinct from [`function_signature`] (the Modelica
/// wrapper's own signature).
pub(crate) fn external_import_sig(f: &SimCodeFunction::Function::Function) -> Result<ExtCallSig> {
    use SimCodeFunction::SimExtArg::SimExtArg as A;
    let SimCodeFunction::Function::Function::EXTERNAL_FUNCTION {
        extName,
        extArgs,
        extReturn,
        language,
        includes,
        ..
    } = f
    else {
        return Err("CodegenWasmJit: external_import_sig on a non-external function");
    };
    let lang = ext_lang(language).ok_or("CodegenWasmJit: unsupported external language")?;
    let mut args: Vec<(SigTy, bool)> = Vec::new();
    let mut by_ref: Vec<bool> = Vec::new();
    for a in &**extArgs {
        let ty = match &**a {
            // A `size(array, dim)` argument is a C `int` dimension (input).
            A::SIMEXTARGSIZE { .. } => SigTy::Int,
            A::SIMEXTARG { type_, .. } | A::SIMEXTARGEXP { type_, .. } => sig_ty(type_)?,
            _other => return Err("CodegenWasmJit: unsupported external-call argument"),
        };
        // A protected variable: MLS 3.7, section 12.9.1 passes it as an output.
        by_ref.push(matches!(
            &**a,
            A::SIMEXTARG {
                isInput: false,
                outputIndex: 0,
                ..
            }
        ));
        args.push((ty, ext_arg_output_index(a) != 0));
    }
    let ret = match &**extReturn {
        A::SIMNOEXTARG => None,
        A::SIMEXTARG { type_, .. } => Some(sig_ty(type_)?),
        _other => return Err("CodegenWasmJit: unsupported external return"),
    };
    // Fortran symbols carry a trailing underscore, as `extFunCallF77` emits.
    let name = match lang {
        ExtLang::C => extName.to_string(),
        ExtLang::Fortran77 => format!("{extName}_"),
    };
    Ok(ExtCallSig {
        name,
        lang,
        args,
        by_ref,
        ret,
        declare: includes.is_empty(),
    })
}
