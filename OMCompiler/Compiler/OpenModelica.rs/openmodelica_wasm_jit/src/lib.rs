//! Host-side wasm-jit execution engine for OpenModelica.

pub mod blobs;
pub use blobs::*;

/// Whether the wasip1 runtimes in [`blobs`] have the real SUNDIALS/KLU linked in
/// (the build script cross-compiled the archives), so `-lss=klu` can be served.
pub const SUNDIALS: bool = cfg!(sundials);

/// The runtime module's `omc_libm` as the browser serves it: the `libm` crate,
/// which is also what Rust's own wasm32 math is. `$m!` gets `"name": function`
/// pairs; function items, since the browser's wasmer panics on a `fn` pointer.
macro_rules! portable_libm {
    ($m:ident) => {
        $m!(
            "sin": libm::sin,
            "cos": libm::cos,
            "tan": libm::tan,
            "asin": libm::asin,
            "acos": libm::acos,
            "atan": libm::atan,
            "sinh": libm::sinh,
            "cosh": libm::cosh,
            "tanh": libm::tanh,
            "asinh": libm::asinh,
            "acosh": libm::acosh,
            "atanh": libm::atanh,
            "exp": libm::exp,
            "exp2": libm::exp2,
            "expm1": libm::expm1,
            "log": libm::log,
            "log2": libm::log2,
            "log10": libm::log10,
            "log1p": libm::log1p,
            "cbrt": libm::cbrt,
            "pow": libm::pow,
            "atan2": libm::atan2,
            "hypot": libm::hypot,
        )
    };
}

pub mod dylink;
pub mod model;
#[cfg(not(target_arch = "wasm32"))]
pub use openmodelica_ext_native::marshal;

// A wasm trap collapses to the crate's `&'static str` error on the way out of the
// engine, losing the trap kind and the backtrace. The engine parks its message
// here for the caller that gives up on the run to add to the Error buffer.
std::thread_local! {
    static ENGINE_ERROR_DETAIL: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(feature = "jit")]
pub mod host;

#[cfg(all(feature = "jit", not(target_arch = "wasm32")))]
mod engine_config;
#[cfg(all(feature = "jit", not(target_arch = "wasm32")))]
pub use engine_config::tune_memory;

// Running one simulation in a child process, for a model whose `external "C"`
// reaches code the wasm sandbox does not hold.
pub mod isolate;

// A thin facade over openmodelica_sim_meta::driver.
pub mod sim_driver;
#[cfg(all(feature = "jit", not(feature = "engine-wasmer"), not(target_arch = "wasm32")))]
#[path = "sim_runtime_wasmtime.rs"]
pub mod sim_runtime;
#[cfg(all(feature = "jit", any(feature = "engine-wasmer", target_arch = "wasm32")))]
#[path = "sim_runtime_wasmer.rs"]
pub mod sim_runtime;
#[cfg(not(feature = "jit"))]
#[path = "sim_runtime_stub.rs"]
pub mod sim_runtime;
#[cfg(feature = "jit")]
#[path = "wasi_shim.rs"]
pub mod wasi_shim;

// Loading shared libraries under wasmer, and the compile-time `external "C"`
// evaluation that is the one host with no simulation behind it. Only a wasm omc
// needs them: a native one has dlopen and libffi.
#[cfg(all(feature = "jit", not(feature = "engine-wasmer"), not(target_arch = "wasm32")))]
pub mod c_fmu_host;
#[cfg(all(feature = "jit", not(feature = "engine-wasmer"), not(target_arch = "wasm32")))]
pub mod c_host;
#[cfg(all(feature = "jit", target_arch = "wasm32"))]
#[path = "c_host_wasmer.rs"]
pub mod c_host;
#[cfg(all(feature = "jit", any(not(feature = "engine-wasmer"), target_arch = "wasm32")))]
mod c_run;
#[cfg(all(feature = "jit", not(feature = "engine-wasmer"), not(target_arch = "wasm32")))]
#[path = "dylink_wasmtime.rs"]
pub mod dylink_engine;
#[cfg(all(feature = "jit", target_arch = "wasm32"))]
#[path = "dylink_wasmer.rs"]
pub mod dylink_wasmer;
#[cfg(all(feature = "jit", target_arch = "wasm32"))]
pub mod ext_eval;
#[cfg(all(feature = "jit", not(feature = "engine-wasmer"), not(target_arch = "wasm32")))]
mod ipopt_host;
