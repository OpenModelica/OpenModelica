//! Import tables: env builtins, env extras, runtime primitives, global
//! indices, name mangling.

use super::*;

/// Host-imported math builtins, in a fixed order so their wasm function indices
/// are stable: index `i` is `BUILTINS[i]`. Every generated module imports all
/// of them from module `"env"` (the runtime `Linker` provides them all); unused
/// imports cost nothing at runtime. Builtins implementable with a single wasm
/// instruction (`sqrt`, `abs`, `floor`, `ceil`, `min`, `max`, …) are emitted
/// inline instead and are not in this table.
pub(crate) const BUILTINS: &[(&str, &[WTy], WTy)] = &[
    ("pow", &[WTy::F64, WTy::F64], WTy::F64),
    ("atan2", &[WTy::F64, WTy::F64], WTy::F64),
    ("sin", &[WTy::F64], WTy::F64),
    ("cos", &[WTy::F64], WTy::F64),
    ("tan", &[WTy::F64], WTy::F64),
    ("asin", &[WTy::F64], WTy::F64),
    ("acos", &[WTy::F64], WTy::F64),
    ("atan", &[WTy::F64], WTy::F64),
    ("sinh", &[WTy::F64], WTy::F64),
    ("cosh", &[WTy::F64], WTy::F64),
    ("tanh", &[WTy::F64], WTy::F64),
    ("exp", &[WTy::F64], WTy::F64),
    ("log", &[WTy::F64], WTy::F64),
    ("log10", &[WTy::F64], WTy::F64),
    // libm functions reached as `external "C"` math functions (these are *not*
    // inlined to a Modelica builtin by the frontend, unlike sin/cos/exp/…), routed
    // to the host's libm via `external_function` lowering.
    ("cbrt", &[WTy::F64], WTy::F64),
    ("expm1", &[WTy::F64], WTy::F64),
    ("log1p", &[WTy::F64], WTy::F64),
    ("exp2", &[WTy::F64], WTy::F64),
    ("log2", &[WTy::F64], WTy::F64),
    ("asinh", &[WTy::F64], WTy::F64),
    ("acosh", &[WTy::F64], WTy::F64),
    ("atanh", &[WTy::F64], WTy::F64),
    ("hypot", &[WTy::F64, WTy::F64], WTy::F64),
    ("fmod", &[WTy::F64, WTy::F64], WTy::F64),
];

pub(super) fn builtin_index(name: &str) -> Option<u32> {
    BUILTINS.iter().position(|(n, _, _)| *n == name).map(|i| i as u32)
}

/// Lowering for a layout other than the C data types, which declines.
pub(crate) fn unsupported<T>(what: &str) -> Result<T> {
    note_decline(|| what.to_string());
    Err("CodegenNative: not lowered for the C data types")
}

/// `_`-mangled name of a function path, matching `CevalScript`'s
/// `generateFunctionName` (`AbsynUtil.pathStringUnquoteReplaceDot(path, "_")`).
/// Used as the key that resolves a `CALL` to one of the generated functions.
pub(crate) fn mangle(path: &Absyn::Path) -> Result<String> {
    Ok(
        AbsynUtil::pathStringUnquoteReplaceDot(&metamodelica::Ref::new(path.clone()), arcstr::literal!("_"))?
            .to_string(),
    )
}
