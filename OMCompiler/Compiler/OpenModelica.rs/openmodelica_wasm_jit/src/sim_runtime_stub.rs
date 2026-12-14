//! No-engine stub of [`crate::sim_runtime`], selected when the crate is built
//! without the `jit` feature.

pub fn set_alarm(_seconds: Option<u32>) {}

/// One engine, whatever the module: nothing to select.
pub fn select_engine_for(_wasm: &[u8]) {}

/// No engine here, so nothing to precompile.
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
