//! Native platforms for a wasm FMU: `buildModelFMU(..., platforms={"wasm", "linux64"})`
//! adds, per platform, the component compiled ahead of time for that machine plus
//! the loader library that serves the FMI C API from it
//! (`openmodelica_fmi_ls_wasm_to_native`, which exports both 2.0 and 3.0).
//!
//! Compiling is pure computation — no linker, no toolchain, no host runtime — so
//! one machine cross-targets every platform, including from a browser: see
//! `precompile` below.

#[cfg(any(not(feature = "fmu-native"), target_arch = "wasm32"))]
use std::cell::Cell;

use metamodelica::Result;
#[cfg(not(target_arch = "wasm32"))]
use openmodelica_codegen::Codegen::platform::PLATFORMS;
use openmodelica_codegen::Codegen::platform::Platform;

/// The loader for this platform, if this omc can reach one: from
/// `lib/<libdir>/omc/` natively, from the web bundle through the host on wasm
/// ([`set_loader_source`]). Which exist is decided by `OMC_FMU_NATIVE_TARGETS`
/// when omc is built.
pub fn loader(p: &Platform) -> Option<Vec<u8>> {
    host_loader(p.fmi)
}

pub fn available() -> Vec<String> {
    let mut names = host_platforms();
    names.sort();
    names
}

/// Nothing to announce: this omc compiles in process.
#[cfg(all(feature = "fmu-native", not(target_arch = "wasm32")))]
pub fn preload_aot_compiler() {}

/// Compile `component` to machine code for `p`. The engine configuration must be
/// the loader's — a mismatch is rejected at load time, not here.
#[cfg(all(feature = "fmu-native", not(target_arch = "wasm32")))]
pub fn precompile(component: &[u8], p: &Platform) -> Result<Vec<u8>> {
    let mut cfg = wasmtime::Config::new();
    cfg.parallel_compilation(!super::entry::single_threaded());
    cfg.wasm_component_model(true);
    // A model with external "C" carries the `model_error` tag its call sites catch.
    cfg.wasm_exceptions(true);
    // The GC heap holds only exception objects; left to default it would reserve
    // another 4 GiB + guard per instance, like a linear memory.
    cfg.gc_heap_reservation(16 << 20);
    cfg.gc_heap_reservation_for_growth(16 << 20);
    cfg.gc_heap_guard_size(0);
    cfg.gc_heap_may_move(true);
    cfg.target(p.triple)
        .map_err(|_| "CodegenWasmJit: unknown target for the FMU platform")?;
    let engine = wasmtime::Engine::new(&cfg).map_err(|_| "CodegenWasmJit: cannot configure the FMU cross-compiler")?;
    engine.precompile_component(component).map_err(|e| {
        super::record_error(format!("CodegenWasmJit: compiling the FMU for {}: {e:#}", p.fmi));
        "CodegenWasmJit: cannot compile the component for the FMU platform"
    })
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static LOADER_FETCH: Cell<Option<fn(&str) -> Option<Vec<u8>>>> = const { Cell::new(None) };
    static LOADER_PLATFORMS: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(target_arch = "wasm32")]
pub fn set_loader_source(fetch: fn(&str) -> Option<Vec<u8>>, platforms: Vec<String>) {
    LOADER_FETCH.with(|f| f.set(Some(fetch)));
    LOADER_PLATFORMS.with(|p| *p.borrow_mut() = platforms);
}

#[cfg(target_arch = "wasm32")]
fn host_loader(platform: &str) -> Option<Vec<u8>> {
    LOADER_FETCH.with(|f| f.get())?(platform)
}

#[cfg(target_arch = "wasm32")]
fn host_platforms() -> Vec<String> {
    LOADER_PLATFORMS.with(|p| p.borrow().clone())
}

/// `lib/<libdir>/omc/fmu-loader<ext>`: that platform's shelf, not the host's.
#[cfg(not(target_arch = "wasm32"))]
fn loader_path(p: &Platform) -> std::path::PathBuf {
    let home = openmodelica_util::Settings::getInstallationDirectoryPath()
        .map(|p| p.to_string())
        .unwrap_or_default();
    std::path::PathBuf::from(home)
        .join("lib")
        .join(p.libdir)
        .join("omc")
        .join(format!("fmu-loader{}", p.ext))
}

#[cfg(not(target_arch = "wasm32"))]
fn host_loader(platform: &str) -> Option<Vec<u8>> {
    let p = PLATFORMS.iter().find(|p| p.fmi == platform)?;
    std::fs::read(loader_path(p)).ok()
}

#[cfg(not(target_arch = "wasm32"))]
fn host_platforms() -> Vec<String> {
    PLATFORMS
        .iter()
        .filter(|p| loader_path(p).is_file())
        .map(|p| p.fmi.to_owned())
        .collect()
}

/// An out-of-process compiler, for an omc that cannot link wasmtime in: the
/// browser one runs the same wasmtime built for wasm32-wasip1 in a worker,
/// because cranelift's `timing` reaches `Instant::now()`, which panics on
/// wasm32-unknown-unknown.
#[cfg(any(not(feature = "fmu-native"), target_arch = "wasm32"))]
type AotCompiler = fn(&[u8], &str) -> std::result::Result<Vec<u8>, String>;

#[cfg(any(not(feature = "fmu-native"), target_arch = "wasm32"))]
thread_local! {
    static AOT: Cell<Option<AotCompiler>> = const { Cell::new(None) };
    static AOT_PRELOAD: Cell<Option<fn()>> = const { Cell::new(None) };
}

#[cfg(any(not(feature = "fmu-native"), target_arch = "wasm32"))]
pub fn set_aot_compiler(compile: AotCompiler, preload: fn()) {
    AOT.with(|a| a.set(Some(compile)));
    AOT_PRELOAD.with(|p| p.set(Some(preload)));
}

/// Tell the host a native platform is coming, so it can start loading its
/// compiler while the model still builds. Idempotent.
#[cfg(any(not(feature = "fmu-native"), target_arch = "wasm32"))]
pub fn preload_aot_compiler() {
    if let Some(f) = AOT_PRELOAD.with(|p| p.get()) {
        f();
    }
}

#[cfg(any(not(feature = "fmu-native"), target_arch = "wasm32"))]
pub fn precompile(component: &[u8], p: &Platform) -> Result<Vec<u8>> {
    let Some(compile) = AOT.with(|a| a.get()) else {
        return Err("CodegenWasmJit: this omc cannot compile an FMU for a native platform; \
                    export it with a native omc, or ask only for platforms={\"wasm\"}");
    };
    compile(component, p.triple).map_err(|e| {
        super::record_error(format!("CodegenWasmJit: compiling the FMU for {}: {e}", p.fmi));
        "CodegenWasmJit: cannot compile the component for the FMU platform"
    })
}
