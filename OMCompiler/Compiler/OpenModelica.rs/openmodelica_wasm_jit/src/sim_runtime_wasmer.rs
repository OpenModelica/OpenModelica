//! The wasmer engine a run of the wasm runtime module compiles on: the
//! browser's own `WebAssembly`.

use std::sync::OnceLock;

/// The compiled-module type for this backend; `CodegenWasmJit::SimModel` stores
/// it backend-agnostically as `sim_runtime::Module`.
pub(crate) type Module = wasmer::Module;

/// One process-wide wasmer `Engine` (native `sys`/cranelift backend), so the
/// (model-independent) runtime module can be JIT-compiled once and reused, and
/// so model modules built on background threads share the same engine the run
/// instantiates them on. Cloning an `Engine` is a cheap handle copy; a module
/// compiled with one clone instantiates in any `Store` built from another.
#[cfg(not(target_arch = "wasm32"))]
pub fn sim_engine() -> &'static wasmer::Engine {
    use wasmer::sys::{Cranelift, CraneliftOptLevel, EngineBuilder};
    static ENGINE: OnceLock<wasmer::Engine> = OnceLock::new();
    ENGINE.get_or_init(|| {
        let mut compiler = Cranelift::default();
        // Experimental opt-level override; default is cranelift's `Speed`.
        // (wasmer compiles module functions in parallel and exposes no knob for it,
        // so `-n=1` only stops the precompile, not this.)
        match std::env::var("OMC_WASM_OPT_LEVEL").as_deref() {
            Ok("none") => {
                compiler.opt_level(CraneliftOptLevel::None);
            }
            Ok("speed_and_size") => {
                compiler.opt_level(CraneliftOptLevel::SpeedAndSize);
            }
            _ => {}
        }
        EngineBuilder::new(compiler).engine().into()
    })
}

/// wasm build: the `js` backend has no cranelift compiler to configure; module
/// compilation is forwarded to the host JS `WebAssembly` engine. `Engine` is the
/// default js engine.
#[cfg(target_arch = "wasm32")]
pub fn sim_engine() -> &'static wasmer::Engine {
    static ENGINE: OnceLock<wasmer::Engine> = OnceLock::new();
    ENGINE.get_or_init(wasmer::Engine::default)
}

/// wasmer has no epoch interruption, so there is no hard `-alarm` to install.
pub fn set_alarm(_seconds: Option<u32>) {}

/// wasmer-js replaces the browser's `CompileError` message with "Unknown
/// validation error", so compile through `WebAssembly.Module` directly.
#[cfg(target_arch = "wasm32")]
pub(crate) fn module_from_binary(wasm: &[u8]) -> std::result::Result<wasmer::Module, String> {
    use wasm_bindgen::JsCast;
    match js_sys::WebAssembly::Module::new(&js_sys::Uint8Array::from(wasm).into()) {
        Ok(m) => Ok((m, wasm).into()),
        Err(e) => Err(e
            .dyn_ref::<js_sys::Error>()
            .map_or_else(|| format!("{e:?}"), |e| String::from(e.to_string()))),
    }
}

/// One engine, whatever the module: nothing to select.
pub fn select_engine_for(_wasm: &[u8]) {}

/// The bytes of the NUL-terminated string at `ptr`, without the NUL.
pub(crate) fn read_cstr_bytes(view: &wasmer::MemoryView, ptr: u64) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = ptr;
    while let Ok(b) = view.read_u8(at) {
        if b == 0 {
            break;
        }
        out.push(b);
        at += 1;
    }
    out
}

pub(crate) fn read_cstr(mem: &wasmer::Memory, store: &impl wasmer::AsStoreRef, ptr: u32) -> String {
    let view = mem.view(store);
    let mut bytes = Vec::new();
    let mut a = ptr as u64;
    let mut b = [0u8; 1];
    while bytes.len() < 65536 && view.read(a, &mut b).is_ok() && b[0] != 0 {
        bytes.push(b[0]);
        a += 1;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Only the wasmtime backend keeps an on-disk artifact cache.
pub fn precompile_fixed_blobs(_dir: &std::path::Path, _prune: bool) -> std::result::Result<Vec<String>, String> {
    Ok(Vec::new())
}

pub fn precompile_libraries(_dirs: &[std::path::PathBuf]) -> std::result::Result<Vec<String>, String> {
    Ok(Vec::new())
}

/// No artifacts to keep, so nowhere to keep them.
pub fn aot_cache_dir() -> std::path::PathBuf {
    std::env::temp_dir()
}
