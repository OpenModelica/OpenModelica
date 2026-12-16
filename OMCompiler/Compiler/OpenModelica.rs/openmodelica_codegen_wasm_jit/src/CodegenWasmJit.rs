// Manually written file (the `CodegenWasmJit` MetaModelica package is a
// placeholder; see HANDWRITTEN_TOP_PACKAGES in mmtorust/src/codegen.rs).
//
// Simulation half of the `wasm-jit` target: the model's code, lowered from the
// SimCode on the C data types (the lowering `--simCodeTarget=cranelift` uses),
// as a PIC wasm side module (`wasm_obj`), run against the C+Rust simulation
// runtime compiled to wasm (`c_model`). A wasm FMU links the same model with the
// runtime's FMI build into an fmi-ls-wasm component (`c_fmu`).

#![allow(non_snake_case)]

use crate::CodegenWasmJitFunctions::{HashMap, HashSet};
use crate::CodegenWasmJitFunctions::{SimOff, plain_off};
use std::sync::Arc;
use std::sync::{Mutex, OnceLock};

use arcstr::ArcStr;
use metamodelica::List;
use metamodelica::Result;
use wasm_encoder as we;

use openmodelica_backend_types::BackendDAE;
use openmodelica_frontend_dump::ComponentReferenceBasics;
use openmodelica_frontend_types::DAE;
use openmodelica_simcode_types::SimCode;
use openmodelica_simcode_types::SimCodeFunction;
use openmodelica_simcode_types::SimCodeVar;

#[cfg(not(target_arch = "wasm32"))]
use crate::CodegenWasmJitFunctions::ExtCallSig;
use crate::CodegenWasmJitFunctions::{
    AliasTarget, ArrayGroup, FnCtx, KeyTable, ScatterGroup, SimCtx, SimSlot, SlotMap, StartExps, StartSlot, VarTable,
    WTy, backup_known_outputs, emit_entwined_assign, emit_generic_assign, emit_resizable_assign,
    emit_resizable_entwined_assign, restore_known_outputs, sim_cref_key, split_elem_key,
};

use openmodelica_sim_meta::omclog;
use openmodelica_sim_meta::simflags;
use openmodelica_sim_meta::{MetaKind as ResultKind, MetaVar as ResultVar, Neg, VarArray, VarTy, var_filter};
/// The codegen's layout: its offsets may be tagged (`CodegenWasmJitFunctions::sizes`).
pub(crate) type SimLayout = openmodelica_sim_meta::Layout<SimOff>;

pub(crate) use openmodelica_wasm_jit::model::{EditableParam, ExtLibrary};
use openmodelica_wasm_jit::sim_driver;

#[path = "CodegenWasmJit/native_fmu.rs"]
pub(crate) mod native_fmu;

#[cfg(all(feature = "artifact", not(target_arch = "wasm32")))]
#[path = "CodegenWasmJit/artifact.rs"]
pub(crate) mod artifact;
#[cfg(all(
    feature = "artifact",
    feature = "jit",
    not(feature = "engine-wasmer"),
    not(target_arch = "wasm32")
))]
#[path = "CodegenWasmJit/linked_fmi.rs"]
mod linked_fmi;

pub(crate) use openmodelica_sim_meta::SolveStats;
use openmodelica_wasm_jit::{LIBC_PIC, USERTAB_DYLINK, WASI_P1_ADAPTER};
#[cfg(feature = "jit")]
pub use session::{last_sim_log, sim_advance, sim_free, sim_start};

// Small shared helpers: list iteration, constant folding of literal
// expressions, expression dumping, file output.
#[path = "CodegenWasmJit/util.rs"]
mod util;
pub(crate) use util::*;

// Process-wide state: the translated models by prefix, the FMU kernels, and
// the last run's captured result series (the web plot API reads them).
#[path = "CodegenWasmJit/registry.rs"]
mod registry;
pub use registry::*;

// A model with the C data types and `DATA`: native code for cranelift, a
// wasm module for wasm-jit.
#[path = "CodegenWasmJit/c_fmu.rs"]
mod c_fmu;
#[path = "CodegenWasmJit/c_model.rs"]
mod c_model;
pub use c_fmu::emitFmu;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
#[path = "CodegenWasmJit/c_src.rs"]
mod c_src;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
#[path = "CodegenWasmJit/clif.rs"]
mod clif;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
#[path = "CodegenWasmJit/fmu_link.rs"]
mod fmu_link;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
#[path = "CodegenWasmJit/link.rs"]
mod link;
#[cfg(all(feature = "llvm", not(target_arch = "wasm32")))]
#[path = "CodegenWasmJit/llvm.rs"]
mod llvm;
#[path = "CodegenWasmJit/machine.rs"]
mod machine;
#[path = "CodegenWasmJit/native.rs"]
mod native;
#[path = "CodegenWasmJit/native_glue.rs"]
mod native_glue;
#[path = "CodegenWasmJit/native_sparsity.rs"]
mod native_sparsity;
#[path = "CodegenWasmJit/peephole.rs"]
mod peephole;
#[path = "CodegenWasmJit/scalar_arrays.rs"]
mod scalar_arrays;
#[path = "CodegenWasmJit/wasm_obj.rs"]
mod wasm_obj;

// MetaModelica-facing entry points: `translateModel`, `runSimulation`,
// `finishCompile`, `initFileJson`, `nativeEquations`.
#[path = "CodegenWasmJit/entry.rs"]
mod entry;
pub use entry::*;

// Simulation flags: solver capabilities, `-s` vocabulary, the FMU flag
// vocabulary (`fmuAcceptsFlag`, CS solvers, platforms), simflags parsing.
#[path = "CodegenWasmJit/flags.rs"]
mod flags;
pub use flags::*;

// Running a translated model in-process: experiment settings, overrides,
// start-value imports, the result target and the one-shot `run_simulation_inner`.

// Hooks the embedding installs (web API): `SimStatus`, cancel, clock,
// FMU AOT/loader sources, and the no-engine stubs of the session API.
#[path = "CodegenWasmJit/host_hooks.rs"]
mod host_hooks;
pub use host_hooks::*;

// Standalone WASI command-module export (native only).

// The model's own `external "C"` libraries: resolving `Library`/`Include`
// annotations, compiling include sources, dylink needs, search paths.
#[path = "CodegenWasmJit/ext_libs.rs"]
mod ext_libs;
pub(crate) use ext_libs::*;
#[path = "CodegenWasmJit/prebuilt.rs"]
mod prebuilt;
pub(crate) use prebuilt::*;

// Byte-level rewrites of emitted wasm modules: `dylink.0` sections, import
// module renames, dropping imports/exports, scanning imports and exports.
#[path = "CodegenWasmJit/wasm_rewrite.rs"]
mod wasm_rewrite;
use wasm_rewrite::*;

// Externals an exported FMU serves natively: the stub module, the externals
// table and the build description.

// Linking the fmi-ls-wasm component (adapter + model + libraries) and the
// FMI value-reference table.

// In-process ZIP writer (stored + deflate) and the FMU directory packaging.
#[path = "CodegenWasmJit/zip.rs"]
mod zip;
use zip::*;

// FMI wasm FMU export: `translateFmu`, `emit_fmu`, kernel lowering, the CS
// method, native platform compilation, model-description patching.

// The variable->slot map (`SimVarMap`), scalarization of array variables,
// array/const groups, and the result-variable list.
#[path = "CodegenWasmJit/var_map.rs"]
mod var_map;
pub(crate) use var_map::*;

#[path = "CodegenWasmJit/resizable.rs"]
mod resizable;
pub(crate) use resizable::*;

// Zero crossings, relations, `sample()` and clock collection.
#[path = "CodegenWasmJit/events.rs"]
mod events;
pub(crate) use events::*;

// `build_sim_model`: assembling the model module from the SimCode, plus the
// compiler-flag readers it needs.
#[path = "CodegenWasmJit/model.rs"]
mod model;
pub(crate) use model::*;

// Jacobian sparsity patterns and colorings (NLS, linear, the A matrix).
#[path = "CodegenWasmJit/sparsity.rs"]
mod sparsity;

// `SimMeta` construction: units, start/parameter tables, attribute logs and
// the relation/zero-crossing descriptions.
#[path = "CodegenWasmJit/meta.rs"]
mod meta;
use meta::*;

// Equation-list utilities: flattening, nested equations, parameter
// bindings, assigned crefs, equation indices/kinds, parmod task graph.
#[path = "CodegenWasmJit/equations.rs"]
mod equations;
pub(crate) use equations::*;

// The model's auxiliary exported functions: init/sample, synchronous,
// bound attributes, zero crossings, relations, delay and spatialDistribution.
#[path = "CodegenWasmJit/aux_fns.rs"]
mod aux_fns;
pub(crate) use aux_fns::*;

// Lowering one `SimEqSystem`: assignments, arrays, dynamic tearing and
// linear systems.
#[path = "CodegenWasmJit/lower_eq.rs"]
mod lower_eq;
pub(crate) use lower_eq::*;

// Nonlinear systems: parts, jobs, nominal map, the residual/Jacobian
// functions (`build_nls_fns`) and start-value emission.
#[path = "CodegenWasmJit/nls.rs"]
mod nls;
pub(crate) use nls::*;

// Symbolic Jacobian usability for NLS/linear systems: result rows, seeds,
// dimensions, scratch sizes.
#[path = "CodegenWasmJit/nls_jac.rs"]
mod nls_jac;
use nls_jac::*;

// Symbolic Jacobians: the linearization plan, per-system Jacobian
// functions, slot registration, linear-system CSC patterns.
#[path = "CodegenWasmJit/jacobians.rs"]
mod jacobians;
use jacobians::*;

#[cfg(feature = "jit")]
#[path = "CodegenWasmJit/session.rs"]
mod session;

// Both link paths (standalone merge, FMU component) are native-only.
