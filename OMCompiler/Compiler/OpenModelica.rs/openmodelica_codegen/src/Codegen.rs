// Manually written file (the `Codegen` MetaModelica package is a placeholder;
// see HANDWRITTEN_TOP_PACKAGES in mmtorust/src/codegen.rs).
//
// The code generator that the simulation targets share: `lower` and the modules
// here lower a SimCode, on the C data types of the simulation runtime, to one
// instruction set (`lower::Op`). Its emitters are `clif` (Cranelift), `llvm`,
// `c_src` (C) and `wasm_obj` (the module that wasm-jit runs).

#![allow(non_snake_case)]

use std::sync::Arc;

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

use openmodelica_sim_meta::Neg;

pub(crate) mod lower;
use lower::{
    AliasTarget, ArrayGroup, FnCtx, KeyTable, ScatterGroup, SimCtx, SimOff, SimSlot, SlotMap, StartExps, StartSlot,
    VarTable, WTy, backup_known_outputs, emit_entwined_assign, emit_generic_assign, emit_resizable_assign,
    emit_resizable_entwined_assign, plain_off, restore_known_outputs, sim_cref_key, split_elem_key,
};
pub use lower::{ExternalStructSources, HashMap, HashSet, external_import_sig, external_struct_sources, function_path};

/// The codegen's layout: its offsets may be tagged (`lower::sizes`).
pub(crate) type SimLayout = openmodelica_sim_meta::Layout<SimOff>;

mod entry;
pub use entry::*;

mod util;
pub(crate) use util::*;
pub use util::{lst, record_error};

// The model: its driver, the functions and data around the equations, and the
// sparsity patterns.
mod inline;
mod native;
mod native_glue;
mod native_sparsity;
mod peephole;
mod scalar_arrays;

// The emitters and the machine that they generate code for.
#[cfg(feature = "native")]
mod c_src;
#[cfg(feature = "native")]
mod clif;
#[cfg(feature = "native")]
mod clif_spill;
#[cfg(all(feature = "llvm", not(target_arch = "wasm32")))]
mod llvm;
mod machine;
mod wasm_obj;
pub use wasm_obj::add_dylink0_sized;

// Linking simulation executables and FMU binaries.
#[cfg(feature = "native")]
mod fmu_link;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
mod link;
pub mod platform;
#[cfg(feature = "native")]
pub use fmu_link::platforms as fmu_lld_platforms;
#[cfg(all(feature = "native", target_arch = "wasm32"))]
pub use fmu_link::{LldHost, set_lld};

// The variable->slot map (`SimVarMap`), scalarization of array variables,
// array/const groups, and the result-variable list.
mod var_map;
pub(crate) use var_map::*;

mod resizable;
pub(crate) use resizable::*;

// Zero crossings, relations, `sample()` and clock collection.
mod events;
pub(crate) use events::*;

mod model;
pub(crate) use model::*;

// Jacobian sparsity patterns and colorings (NLS, linear, the A matrix).
mod sparsity;

mod meta;
use meta::*;

// Equation-list utilities: flattening, nested equations, parameter
// bindings, assigned crefs, equation indices/kinds, parmod task graph.
mod equations;
pub(crate) use equations::*;

// The model's auxiliary exported functions: init/sample, synchronous,
// bound attributes, zero crossings, relations, delay and spatialDistribution.
mod aux_fns;
pub(crate) use aux_fns::*;

// Lowering one `SimEqSystem`: assignments, arrays, dynamic tearing and
// linear systems.
mod lower_eq;
pub(crate) use lower_eq::*;

mod nls;
pub(crate) use nls::*;

// Symbolic Jacobian usability for NLS/linear systems: result rows, seeds,
// dimensions, scratch sizes.
mod nls_jac;
use nls_jac::*;

mod jacobians;
pub use jacobians::model_name_prefix;
