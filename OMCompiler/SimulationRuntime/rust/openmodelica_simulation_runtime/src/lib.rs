//! `libSimulationRuntimeRust`: the simulation runtime behind `--simCodeTarget=C+Rust`.
//!
//! The C code generator's output is unchanged; this library provides the runtime
//! half of its ABI. Simulation itself is the same Rust the `wasm-jit` target runs:
//! [`openmodelica_sim_meta::driver`] over [`openmodelica_solvers`], reached through
//! a [`SimEngine`](openmodelica_sim_meta::driver::SimEngine) that calls the model
//! through `data->callback` (src/engine.rs).

#![allow(non_snake_case)]
// Without `standalone` the executable's half is gated out, and what only it
// reached is unused rather than deleted.
#![cfg_attr(not(feature = "standalone"), allow(dead_code))]

#[allow(non_camel_case_types, non_snake_case, dead_code)]
pub mod abi {
    //! Rust mirrors of the C runtime's ABI: `src/abi.rs` with the padding of
    //! `OMC_W` (util/omc_abi.h) that `build.rs` adds.
    include!(concat!(env!("OUT_DIR"), "/abi.rs"));
}
mod data;
mod datarecon;
mod engine;
mod equation_info;
mod fmi;
#[cfg(feature = "fmi")]
mod fmi2_capi;
#[cfg(feature = "fmi")]
mod fmi3_capi;
mod fmi_der;
#[cfg(feature = "fmi")]
mod fmi_host;
#[cfg(feature = "fmi")]
mod fmi_native;
mod fmi_vrs;
#[cfg(feature = "standalone")]
mod help;
#[cfg(feature = "standalone")]
mod iif;
mod init_bin;
mod linearize;
mod meta;
mod mixed;
mod model_data;
mod nls;
mod operators;
mod optimization;
mod parmod;
#[cfg(feature = "standalone")]
mod port;
#[cfg(feature = "standalone")]
mod run;
#[cfg(shim_trampolines)]
mod shim_export;
mod spatial;
mod stateset;
mod support;
mod sync;
mod systems;

/// C's `raiseStreamPrint`: report on `OMC_LOG_ASSERT` and raise the error for
/// the caller's check.
pub(crate) fn raise(threadData: *mut abi::threadData_t, msg: &str) {
    support::raise_stream(threadData, msg)
}
