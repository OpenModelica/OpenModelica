// Lowering of expressions, statements and Modelica functions to `Op`s, on the C
// data types of the simulation runtime. A construct outside them declines
// (`unsupported`), and the model does not compile.

/// std's maps with foldhash, still seeded per process.
pub type HashMap<K, V> = std::collections::HashMap<K, V, foldhash::fast::RandomState>;
pub type HashSet<K> = std::collections::HashSet<K, foldhash::fast::RandomState>;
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

pub(crate) use openmodelica_external_c::{ExtCallSig, ExtLang, SigTy, WTyVal};
use openmodelica_sim_meta::clock_field;
pub(crate) use openmodelica_sim_meta::{Neg, WTy};

// Diagnostics context: the part/function being lowered and the
// unknown-variable message.
mod diag;
pub(crate) use diag::*;

// Import tables: env builtins, env extras, runtime primitives, global
// indices, name mangling.
mod imports;
pub(crate) use imports::*;

// `Op` and `VTy`: the instruction and value types of generated code.
mod op;
pub(crate) use op::*;

// Function signatures: variable/type -> `SigTy`.
mod signatures;
pub(crate) use signatures::*;

// External function classification: known, shared and general externals,
// declined reasons, import signatures.
mod externals;
pub use externals::external_import_sig;
pub(crate) use externals::*;

// Records: declared record fields, object layout, construction, defaults,
// field access and assignment, qualified crefs, element addresses.
mod records;
pub(crate) use records::*;
pub use records::{ExternalStructSources, external_struct_sources};

// Records held as one wasm local per field, and the `$flat` function variants.
mod flat;
pub(crate) use flat::*;

// Codegen contexts and descriptors: `FnCtx`, `SimCtx`, `Literals`,
// `ProfPlan`, `NlsJob`, attribute targets, array/scatter/const groups, slots.
mod ctx;
pub(crate) use ctx::*;

// The C data layout: `DATA`'s arrays behind the regions of the layout.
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
pub(crate) mod c_runtime;
pub(crate) mod c_systems;

pub(crate) mod sizes;
pub(crate) use sizes::{SimOff, emit_sim_time, plain_off};

// Compiling one function: body, locals, outputs, heap release.
mod function;
pub use function::function_path;
pub(crate) use function::*;

// Calling external C: shared-memory marshalling, known externals, general
// externals, native externals, error catching.
mod external_calls;

// Assignments: scalar, tuple, fresh-value stores into locals, fields,
// elements and crefs.
mod assign;
use assign::*;

// Asserts, terminate, model errors, the initial flag, math domain guards.
mod errors;
pub(crate) use errors::*;

// Statements: if/when/else, loops and `for` over ranges and arrays.
mod statements;
use statements::*;

// Ranges, reductions, thread iterators and array comprehensions.
mod loops;
pub(crate) use loops::pre_cref;
use loops::*;

// Model-variable keys: pre/der/clkpre crefs, `sim_cref_key`, array-ref
// and slice decomposition.
mod sim_keys;
pub(crate) use sim_keys::*;

// Reading/writing model variables: scalars, slices, array/record gather and
// scatter, constant stores, start values.
mod sim_access;
use sim_access::*;

// Expression compilation: `compile_exp`, type inference, unary/binary
// operators, division guards.
mod expressions;
use expressions::*;

// Relations: indexed (event) relations, hysteresis, nominal scaling.
mod relations;
use relations::*;

// Calls: user functions, profiling hooks, spatialDistribution, math events.
mod calls;
pub(crate) use calls::*;

// Strings: concatenation, comparison, substring, `String(...)` formatting,
// enumeration names.
mod strings;
use strings::*;

// Array objects: element addressing, literals, constant runs, ranges.
mod array_literals;
use array_literals::*;

// Array operations: element-wise, dot/matmul, indexing, slicing, `size`,
// the array builtins, coercion.
mod array_ops;
use array_ops::*;

pub(crate) mod closures;

mod generic_calls;
pub(crate) use generic_calls::{
    emit_entwined_assign, emit_generic_assign, emit_resizable_assign, emit_resizable_entwined_assign,
};

mod sim_systems;
pub(crate) use sim_systems::{backup_known_outputs, restore_known_outputs};
