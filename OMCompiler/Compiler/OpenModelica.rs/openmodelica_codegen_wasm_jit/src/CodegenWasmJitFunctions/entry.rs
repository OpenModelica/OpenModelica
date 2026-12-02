//! MetaModelica entry points: `prebuiltExternalsABI`, `precompilePrebuiltModules`.

use super::*;

/// `CodegenWasmJitFunctions.prebuiltExternalsABI`: what `installPackage` fetches
/// prebuilt modules for: for the wasm-jit target, and always in an omc that
/// cannot compile `Include` sources.
pub fn prebuiltExternalsABI() -> i32 {
    let wasm_jit = openmodelica_util::Config::simCodeTarget().is_ok_and(|t| &*t == "wasm-jit");
    if wasm_jit || !crate::CodegenWasmJit::native_externals_allowed() {
        crate::CodegenWasmJit::PREBUILT_ABI as i32
    } else {
        0
    }
}

/// `CodegenWasmJitFunctions.precompilePrebuiltModules`. Best effort.
pub fn precompilePrebuiltModules(libraryDirs: List<ArcStr>) {
    if libraryDirs.is_empty() {
        return;
    }
    let dirs: Vec<std::path::PathBuf> = libraryDirs.iter().map(|d| std::path::PathBuf::from(&**d)).collect();
    if let Err(e) = openmodelica_wasm_jit::sim_runtime::precompile_libraries(&dirs) {
        let _ = openmodelica_util::Error::addCompilerWarning(ArcStr::from(format!(
            "Could not precompile the prebuilt wasm modules: {e}"
        )));
    }
}
