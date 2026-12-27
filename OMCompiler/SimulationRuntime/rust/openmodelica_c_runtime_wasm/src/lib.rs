//! The wasm-jit runtime module. The runtime is SimulationRuntime/c, which
//! `build.rs` compiles; the crates below are the Rust that it calls.

#![cfg(target_arch = "wasm32")]

extern crate omc_result;
extern crate openmodelica_lapack;
