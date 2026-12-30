# Architecture Decisions

This list has the decisions for the architecture after the flip: how the
code gets from MetaModelica-style Rust to a clean architecture in idiomatic
Rust. The decisions about the move to Rust and the flip itself (Rust as the
language, transpilation, 32-bit Integers, MSVC for Windows, the names at the
flip, Susan templates after the flip) are in the
[migration plan][migration-plan], section 4, and in
[discussion #18453](https://github.com/OpenModelica/OpenModelica/discussions/18453).

Status values: **Decided** (with date and reference), **Proposed** (a
recommendation exists, not yet decided), **Open** (options only),
**Superseded by ADR-n**.

| ID                                                            | Decision                                                              | Status                                         |
| ------------------------------------------------------------- | --------------------------------------------------------------------- | ---------------------------------------------- |
| [ADR-1](#adr-1-path-to-idiomatic-rust)                        | How does the code get from MetaModelica-style Rust to idiomatic Rust? | Proposed: levels per crate                     |
| [ADR-2](#adr-2-compiler-context-instead-of-global-state)      | Compiler context instead of global state?                             | Proposed: yes                                  |
| [ADR-3](#adr-3-errors-and-diagnostics)                        | How do stages report errors and messages?                             | Open                                           |
| [ADR-4](#adr-4-interface-between-frontend-and-backend)        | What crosses the boundary between frontend and backend?               | Open                                           |
| [ADR-5](#adr-5-interface-between-backend-and-code-generators) | What crosses the boundary between backend and code generators?        | Proposed: old `SimCode` until M4               |
| [ADR-6](#adr-6-how-building-blocks-are-exchanged)             | How are building blocks exchanged and added?                          | Open                                           |
| [ADR-7](#adr-7-crate-structure-and-names)                     | Crate structure and names after the flip                              | Open                                           |
| [ADR-8](#adr-8-order-of-the-redesign)                         | Order of interfaces, backend interface and code generators?           | Open                                           |
| [ADR-9](#adr-9-runtime-migration-strategy)                    | How does the runtime move to Rust?                                    | Proposed: one algorithm at a time              |
| [ADR-10](#adr-10-where-runtime-algorithms-live)               | Where do the Rust runtime algorithms live?                            | Open; GBODE stays a separate repository (HSBI) |
| [ADR-11](#adr-11-replacing-susan)                             | How is Susan replaced, what is generated, which targets stay?         | Open                                           |
| [ADR-12](#adr-12-build-with-cargo)                            | How does `omc` become a normal cargo build?                           | Open                                           |

## ADR-1: Path to Idiomatic Rust

**Status:** Proposed.

**Context:** The flip committed about one million lines of Rust that
`mmtorust` generated. The code has the names, the failure semantics, the data
structures and the global state of MetaModelica, see
[From MetaModelica-Style Rust to Idiomatic Rust](08-cross-cutting-concepts.md#from-metamodelica-style-rust-to-idiomatic-rust).
Feature work goes on at the same time, and the developers who know the code
best know it from MetaModelica.

**Options:**

1. **Rewrite crate by crate.** A crate is rewritten in idiomatic Rust and
   replaces the old one when it passes the testsuite.
2. **Sweeps by concept.** One concept at a time across the whole workspace:
   first all names, then all errors, then all lists, and so on.
3. **Levels per crate.** Mechanical changes (formatting, clippy fixes,
   renames) are sweeps made by tools. The other changes go module by module,
   and each crate moves through the levels L0 (transpiled) to L4 (idiomatic).
   New code is written at L4.

**Recommendation:** Option 3. Option 1 means two implementations of a crate
for a long time, and large pull requests that nobody can review. Option 2
works for what a tool can do, but a sweep of data structures or errors
through a million lines conflicts with all other work, and it changes
modules that nobody looks at. With levels, each step is small and can be
reviewed, the progress is visible, and the work goes where development
happens.

**Consequences:** Two styles exist side by side for a long time, with
conversions at the boundaries
([R‑17](11-risks-and-technical-debts.md)). The order of the levels puts
the interfaces (L2) before the data structures (L3) and the names (L4), so
that a developer who knows the MetaModelica code still finds the functions
during most of the path.

## ADR-2: Compiler Context Instead of Global State

**Status:** Proposed. Item 2 of the redesign list in the
[migration plan][migration-plan], section 9.

**Context:** See [Global State and the Compiler Context](08-cross-cutting-concepts.md#global-state-and-the-compiler-context).
Flags, the global roots, the error buffer and the symbol table are global.
A stage cannot be tested or replaced by an alternative without setting the
same global state, and the data that flows into a stage is not visible in its
signature.

**Options:**

1. Keep the global state (`thread_local`), one session per thread.
2. A `Session` (state across scripting API calls) and a `Context` (state for
   one translation), passed as arguments.

**Recommendation:** Option 2, introduced stage by stage: first the
diagnostics and the options of one stage, then the caches. A stage that has
moved to the context does not read the global state any more.

**Consequences:** Many signatures change. This is a mechanical change that
the Rust compiler checks, and it is best done together with
[ADR-3](#adr-3-errors-and-diagnostics). The `FCore.Cache` and `FGraph.Graph`
parameters of the scripting API are already removed
([#18625](https://github.com/OpenModelica/OpenModelica/pull/18625),
[#18663](https://github.com/OpenModelica/OpenModelica/pull/18663)).

## ADR-3: Errors and Diagnostics

**Status:** Open.

**Context:** See [Errors and Diagnostics](08-cross-cutting-concepts.md#errors-and-diagnostics).
`Result<T, &'static str>` carries no information, and many functions are
fallible only because a callee could fail in theory. Messages to the user are
global and separate from the failure.

**Options:**

1. One error type for all of `omc`.
2. One error type per stage (an enum), converted at the stage boundary.
3. Failure only as "the message is already in the diagnostics"
   (`Result<T, Reported>`), with all information in the diagnostics.

**Points to consider:** The testsuite compares the messages word for word, so
the text of messages must not change in this work. The scripting API must
still give the messages to the client in order (`getErrorString()`,
`getMessagesStringInternal()`).

## ADR-4: Interface Between Frontend and Backend

**Status:** Open.

**Context:** See interface I4 in the
[Building Block View](05-building-block-view.md#interfaces-between-the-compiler-parts).
The new backend reads the `FlatModel` of the new frontend, but it also uses
43 NF packages directly. The flat model is not self-contained:

* `ComponentRef` points to an `InstNode` of the instance tree (a weak
  handle). The backend can reach any part of the
  instance tree through it.
* `NFVariable` has a field `backendinfo` of the package `NFBackendExtension`
  (about 1,900 lines), which holds backend data in a frontend type.
* `Expression`, `Type`, `Function` and `Call` are the frontend's types. The
  backend creates new expressions and simplifies them with frontend code
  (`NFSimplifyExp`).

The old backend has a closed input, `DAE.DAElist`, but only because
`NFConvertDAE` converts everything.

**Options:**

1. **Restrict, keep the types.** Keep the NF types as the flat IR. Move the
   types the backend needs (`FlatModel`, `Variable`, `Equation`, `Expression`,
   `ComponentRef`, `Type`, ...) into an IR crate; the rest of NF becomes
   `pub(crate)`. The instance-tree pointer stays, but is only reachable
   through a small API.
2. **A separate flat IR.** A new IR crate with its own types, independent of
   the instance tree. The frontend converts to it at the end of flattening.
   Component references are paths with subscripts plus the information that
   the backend needs (type, variability, attributes).
3. **A serializable flat IR.** As option 2, with a stable text or binary
   form. The backend can then be tested with stored models, and the form can
   be the basis for precompiled libraries
   ([#16238](https://github.com/OpenModelica/OpenModelica/issues/16238)) or
   an external backend.

**Points to consider:** Option 1 is the smallest change and keeps
performance. Options 2 and 3 cost a conversion like `NFConvertDAE`, but give
a real boundary. Flat Modelica (`-f`) is already a text form of the flat
model, but it cannot be read back. `backendinfo` must move into the backend
in each option.

## ADR-5: Interface Between Backend and Code Generators

**Status:** Proposed: option 1, if the new code generation comes first
([ADR-8](#adr-8-order-of-the-redesign)).

**Context:** See interface I5. The code generators read the old `SimCode`
record, which contains DAE expressions and `BackendDAE` types. The new backend
builds `NSimCode` and converts it to the old `SimCode`. Because of this, the
DAE toolbox (about 65,000 lines of MetaModelica) cannot be removed with the
old backend.

**Options:**

1. Keep the old `SimCode` as the interface until the new code generation
   (M1) replaces the templates, then define a new one (M4).
2. Define a new `SimCode` on the new types after the old backend is removed,
   and adapt the templates and their `*TV.mo` interfaces.
3. Give each code generator its own, smaller input type, built from one
   common `SimCode` by a function in the generator crate.

**Points to consider:** The templates use most fields of `SimCode`, so a
change of `SimCode` means a change of many templates. After M1, a change of
`SimCode` only changes the lowering. Option 3 makes clear what each
generator uses.

## ADR-6: How Building Blocks Are Exchanged

**Status:** Open.

**Context:** Research is a main use of OpenModelica
([quality goal 3](01-introduction-and-goals.md#quality-goals)). A research
project replaces or adds a building block: a backend module, a tearing
method, a solver, a code generator, a backend. Today this is an edit of the
pipeline code (`NBackendDAE.main`, `SimCodeMain`, the C runtime's solver
dispatch), see [Extension Points](08-cross-cutting-concepts.md#extension-points).

**Options:**

1. **At compile time, in the workspace.** Each extension point is a trait;
   implementations are crates in the workspace, registered by name and
   selected by an option. A research project adds a crate (on a branch or
   upstream).
2. **At compile time, outside the workspace.** As option 1, but an
   implementation can also come from an external crate, added with a cargo
   feature or a small build-time registration. A research project does not
   need to fork OpenModelica.
3. **At run time, as plug-ins.** Implementations are loaded from shared
   libraries or wasm modules through a stable ABI. A research project ships a
   plug-in for an installed OpenModelica.

**Points to consider:** Options 1 and 2 keep Rust types and need no stable
ABI; the IR types are then the public API for research and change with
`omc`. Option 3 needs a stable ABI or a serialized IR at each extension point,
and works with the installed binaries. Options can be combined: 1 or 2 for
backend modules, 3 for whole stages through a serialized IR
([ADR-4](#adr-4-interface-between-frontend-and-backend) option 3). The runtime
solvers have the same question, with the model interface as the trait
([ADR-9](#adr-9-runtime-migration-strategy)).

## ADR-7: Crate Structure and Names

**Status:** Open, [#18490](https://github.com/OpenModelica/OpenModelica/issues/18490).

**Context:** The crates follow the `__OpenModelica_Interface` annotations of
the MetaModelica packages, not the building blocks.
`openmodelica_backend` contains the old backend and `SimCodeUtil`;
`openmodelica_backend_main` contains the scripting API and `Main`;
`openmodelica_frontend_base` contains the DAE toolbox. The largest crates are
bottlenecks of the build.

**Points to decide:**

* The crate per building block and per IR, see the
  [target structure](05-building-block-view.md#level-2-omc-target).
* The names of crates, modules and the `NF`/`NB` prefixes after the old
  frontend and the old backend are gone.
* Whether a rename comes with the redesign of a crate, or before it.

## ADR-8: Order of the Redesign

**Status:** Open. The meeting of 2026-12-15 proposed the new code generation
(M1) first, without waiting for the flip; the milestones in the
[solution strategy](04-solution-strategy.md#architecture-milestones) show
this order.

**Context:** Four large changes are planned: new code generation (M1),
explicit interfaces and a compiler context (M3), a backend interface (M4),
and the runtime (M5). M1 and M4 both change `SimCode`; with M1 first, M4
changes one code generation instead of many templates. The work on the new
backend goes on during all of them and must not be blocked. Removing the old
backend is not one of these changes: it follows when the new backend is
done.

**Options:**

1. M1 first, then M3 and M4. The code generation work goes on now; M4 later
   changes one code generation instead of many templates.
2. M3, then M4, then M1 (interfaces first). The backend interface is
   designed on a clean flat IR, and the new code generation reads the
   SimCode IR from the start.
3. M4 and M1 together. The SimCode IR is designed once, for the backend
   interface and for the new code generation.
4. In parallel, by different people, with the interface work limited to the
   new backend.

**Points to consider:** The old backend must be adapted to the backend
interface, but only with an adapter (`NFConvertDAE` and a conversion to the
SimCode IR); work on it is not useful otherwise. Changes of the interfaces
must be agreed with the developers of the new backend, so that their work
continues without long-running branches.

## ADR-9: Runtime Migration Strategy

**Status:** Proposed. Two experiments set the pattern for the algorithm
crates: [OMNonlinearSolvers](https://github.com/OpenModelica/OMNonlinearSolvers)
and [GBODE](https://github.com/AMIT-HSBI/GBODE).

**Context:** The C runtime is used by every simulation and every exported FMU
with the C target. The C++ runtime (`--simCodeTarget=Cpp`) has its own users;
many employees of ABB depend on it. The Rust runtime exists for `C+Rust`
and `wasm-jit` and implements the C ABI of the generated code. The goal is
one Rust runtime that replaces the C and the C++ runtime, also in FMUs.
After 2.0.0 the C and C++ runtimes need not stay, and their removal does
not wait for a major release.

**Options:**

1. **One algorithm at a time, in the C runtime.** Each algorithm becomes a
   Rust crate with a model trait and a generic C API. The C runtime calls it
   through the C API, and the C version is removed. When the C runtime's
   algorithms are in Rust, the Rust runtime takes over the driver.
2. **One algorithm at a time, in the Rust runtime.** The Rust runtime
   (`openmodelica_simulation_runtime`, used by `C+Rust`) is already a
   translation of the C runtime. Each algorithm becomes a Rust crate with a
   model trait, and replaces the translated version in the Rust runtime.
   The Rust runtime calls it directly through the trait, not through a C
   API. When the Rust runtime covers what the users of the C runtime need,
   it becomes the default, and the C runtime is no longer changed.
3. **The Rust runtime as a whole.** Extend the existing Rust runtime until it
   does all that the C runtime does, then switch the default.
4. **A new interface between generated code and runtime.** Change the code
   generator so that the generated code is a Rust model or implements the
   model traits directly.

**Recommendation:** Option 2. Each algorithm can be compared with the C
version on the same models (the testsuite runs the targets `C` and
`C+Rust`), and each step can be released. Rust code calls Rust code, so a C
API is needed only where a C host uses the algorithm. A new algorithm
replaces the old one without a flag that keeps both: CI and OMLT on the pull
request show that it works before the merge, and small problems are fixed
fast after it. Option 4 can follow, because the new code generation (M1) is
one lowering that can change together with the runtime.

**Consequences:** The C runtime gets no new algorithms; it stays as it is
until it is removed. An algorithm has a C API only when a C host needs
it, for example the C++ runtime or a tool outside OpenModelica. The ABI of
the generated code (`openmodelica_func.h`, `simulation_data.h`) must be
documented, because two runtimes implement it.

Before the C++ runtime can go, the features that its users depend on must be
known and covered by the Rust runtime. Which features these are is an open
task, to be done with ABB. RTE's Dynawo depends on the generated C code of
older releases; RTE gets what it needs in `maintenance/v1.28`, so the
generated code on `master` can change.

FMI is not the interface between the generated code and the runtime: a
`get` and `set` call per value costs too much in the inner loops. The FMI
export and import share as much code with the runtime as possible.

## ADR-10: Where Runtime Algorithms Live

**Status:** Open. Decided for GBODE: it stays its own repository, owned by
HSBI, and OpenModelica uses it as a dependency.

**Context:** The nonlinear solvers exist three times: in the C runtime, in
`openmodelica_nls` (a port of the C solver ladder in this repository), and in
OMNonlinearSolvers (separate crates for Newton and homotopy). GBODE is in its
own repository, owned by HSBI, and `openmodelica_solvers` has ODE solvers
too. Each has its own model interface. OMNonlinearSolvers and GBODE are
experiments for the pattern of the migration. OMNonlinearSolvers is in a
separate repository to keep it small and free to change, not as a decision
about its final place.

The options below are for the algorithms other than GBODE.

**Options:**

1. Separate repositories per algorithm family, published as crates, used by
   OpenModelica as dependencies.
2. All runtime crates in this repository (in `OMCompiler/SimulationRuntime/rust`),
   the separate repositories are merged when they are ready.
3. Separate repositories for development, and the crates move into this
   repository when OpenModelica uses them by default.

**Points to consider:** Separate repositories make the algorithms usable
without OpenModelica and give each a small CI. One repository makes changes
of the model interface across all algorithms and hosts one pull request.
The model interfaces must converge in each option. For GBODE, OpenModelica
pins a released version, and the Rust runtime uses GBODE's model interface
or an adapter to it; changes of the interface are agreed with HSBI.

## ADR-11: Replacing Susan

**Status:** Open. The goal is that Susan is removed (milestone M1). The
meeting of 2026-12-15 proposed the direction below.

**Context:** The code generators are Susan templates: 18 files, about
42,000 lines (`Template/*.tpl`), from which `build.rs` generates Rust. Susan
is a language that only OpenModelica uses, with its own parser and its own
interface files (`Template/*TV.mo`, the last `.mo` files of the compiler
besides the builtin declarations). The templates read almost any field of
`SimCode` and call into the DAE toolbox (interface I5). Of the dumps and
printers, only `SCodeDumpTpl` is still a template; the others are
hand-written Rust now.

The shared lowering of `wasm-jit` is hand-written Rust. It lowers `SimCode`
to one set of operations and translates them to wasm, to object files
(`cranelift`, `llvm`) or to C (`C.new`). C, `cranelift` and the C runtime use
the same data types, and `wasm-jit` moves to them too
([#18725](https://github.com/OpenModelica/OpenModelica/issues/18725)).

**Proposed direction:**

* What is generated: object files for the target (Cranelift, LLVM), wasm,
  and C source where source code is needed (`C.new`, for example for
  source-code FMUs), all from one lowering.
* How it is written: hand-written Rust that builds operations, with one
  small translation per output.
* `CodegenC.tpl` is removed, not kept next to `C.new`
  ([#18759](https://github.com/OpenModelica/OpenModelica/issues/18759)).
  FMU export uses the lowering.
* What RTE needs from the old C code generation is done in
  `maintenance/v1.28`; `master` does not keep the generated C code stable
  for Dynawo.

**Open questions:**

1. **Which output is the default?** Probably `cranelift` on all platforms:
   it compiles fast and needs no C compiler. OpenModelica cannot ship MSVC
   in its Windows installer (license), so on Windows the alternative is a C
   toolchain that each user installs. A C toolchain stays an optional
   install that OMEdit uses when it is there, for `C.new` and for the code
   of `Include` annotations. `llvm` gives faster simulation code for users
   who want it.
2. **What happens to the other templates?** The C++ templates
   (`CodegenCpp*.tpl`) serve the C++ runtime, which the Rust runtime is to
   replace (M5); the embedded templates (`ExperimentalEmbeddedC`, `ESP32`)
   have few users. Each is ported to the lowering, or removed with its
   target, after agreement with its users (for the C++ runtime: ABB).

**Points to consider:**

* The runtime migration (M5, [ADR-9](#adr-9-runtime-migration-strategy))
  decides what the runtime needs from the generated code.
* M1 reads the old `SimCode`. After M4 the lowering reads the SimCode IR
  ([ADR-5](#adr-5-interface-between-backend-and-code-generators)), and an
  output is an extension point
  ([ADR-6](#adr-6-how-building-blocks-are-exchanged)), so that research can
  add one.
* The printers become `Display` implementations or print functions in the
  IR crates, not code generators.
* When the last template is gone, Susan, the `tpl` crate and the `*TV.mo`
  files are removed.

## ADR-12: Build with Cargo

**Status:** Open. The goal is decided: `omc` can be built with `cargo build`.
How far CMake goes away is open.

**Context:** Today, CMake is the top-level build. It builds the third-party
libraries (SUNDIALS, Ipopt, LAPACK, ...), the C and C++ runtimes and the Qt
clients, calls cargo with the features and environment that the Rust crates
need, and installs everything into an install tree, where `omc` finds its
libraries and runtime relative to its own location. The
[migration plan][migration-plan] (section 3.2) makes the features that need C
libraries or the wasm toolchain non-default, so that `cargo check` works
without CMake. Rust developers and research projects expect that `cargo
build`, `cargo test` and rust-analyzer work on a clean checkout.

**Options:**

1. **Cargo for `omc`, CMake for the rest.** `cargo build` gives an `omc` that
   can translate models and simulate with `wasm-jit`. CMake builds the C and
   C++ runtimes, the third-party libraries and the clients, and makes the
   install tree.
2. **Cargo for `omc` and the C runtime.** Build scripts (`build.rs`) and
   `-sys` crates build the C runtime and the third-party libraries it needs,
   or find them on the system. CMake stays only for the Qt clients and the
   C++ runtime.
3. **Cargo only.** Possible when the C and C++ runtimes are replaced by the
   Rust runtime (M5) and the clients are built separately.

**Points to consider:**

* `omc` finds its runtime and data files relative to the install tree. Cargo
  has no install step for data files: either `omc` finds them in the source
  tree or in `OUT_DIR` during development, or a small `cargo xtask` makes the
  install tree.
* Third-party libraries: system packages, vendored `-sys` crates, or
  prebuilt archives. This decides how hard the Windows, macOS and wasm builds
  are.
* The packaging for releases (installers, Linux packages) can keep a driver
  of its own, as long as the developer build is plain cargo.
* Options 1 and 2 can be steps on the way to 3.

[migration-plan]: https://github.com/sjoelund/OpenModelica/blob/4581d872919e14a6a9388557018aa0d05b4638cf/OMCompiler/Compiler/OpenModelica.rs/doc/rust-migration-plan.md
