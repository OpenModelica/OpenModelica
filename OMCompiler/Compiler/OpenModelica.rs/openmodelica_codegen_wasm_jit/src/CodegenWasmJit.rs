// Manually written file (the `CodegenWasmJit` MetaModelica package is a
// placeholder; see HANDWRITTEN_TOP_PACKAGES in mmtorust/src/codegen.rs).
//
// The `wasm-jit` target: `openmodelica_codegen` compiles the model to a PIC wasm
// side module, run here against the C simulation runtime compiled to wasm
// (`c_model`). A wasm FMU links the same model with the FMI build of that runtime
// into an fmi-ls-wasm component (`c_fmu`).

#![allow(non_snake_case)]

use std::sync::Arc;
use std::sync::{Mutex, OnceLock};

use arcstr::ArcStr;
use metamodelica::List;
use metamodelica::Result;

use openmodelica_codegen::Codegen::{self, HashMap, HashSet, function_path, lst, model_name_prefix, record_error};
#[cfg(not(target_arch = "wasm32"))]
use openmodelica_external_c::ExtCallSig;
use openmodelica_sim_meta::SolveStats;
use openmodelica_sim_meta::omclog;
use openmodelica_sim_meta::simflags;
use openmodelica_simcode_types::SimCode;
use openmodelica_simcode_types::SimCodeFunction;
use openmodelica_wasm_jit::model::ExtLibrary;
use openmodelica_wasm_jit::sim_driver;
use openmodelica_wasm_jit::{LIBC_PIC, USERTAB_DYLINK, WASI_P1_ADAPTER};

// On wasm32 wasmtime has no backend, so `engine-wasmer` is mandatory there.
#[cfg(all(feature = "jit", target_arch = "wasm32", not(feature = "engine-wasmer")))]
compile_error!(
    "openmodelica_codegen_wasm_jit: the wasm32 target requires `engine-wasmer` (wasmtime has no wasm backend)"
);

// MetaModelica-facing entry points.
mod entry;
pub use entry::*;
mod precompile;
pub use precompile::*;

mod c_model;

// The wasm FMU: its component, and that compiled for native platforms.
mod c_fmu;
pub use c_fmu::emitFmu;
pub(crate) mod native_fmu;

// Running an exported wasm FMU.
#[cfg(all(feature = "artifact", not(target_arch = "wasm32")))]
pub(crate) mod artifact;
#[cfg(all(
    feature = "artifact",
    feature = "jit",
    not(feature = "engine-wasmer"),
    not(target_arch = "wasm32")
))]
mod linked_fmi;

// The init files of the translated models, and the last run's captured result
// series (the web plot API reads them).
mod registry;
pub use registry::*;

#[cfg(feature = "jit")]
mod session;
#[cfg(feature = "jit")]
pub use session::{last_sim_log, sim_advance, sim_free, sim_start};

// Simulation flags: solver capabilities, `-s` vocabulary, the FMU flag
// vocabulary (`fmuAcceptsFlag`, CS solvers, platforms), simflags parsing.
mod flags;
pub use flags::*;

// Hooks the embedding installs (web API): `SimStatus`, cancel, clock,
// FMU AOT/loader sources, and the no-engine stubs of the session API.
mod host_hooks;
pub use host_hooks::*;

// The model's own `external "C"` libraries: resolving `Library`/`Include`
// annotations, compiling include sources, dylink needs, search paths.
mod ext_libs;
use ext_libs::*;
mod prebuilt;
use prebuilt::*;
mod wasm_rewrite;
use wasm_rewrite::*;

mod zip;
use zip::*;
