//! Host-side facade over the engine-independent simulation driver.
//!
//! The driver itself now lives in `openmodelica_sim_meta::driver` so the exact
//! same code compiles into the in-wasm runtime (where the model's `functionODE`
//! etc. are reached via `call_indirect`, wasm→wasm). This module re-exports it and
//! wires the two host-only concerns the `no_std` driver can't own: the cancel
//! lifecycle (`metamodelica::cancel`) and routing a model `assert()` failure into
//! the compiler error buffer.

pub use openmodelica_sim_meta::driver::*;

// Cancel lifecycle stays with the shared `metamodelica::cancel` flag (the
// frontend/loader/backend flip the same one); the driver only polls it, via the
// hook installed in [`init_host_hooks`]. These re-exports keep the existing
// `CodegenWasmJit::{request_cancel,clear_cancel,set_cancel_poll}` callers working.
#[cfg(target_arch = "wasm32")]
pub use metamodelica::cancel::set_cancel_poll;
pub use metamodelica::cancel::{clear_cancel, request_cancel};
