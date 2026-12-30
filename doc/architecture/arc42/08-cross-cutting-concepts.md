# Cross-cutting Concepts

Each concept describes today, and the target where it is different.

## Intermediate Representations

The stages of `omc` exchange intermediate representations (IRs):

| IR                          | Defined in (crate `openmodelica_` omitted, module)   | Producer                  | Consumers                                    |
| --------------------------- | ---------------------------------------------------- | ------------------------- | -------------------------------------------- |
| `Absyn.Program`             | `ast::Absyn`                                         | Parser, scripting API     | `AbsynToSCode`, scripting API (OMEdit edits) |
| `SCode.Program`             | `frontend_types::SCode`                              | `AbsynToSCode`            | Frontend                                     |
| Instance tree (`InstNode`)  | `nf_frontend::NFInstNode`                            | NF                        | NF, instance API                             |
| `FlatModel`, `FunctionTree` | `nf_frontend::NFFlatModel`, `nf_frontend::NFFlatten` | NF                        | NB, `NFConvertDAE`, scripting API            |
| `DAE.DAElist`               | `frontend_types::DAE`                                | `NFConvertDAE`            | OB                                           |
| `BackendDAE`                | `backend_types::BackendDAE`                          | OB                        | OB, `SimCodeUtil`                            |
| NB `BackendDAE`             | `nbackend::NBackendDAE`                              | NB                        | NB, `NSimCode`                               |
| `SimCode`                   | `simcode_types::SimCode`                             | `SimCodeUtil`, `NSimCode` | Code generators                              |

Target: each IR that crosses a stage boundary is in a crate of its own, and
has a text form that can be written and read for tests (see
[ADR-4](09-architecture-decisions.md#adr-4-interface-between-frontend-and-backend)).
The flat model already has a text form, Flat Modelica (`-f`), which could be
the starting point.

## From MetaModelica-Style Rust to Idiomatic Rust

The flip committed the Rust that `mmtorust` generated from the MetaModelica
sources. This code works and passes the testsuite, but it is Rust written like
MetaModelica. Most of the work after the flip is to move it, step by step, to
idiomatic Rust, without a change of behaviour. This section defines the target
and the path ([ADR-1](09-architecture-decisions.md#adr-1-path-to-idiomatic-rust)).

### What Changes

| MetaModelica style (today)                                                                                                                             | Idiomatic Rust (target)                                                                                                   | How                                                                                                        |
| ------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| Names: `camelCase` functions, `UPPER` records, `inX`/`outY`, `NF`/`NB` prefixes                                                                        | `snake_case` functions, `CamelCase` types, no prefixes                                                                    | Per crate, with rust-analyzer, at level L4                                                                 |
| Output variables: `let mut outValue: T; ... Ok(outValue)`, `mut` on every parameter                                                                    | Expressions, early `return`, `mut` only where needed                                                                      | Mechanical (clippy), lint by lint                                                                          |
| `match_deref!` and `loop_unwrap` macros                                                                                                                | Plain `match` on `&*x`, which rustfmt formats                                                                             | Mechanical where possible, else per module                                                                 |
| Failure: `Result<T, &'static str>` on most functions, `?` everywhere                                                                                   | `Option<T>`, a typed error, or no failure at all                                                                          | Per module, level L2 ([ADR-3](09-architecture-decisions.md#adr-3-errors-and-diagnostics))                  |
| Former `matchcontinue`: closures that discard errors and try the next case                                                                             | `match` with explicit conditions; a fallback only where one is meant                                                      | Per module, level L2                                                                                       |
| Global state: `Flags`, global roots, error buffer, symbol table                                                                                        | Options and diagnostics in a context argument                                                                             | Per stage, level L2 ([ADR-2](09-architecture-decisions.md#adr-2-compiler-context-instead-of-global-state)) |
| `metamodelica::List<T>` (cons list), `List.map` with function arguments                                                                                | `Vec<T>`, slices, iterators, closures                                                                                     | Per module, level L3. Iterators on `List` (`iter()`, `collect()`) do not wait for L3                       |
| Hand-written helpers in `Util`, `List` and `System` that std already has (`Util.tuple21`, `Util.applyOption`, `System.strtok`, `System.readFile`, ...) | The std function or method (`.0`, `Option::map`, `str::split`, `std::fs::read_to_string`, ...)                            | One helper per pull request, at any level, counts toward L1                                                |
| `metamodelica::Array<T>` (`Rc<RefCell<Vec<T>>>`), `Mutable<T>`, `Pointer<T>`                                                                           | Owned `Vec<T>`, `&mut [T]`; `RefCell` only where sharing is needed                                                        | Per module, level L3                                                                                       |
| `Arc` for every record, `Ref` for recursive fields, the cycle collector (`MMTrace`)                                                                    | Owned values and `Box`; indices into an arena for graphs (for example the instance tree)                                  | Per IR, level L3                                                                                           |
| `HashTable*`, `BaseHashTable`, `AvlTree*`, `UnorderedMap`                                                                                              | `HashMap`, `BTreeMap`, `IndexMap`                                                                                         | Per module, level L3                                                                                       |
| `ArcStr` for every string                                                                                                                              | `String` and `&str`; shared strings only where profiles show a need                                                       | Per module, level L3                                                                                       |
| Generic bounds `<T: Clone + 'static + MMTrace>`                                                                                                        | The bounds that the function needs                                                                                        | Follows from L3                                                                                            |
| A `uniontype` with one record: a `struct` plus `type RECORDNAME = Struct`                                                                              | A plain `struct`                                                                                                          | Per module                                                                                                 |
| Susan templates (`.tpl`), the `tpl` crate, `*TV.mo`                                                                                                    | One new code generation ([ADR-11](09-architecture-decisions.md#adr-11-replacing-susan)); print functions in the IR crates | M1                                                                                                         |
| Workspace allow-list for lints                                                                                                                         | No allow-list, except for lints that the project rejects                                                                  | Mechanical, one lint per pull request                                                                      |

### Levels

Each crate has a level. The level of each crate is in the
[building block view](05-building-block-view.md#level-2-omc-today). A crate
moves up one level at a time. A level needs all levels below it.

| Level | Name       | A crate at this level                                                                                                                                                                     |
| ----- | ---------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| L0    | Transpiled | Is as the flip committed it: formatted, lints in the workspace allow-list.                                                                                                                |
| L1    | Clean      | Has no dead code and no allowed lints other than the naming lints and the lints that L3 removes. Has unit tests for the functions that it changes.                                        |
| L2    | Explicit   | Reads no global state; gets options and writes diagnostics through the context. Uses `Option` or a typed error instead of `&'static str` failures. Has no `matchcontinue`-style closures. |
| L3    | Owned data | Uses Rust data structures inside and in its public API. Has no `metamodelica` types (`List`, `Array`, `Mutable`, `Pointer`, `MMTrace`) in its public API.                                 |
| L4    | Idiomatic  | Uses Rust names. Has a documented public API (`///`), unit tests, and no dependency on the `metamodelica` crate.                                                                          |

### Rules

* **New code is idiomatic.** A new module or crate is written at level L4,
  also inside a crate at a lower level. At the boundary to older code it
  converts (for example `Vec` to `List`).
* **No change of behaviour.** A pull request that raises the level of code
  does not change the testsuite output. A behaviour change is a separate pull
  request.
* **Good first tasks.** Replace a hand-written helper with what std already
  has. Such a pull request is small, easy to review, and removes code. When a
  helper has no callers left, delete it. The parts of `System` that hold
  global state (`setCCompiler`, `tmpTick`, ...) are not helpers; they move to
  the context (L2).
* **Mechanical changes are made by tools and merged fast.** Formatting, clippy
  fixes and renames with rust-analyzer: one kind of change per pull request,
  across the workspace or one crate, merged within a day so that other pull
  requests need at most a rebase.
* **The rest goes module by module.** Data structures, errors and global state
  change together with the module that uses them, in pull requests that a
  person can review. A good time is when a module is redesigned (M1, M3, M4) or
  when a feature touches it, as a separate pull request before the feature.
* **IRs first.** An IR is used by many modules. Its move to owned data (L3)
  is planned with the interface work (M3): the new IR type is introduced
  next to the old one with conversion functions, the consumers move one by
  one, and the old type is removed at the end.
* **Measure.** A change of data structures in a hot path is measured with
  OMLT or a benchmark. Owned data is expected to be faster, but conversions at
  boundaries cost time while two styles exist side by side.
* **Examples.** A guide with before-and-after examples for each line of the
  table above helps reviewers and developers who know the MetaModelica code.
  It is extended with each new kind of change.

## Configuration: Flags and Settings

Today, `omc` has several hundred configuration and debug flags in the module
`Flags` of `openmodelica_util`. They are global: each
function reads the flags it needs with `Flags.getConfigBool(...)` or
`Flags.isSet(...)`. A scripting API call can change them for the rest of the
session (`setCommandLineOptions`). Many debug flags (`-d=...`) are not for
debugging, and simulation flags are handled in a different way for each
runtime ([#10951](https://github.com/OpenModelica/OpenModelica/issues/10951),
[#12711](https://github.com/OpenModelica/OpenModelica/issues/12711),
[#14385](https://github.com/OpenModelica/OpenModelica/issues/14385)).

The settings of an exported FMU are a JSON file in the FMU (`--fmiFlags`,
`<model>_flags.json`) that users do not see. Some options can be set in a
model with annotations (`__OpenModelica_commandLineOptions`,
`__OpenModelica_simulationFlags`), but not all.

Target:

* Flags are parsed once into typed option structs, one per stage, that are
  part of the compiler context. A stage reads its own options and nothing
  else. The 2.0.0 clean-up of the flags is the first step.
* Optimization levels (`-O0` to `-O3`) select sets of optimization options,
  as in a C compiler. A target selects its default level: for example,
  `--simCodeTarget=llvm` turns on a set of default optimizations.
* Presets: named sets of compiler and simulation options for common uses.
* The settings of an FMU are parameters of the FMU that a user can see and
  change, not a hidden JSON file.
* Options and simulation flags can be written and read (serialized), so that
  a tool, a test or a client can store a set of options and load it again.
* Each option can be given in a Modelica model as an annotation. OMEdit
  reads and checks these annotations, and shows them in its dialogs.

## Global State and the Compiler Context

Today, besides the flags, `omc` has global state in:

* the `Global` roots: about 40 indices in `openmodelica_util::Global`, each
  a `thread_local` in `Globals.rs` (caches, the symbol table, the callbacks of
  `BackendInterface`, counters);
* the error buffer `ErrorExt`;
* the `SymbolTable` with the loaded program;
* the print buffer `Print`.

Target ([ADR-2](09-architecture-decisions.md#adr-2-compiler-context-instead-of-global-state)):
a `Session` holds what lives across scripting API calls (the loaded program,
settings). A `Context` holds what lives for one translation (options,
diagnostics, caches). Both are passed as arguments. Then a stage, or an
alternative to it, can run in a test or a research tool without setting
global state, and OMEdit can keep its session while a model is translated.

## Extension Points

Research on OpenModelica usually replaces one building block or adds one: a
new tearing method, a new index reduction, a new backend module, a new ODE
solver, a new code generator, or a new backend. An extension point is the
place where this can be done without changes to the rest.

Today:

| Building block           | How it is selected today                                                                                                                                        | Limitation                                                                                       |
| ------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| Backend                  | `--newBackend` selects NB or OB in `SimCodeMain`                                                                                                                | Two code paths; a third backend needs changes in `SimCodeMain` and the scripting API             |
| Old backend modules      | `--preOptModules`, `--postOptModules` and similar flags give the list of modules                                                                                | Each module must be added to `allPreOptimizationModules` (and similar lists) in `BackendDAEUtil` |
| New backend modules      | A fixed list of modules (`Module.wrapper`) in `NBackendDAE.main`; some modules select their implementation with a flag (`Tearing.getModule`, `--tearingMethod`) | A new module or a new order is an edit of `NBackendDAE.mo`                                       |
| Code generators          | `--simCodeTarget` selects the templates or the shared lowering in `SimCodeMain`                                                                                 | A new target is an edit of `SimCodeMain` and of the build                                        |
| Runtime solvers          | Simulation flags (`-s`, `-nls`, `-ls`) select the solver in the C runtime                                                                                       | A new solver is an edit of the C runtime's dispatch code                                         |
| Optional building blocks | Data reconciliation, dynamic optimization, uncertainty extraction and others are switched on by flags inside the stages                                         | Their code is spread over the stages that they extend                                            |

Target ([ADR-6](09-architecture-decisions.md#adr-6-how-building-blocks-are-exchanged)):

* Each extension point is a trait: a backend module, a matching algorithm, a
  tearing method, a stage (frontend, backend, code generator), a runtime
  solver. The trait works on an IR or on the model interface of the runtime.
* Implementations are registered by name. An option selects the
  implementation or the list of modules; the defaults are those of today.
* An alternative is a crate. It needs no edit of the pipeline, of
  `SimCodeMain` or of the scripting API.
* An optional building block (for example data reconciliation) is a crate
  that adds modules at extension points, and is not part of the stages it
  extends.
* Because the IRs can be written and read
  ([intermediate representations](#intermediate-representations)), an
  alternative can be compared with the default on the same input.

## Errors and Diagnostics

Today:

* The code keeps the failure semantics of MetaModelica: a function that can
  fail returns `metamodelica::Result<T>` (`Err(&'static str)`), and a former
  `matchcontinue` is a chain of closures that discard the error and try the
  next case.
* Messages for the user are added to the global error buffer with
  `Error.addMessage` and similar functions, separately from the failure.
* `panic!`, `unwrap()` and `expect()` are only for broken invariants.

Target ([ADR-3](09-architecture-decisions.md#adr-3-errors-and-diagnostics)):
a stage returns `Result<T, E>` with a typed error where failure is expected,
and writes diagnostics (with source location and severity) to the context.
`Option` and plain `match` replace failure as control flow. The Rust runtime
algorithms already use enums for their results and errors
([OMNonlinearSolvers DESIGN.md][oms-nls-design]).

## Scripting API Results

Today, most scripting API functions return a value (a string, a Boolean, a
record) and put their messages into the global error buffer. A client calls
`getErrorString()` after each call and parses the text. Some functions give
JSON ([#15219](https://github.com/OpenModelica/OpenModelica/issues/15219)).

Target: a scripting API function gives a structured result: the value, or a
typed error, together with the messages of this call (severity, source
location). Clients do not parse message text and do not need
`getErrorString()`. This uses the diagnostics of the compiler context
([ADR-3](09-architecture-decisions.md#adr-3-errors-and-diagnostics)).

## Data Structures

Today, most of the code uses the MetaModelica data model, from the
`metamodelica` crate: immutable cons lists (`List<T>`), shared mutable arrays
(`Array<T>` as `Rc<RefCell<Vec<T>>>`), `Arc` for records, `ArcStr` for
strings, and a cycle collector (`MMTrace`). Cloning a value copies a pointer.
The hash tables and trees (`HashTable*`, `BaseHashTable`, `AvlTree*`,
`UnorderedMap`) are the MetaModelica implementations, translated to Rust.

Target: owned Rust data (`Vec`, slices, `HashMap`, `BTreeMap`) where profiles
show a benefit or where it makes the code clearer. In a profile of the backend
in 2026-09, the allocator and drop glue were about 35 % of all instructions
([migration plan][migration-plan], section 9). The change is made one IR or
one module at a time, see
[From MetaModelica-Style Rust to Idiomatic Rust](#from-metamodelica-style-rust-to-idiomatic-rust).

## Integers

The former MetaModelica `Integer` is `i32` (the C `omc` of 1.28 had 63 bits),
and overflow wraps ([migration plan, D4](https://github.com/sjoelund/OpenModelica/blob/4581d872919e14a6a9388557018aa0d05b4638cf/OMCompiler/Compiler/OpenModelica.rs/doc/rust-migration-plan.md#4-decisions-to-make-before-the-branch)).
A Modelica `Integer` in the simulated model also has 32 bits, in the C
runtime, the Rust runtime and `wasm-jit`, so that all targets give the same
results ([#18568](https://github.com/OpenModelica/OpenModelica/pull/18568)).

## Code Generation

The C, C++, FMU and embedded C code generators are Susan templates
(`Template/*.tpl`). Susan reads the types of `SimCode` and the functions it
may call from the template interface files (`Template/*TV.mo`). Susan writes
Rust: `build.rs` compiles the templates, and the output is not committed
([migration plan, D5](https://github.com/sjoelund/OpenModelica/blob/4581d872919e14a6a9388557018aa0d05b4638cf/OMCompiler/Compiler/OpenModelica.rs/doc/rust-migration-plan.md#4-decisions-to-make-before-the-branch)).

The shared lowering in `openmodelica_codegen_wasm_jit` is hand-written Rust.
It lowers `SimCode` to one set of operations on the C data types of the
runtime, and translates them to wasm (`wasm-jit`), to object files with
Cranelift (`cranelift`) or LLVM (`llvm`), or to C (`C.new`). It is proposed
to replace `CodegenC.tpl`
([#18759](https://github.com/OpenModelica/OpenModelica/issues/18759)), see
[Code Generation](04-solution-strategy.md#code-generation) in the solution
strategy.

Most printers are hand-written Rust (`*.handwritten.rs`): `Absyn` as
Modelica text, the flat model, DAE expressions, variable names, the GraphML
and Graphviz dumps and the visualization XML. `SCodeDumpTpl` is the last
printer that is a template.

Target (M1, [ADR-11](09-architecture-decisions.md#adr-11-replacing-susan)):
no Susan, and one code generation, the shared lowering, instead of many
generators. `CodegenC.tpl` is removed, and FMU export uses the lowering. The
printers become print functions of the IR crates. Susan, the `tpl` crate and
the template interface files (`*TV.mo`) are removed. Open: the default
output, and what happens to the C++ and embedded templates. After M4, the
lowering reads the SimCode IR, and an output is selected at an
[extension point](#extension-points).

## Testing

* **Regression testsuite** ([testsuite/](../../../testsuite)): `.mo` and `.mos`
  files with the expected output, run with `rtest` and `runtests.pl`, for the
  simulation targets `C`, `C+Rust` and `wasm-jit`. This is the safety net for
  all refactorings.
* **Unit tests**: `cargo test -p <crate>` in the source tree. Most crates
  have none yet, because their code came from MetaModelica. With explicit IRs
  (M3), a stage can be tested with an IR as input.
* **Library coverage**: OMLT runs the open-source libraries and measures
  the phases and their times.
* **Runtime algorithms**: unit and integration tests in their crates, and
  comparison with the C implementation (same results).

## Naming

The code kept the MetaModelica names at the flip: `camelCase` functions,
`UPPER` record names, `in`/`out` prefixes, module files such as `NFInst.rs`
([migration plan, D2](https://github.com/sjoelund/OpenModelica/blob/4581d872919e14a6a9388557018aa0d05b4638cf/OMCompiler/Compiler/OpenModelica.rs/doc/rust-migration-plan.md#4-decisions-to-make-before-the-branch)). New code uses
Rust naming. Existing code is renamed crate by crate, when the crate reaches
level L4 (see the next section, [ADR-1](09-architecture-decisions.md#adr-1-path-to-idiomatic-rust)).
The prefixes
`NF` and `NB` and the names "new frontend" and "new backend" go away when the
old parts are removed ([#18490](https://github.com/OpenModelica/OpenModelica/issues/18490)).

## Runtime Model Interface

A runtime algorithm reaches the model through a model interface: a Rust trait
that gives the sizes, the nominal values, and functions to evaluate the
residuals, derivatives, Jacobians and event indicators. Examples:
`Ode` in `openmodelica_solvers`, `NlsModel` in `openmodelica_nls`,
`ModelFunctions` in `openmodelica_nls_model` ([OMNonlinearSolvers][oms-nls]).
The Rust runtime and the FMUs call the algorithm directly through this trait.
A generic C API with callbacks over the trait is added only where a C host
needs the algorithm.

There are three model interfaces for nonlinear systems today (the C runtime,
`openmodelica_nls`, OMNonlinearSolvers). Target: one per kind of problem,
see [ADR-10](09-architecture-decisions.md#adr-10-where-runtime-algorithms-live).

## Migrating a Runtime Algorithm

Status: being established. Two experiments,
[OMNonlinearSolvers][oms-nls] and [GBODE][gbode], set the tone for the
migration of the runtime to Rust (M5). They are not the final form of the
runtime. Their purpose is to find out which way of working gives correct,
maintainable and fast algorithms, before the other algorithms follow. The
points below are what they do today ([OMNonlinearSolvers DESIGN.md][oms-nls-design],
[GBODE architecture][gbode-arch]). Update this list when an experiment
changes or confirms a point.

* **Same results as the C version.** A port reproduces the C algorithm first,
  with the same defaults. Improvements come after, as separate changes.
* **Replace, no flag.** The new crate replaces the translated version in the
  Rust runtime directly. The testsuite (CI) and OMLT on the pull request show that
  it works before the merge; small problems are fixed fast after it. There is
  no flag that keeps both versions.
* **A workspace of small crates.** One crate per algorithm or building block
  (Newton, homotopy, line search, Butcher tableaux, ...), so that each can be
  tested and replaced alone.
* **A model interface as a trait.** The algorithm sees the problem only through
  a trait (sizes, nominal values, residuals, Jacobian), never through `DATA`
  or `threadData`.
* **Pure Rust core; a generic C API where a C host needs it.** All `unsafe`
  code is in the C API crate. The C API knows no OpenModelica types; the glue
  to a C host is in that host. Rust hosts, such as the Rust runtime, use the
  trait directly.
* **Errors as enums.** No status codes; `panic!` only for programming errors.
* **No allocation in the iterations.**
* **Settings with the C defaults**, and logging through the `log` crate, with
  events for what a host must log word for word.
* **Tests next to the code**, integration tests for the public API, and
  floating-point comparisons with named tolerances.
* **Documented design.** Each experiment records its design decisions (a
  `DESIGN.md`, or an arc42 description with ADRs). An open question is
  decided with small example pull requests that can be compared, as GBODE did
  for the choice between C and Rust.

What the experiments find goes into
[ADR-9](09-architecture-decisions.md#adr-9-runtime-migration-strategy) and
[ADR-10](09-architecture-decisions.md#adr-10-where-runtime-algorithms-live),
and into this section, before more algorithms are migrated.

[migration-plan]: https://github.com/sjoelund/OpenModelica/blob/4581d872919e14a6a9388557018aa0d05b4638cf/OMCompiler/Compiler/OpenModelica.rs/doc/rust-migration-plan.md
[oms-nls]: https://github.com/OpenModelica/OMNonlinearSolvers
[oms-nls-design]: https://github.com/OpenModelica/OMNonlinearSolvers/blob/main/DESIGN.md
[gbode]: https://github.com/AMIT-HSBI/GBODE
[gbode-arch]: https://github.com/AMIT-HSBI/GBODE/blob/main/docs/architecture/README.md
