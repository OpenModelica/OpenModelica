//! Calling external C: shared-memory marshalling, known externals, general
//! externals, native externals, error catching.

use super::*;

thread_local! {
    /// When set, `external` calls take the real C/Fortran argument list instead
    /// of the host-trampoline shape ([`emit_shared_external_call`]): a wasm FMU,
    /// where model, runtime and the external libraries share one memory.
    pub(super) static EXTERNALS_SHARED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// The shared-memory externals the host serves from native code; their stub
    /// marshals from runtime handles, so a String or array passes as the handle.
    static NATIVE_EXTERNALS: std::cell::RefCell<HashSet<String>> = std::cell::RefCell::new(HashSet::default());
}

thread_local! {
    /// The `model_error` tag, while lowering a module that catches an external
    /// `ModelicaError` rather than letting it trap.
    static EXT_ERROR_CATCH: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

thread_local! {
    /// The tag a failed `assert()` throws, while lowering a module whose entry points
    /// are guarded. Unset where a trap is the end of the run anyway, so C's
    /// `unreachable` is enough.
    static ASSERT_THROW_TAG: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

thread_local! {
    /// Catch with the legacy `try`/`catch` instead of `try_table`.
    static LEGACY_EH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
