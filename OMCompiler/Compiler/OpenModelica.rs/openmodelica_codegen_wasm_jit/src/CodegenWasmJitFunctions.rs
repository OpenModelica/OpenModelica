// Manually written file (the `CodegenWasmJitFunctions` MetaModelica package is a
// placeholder; see HANDWRITTEN_TOP_PACKAGES in mmtorust/src/codegen.rs).
//
// The `wasm-jit` simCodeTarget, function half. Counterpart of
// `CodegenCFunctions` for the C target: the functions of a model are lowered to
// WebAssembly (via the `wasm-encoder` crate) inside the module that
// `CodegenWasmJit` builds.
//
// SCOPE: scalar functions over Integer / Real / Boolean / String (and
// Enumeration literals, treated as their Integer index). Arithmetic,
// comparisons, `if`/`while`/`for`, calls to other generated functions and a
// curated set of math builtins are supported. Strings are reference-counted
// values in the shared runtime's linear memory (see the `rt_*` imports and
// `openmodelica_codegen_wasm_jit_runtime`): literals are materialized from
// passive data segments with `memory.init`, retain/release is inserted by this
// codegen (ownership-based ARC; see `release_heap_locals` / `str_binop`), and
// the string builtins (`+`/concat, comparison, `substring`, `stringLength`,
// `String`/`intString`/`boolString`) lower to runtime calls.
//
// When the `wasm-jit` target is selected it is authoritative: a construct this
// codegen cannot lower is a hard, visible failure (a panic naming the reason),
// NOT a silent degradation to the C target. Scalars,
// arrays (element-wise/structural ops, slicing, reductions) and records (nested,
// array-valued fields, value-semantic construction) are supported; default
// variable bindings are initialized like the C target's `varInit`. Known gaps
// that still panic today: `String(Real, significantDigits, …)` and any non-zero
// `minimumLength` padding/justification (need printf-style formatting to stay
// byte-identical to the C target), MetaModelica lists, external functions, and
// the remaining items in `HANDOFF.md`.

// The entry points keep their MetaModelica camelCase names so the generated
// `CevalScript` caller resolves them; the rest of the module is idiomatic Rust.
#![allow(non_snake_case)]

/// std's maps with foldhash, still seeded per process.
pub(crate) type HashMap<K, V> = std::collections::HashMap<K, V, foldhash::fast::RandomState>;
pub(crate) type HashSet<K> = std::collections::HashSet<K, foldhash::fast::RandomState>;
// The record layout is shared with the host, which reads records this code built.
use openmodelica_wasm_jit::sig::{RecordLayout, record_layout};
use std::sync::Arc;

use arcstr::ArcStr;
use metamodelica::List;
use metamodelica::Result;

use openmodelica_ast::Absyn;
use openmodelica_frontend_base::Expression;
use openmodelica_frontend_base::Types;
use openmodelica_frontend_dump::AbsynUtil;
use openmodelica_frontend_dump::ExpressionDumpTpl;
use openmodelica_frontend_types::{ClassInf, DAE, Values};
use openmodelica_simcode_types::SimCode;
use openmodelica_simcode_types::SimCodeFunction;
use openmodelica_tpl::Tpl;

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
pub(crate) use openmodelica_wasm_jit::sig::{ExtCallSig, ExtLang, FnSig, SigTy, WTyVal};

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

// Wasm function indices and signatures of the generated functions.
#[path = "CodegenWasmJitFunctions/module.rs"]
mod module;
pub(crate) use module::*;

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
pub(crate) use sizes::{SimOff, emit_sim_time, is_dyn, plain_off, sim_mem};

// Compiling one function: body, locals, outputs, heap release.
#[path = "CodegenWasmJitFunctions/function.rs"]
mod function;
pub(crate) use function::*;

// Calling external C: shared-memory marshalling, known externals, general
// externals, native externals, error catching.
#[path = "CodegenWasmJitFunctions/external_calls.rs"]
mod external_calls;
pub(crate) use external_calls::*;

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
pub(crate) use sim_access::*;

// Expression compilation: `compile_exp`, type inference, unary/binary
// operators, division guards.
#[path = "CodegenWasmJitFunctions/expressions.rs"]
mod expressions;
use expressions::*;

// Relations: indexed (event) relations, hysteresis, nominal scaling.
#[path = "CodegenWasmJitFunctions/relations.rs"]
mod relations;
pub(crate) use relations::time_event_trigger;
use relations::*;

// Calls: user functions, profiling hooks, spatialDistribution, math events.
#[path = "CodegenWasmJitFunctions/calls.rs"]
mod calls;
pub(crate) use calls::*;

// `compile_math_builtin`: the curated scalar builtins.
#[path = "CodegenWasmJitFunctions/math_builtins.rs"]
mod math_builtins;
use math_builtins::*;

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

#[path = "CodegenWasmJitFunctions/shared_lits.rs"]
pub(crate) mod shared_lits;

#[path = "CodegenWasmJitFunctions/generic_calls.rs"]
mod generic_calls;
pub(crate) use generic_calls::{
    emit_entwined_assign, emit_generic_assign, emit_index_list_loop, emit_resizable_assign,
    emit_resizable_entwined_assign,
};

#[path = "CodegenWasmJitFunctions/sim_systems.rs"]
mod sim_systems;
pub(crate) use sim_systems::{
    IterBlock, IterSlot, NlsResidual, NlsResiduals, backup_known_outputs, compile_linear_system,
    compile_linear_system_analytic, compile_linear_system_analytic_csc, compile_linear_system_symbolic,
    emit_dt_local_constraint, emit_dt_solving, emit_dynamic_tearing, emit_linz_jac_body, emit_ls_bracket,
    emit_nls_jac_body, emit_nls_jac_csc_body, emit_nls_jac_dyn_body, emit_nls_load_body, emit_nls_residual_body,
    emit_nls_residual_epilogue, emit_nls_residual_prologue, emit_nls_residual_store, emit_nls_strict_body,
    emit_solve_nls_call, lin_jac_coloring, lin_use_sparse, nls_residuals_all_scalar, nls_use_sparse, residual_rows,
    restore_known_outputs,
};
