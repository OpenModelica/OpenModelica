// Manually written file (the `CodegenWasmJitFunctions` MetaModelica package is a
// placeholder; see HANDWRITTEN_TOP_PACKAGES in mmtorust/src/codegen.rs).
//
// The `wasm-jit` simCodeTarget, function half: the counterpart of
// `CodegenCFunctions`. Equations and Modelica functions are lowered on the C data
// types of the runtime module (`c_runtime`, `c_arrays`, `c_records`). A
// construct outside them declines (`unsupported`), and the model does not
// compile.

// The entry points keep their MetaModelica camelCase names so the generated
// `CevalScript` caller resolves them; the rest of the module is idiomatic Rust.
#![allow(non_snake_case)]

/// std's maps with foldhash, still seeded per process.
pub(crate) type HashMap<K, V> = std::collections::HashMap<K, V, foldhash::fast::RandomState>;
pub(crate) type HashSet<K> = std::collections::HashSet<K, foldhash::fast::RandomState>;
use std::sync::Arc;

use arcstr::ArcStr;
use metamodelica::List;
use metamodelica::Result;

use openmodelica_ast::Absyn;
use openmodelica_frontend_base::Expression;
use openmodelica_frontend_dump::AbsynUtil;
use openmodelica_frontend_dump::ExpressionBasics;
use openmodelica_frontend_types::{ClassInf, DAE, Values};
use openmodelica_simcode_types::SimCode;
use openmodelica_simcode_types::SimCodeFunction;

use wasm_encoder as we;

// On wasm32 wasmtime has no backend, so `engine-wasmer` is mandatory there.
#[cfg(all(feature = "jit", target_arch = "wasm32", not(feature = "engine-wasmer")))]
compile_error!(
    "openmodelica_codegen_wasm_jit: the wasm32 target requires `engine-wasmer` (wasmtime has no wasm backend)"
);

use openmodelica_sim_meta::clock_field;
/// A wasm value type. MetaModelica `Integer` is the port's `i32`
/// ([[funcbuiltin-i32-intmaxlit]]); `Boolean` and `Enumeration` indices also
/// live in an `i32`; `Real` is an `f64`.
// `WTy` is defined once in `openmodelica_sim_meta` (shared with the in-wasm sim
// driver so the emitted layout and the driver's readback cannot drift). Its
// wasm-encoder `ValType` mapping is host-only, so it lives here as an extension
// trait rather than an inherent method.
pub(crate) use openmodelica_sim_meta::{Neg, WTy};
pub(crate) use openmodelica_wasm_jit::sig::{ExtCallSig, ExtLang, SigTy, WTyVal};

// Diagnostics context: the part/function being lowered and the
// unknown-variable message.
#[path = "CodegenWasmJitFunctions/diag.rs"]
mod diag;
pub(crate) use diag::*;

// Import tables: env builtins, env extras, runtime primitives, global
// indices, name mangling.
#[path = "CodegenWasmJitFunctions/imports.rs"]
mod imports;
pub(crate) use imports::*;

// `Op` and `VTy`: the instruction and value types of generated code.
#[path = "CodegenWasmJitFunctions/op.rs"]
mod op;
pub(crate) use op::*;

// Function signatures: variable/type -> `SigTy`.
#[path = "CodegenWasmJitFunctions/signatures.rs"]
mod signatures;
pub(crate) use signatures::*;

// External function classification: known, shared and general externals,
// declined reasons, import signatures.
#[path = "CodegenWasmJitFunctions/externals.rs"]
mod externals;
pub(crate) use externals::*;

// Records: declared record fields, object layout, construction, defaults,
// field access and assignment, qualified crefs, element addresses.
#[path = "CodegenWasmJitFunctions/records.rs"]
mod records;
pub(crate) use records::*;

// Records held as one wasm local per field, and the `$flat` function variants.
#[path = "CodegenWasmJitFunctions/flat.rs"]
mod flat;
pub(crate) use flat::*;

// Codegen contexts and descriptors: `FnCtx`, `SimCtx`, `Literals`,
// `ProfPlan`, `NlsJob`, attribute targets, array/scatter/const groups, slots.
#[path = "CodegenWasmJitFunctions/ctx.rs"]
mod ctx;
pub(crate) use ctx::*;

// The C data layout: `DATA`'s arrays behind the regions of the layout.
#[path = "CodegenWasmJitFunctions/c_data.rs"]
pub(crate) mod c_data;

// The calls and macros of the C simulation runtime.
pub(crate) mod c_arrays;
pub(crate) mod c_clocks;
pub(crate) mod c_closures;
pub(crate) mod c_events;
pub(crate) mod c_external;
pub(crate) mod c_functions;
pub(crate) mod c_layout;
pub(crate) mod c_records;
#[path = "CodegenWasmJitFunctions/c_runtime.rs"]
pub(crate) mod c_runtime;
pub(crate) mod c_systems;

#[path = "CodegenWasmJitFunctions/sizes.rs"]
pub(crate) mod sizes;
pub(crate) use sizes::{SimOff, emit_sim_time, plain_off};

// Compiling one function: body, locals, outputs, heap release.
#[path = "CodegenWasmJitFunctions/function.rs"]
mod function;
pub(crate) use function::*;

// Calling external C: shared-memory marshalling, known externals, general
// externals, native externals, error catching.
#[path = "CodegenWasmJitFunctions/external_calls.rs"]
mod external_calls;

// Assignments: scalar, tuple, fresh-value stores into locals, fields,
// elements and crefs.
#[path = "CodegenWasmJitFunctions/assign.rs"]
mod assign;
use assign::*;

// Asserts, terminate, model errors, the initial flag, math domain guards.
#[path = "CodegenWasmJitFunctions/errors.rs"]
mod errors;
pub(crate) use errors::*;

// Statements: if/when/else, loops and `for` over ranges and arrays.
#[path = "CodegenWasmJitFunctions/statements.rs"]
mod statements;
use statements::*;

// Ranges, reductions, thread iterators and array comprehensions.
#[path = "CodegenWasmJitFunctions/loops.rs"]
mod loops;
pub(crate) use loops::pre_cref;
use loops::*;

// Model-variable keys: pre/der/clkpre crefs, `sim_cref_key`, array-ref
// and slice decomposition.
#[path = "CodegenWasmJitFunctions/sim_keys.rs"]
mod sim_keys;
pub(crate) use sim_keys::*;

// Reading/writing model variables: scalars, slices, array/record gather and
// scatter, constant stores, start values.
#[path = "CodegenWasmJitFunctions/sim_access.rs"]
mod sim_access;
use sim_access::*;

// Expression compilation: `compile_exp`, type inference, unary/binary
// operators, division guards.
#[path = "CodegenWasmJitFunctions/expressions.rs"]
mod expressions;
use expressions::*;

// Relations: indexed (event) relations, hysteresis, nominal scaling.
#[path = "CodegenWasmJitFunctions/relations.rs"]
mod relations;
use relations::*;

// Calls: user functions, profiling hooks, spatialDistribution, math events.
#[path = "CodegenWasmJitFunctions/calls.rs"]
mod calls;
pub(crate) use calls::*;

// Strings: concatenation, comparison, substring, `String(...)` formatting,
// enumeration names.
#[path = "CodegenWasmJitFunctions/strings.rs"]
mod strings;
use strings::*;

// Array objects: element addressing, literals, constant runs, ranges.
#[path = "CodegenWasmJitFunctions/array_literals.rs"]
mod array_literals;
use array_literals::*;

// Array operations: element-wise, dot/matmul, indexing, slicing, `size`,
// the array builtins, coercion.
#[path = "CodegenWasmJitFunctions/array_ops.rs"]
mod array_ops;
use array_ops::*;

// MetaModelica entry points: `prebuiltExternalsABI`, `precompilePrebuiltModules`.
#[path = "CodegenWasmJitFunctions/entry.rs"]
mod entry;
pub use entry::*;

#[path = "CodegenWasmJitFunctions/closures.rs"]
pub(crate) mod closures;

#[path = "CodegenWasmJitFunctions/generic_calls.rs"]
mod generic_calls;
pub(crate) use generic_calls::{
    emit_entwined_assign, emit_generic_assign, emit_resizable_assign, emit_resizable_entwined_assign,
};

#[path = "CodegenWasmJitFunctions/sim_systems.rs"]
mod sim_systems;
pub(crate) use sim_systems::{backup_known_outputs, restore_known_outputs};
