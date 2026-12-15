# Solution Strategy

## Principles

1. **The language first, the design second.** The flip
   ([migration plan](https://github.com/sjoelund/OpenModelica/blob/4581d872919e14a6a9388557018aa0d05b4638cf/OMCompiler/Compiler/OpenModelica.rs/doc/rust-migration-plan.md))
   was mechanical: the Rust code has the structure of the MetaModelica code.
   The redesign happens now, in Rust, where the compiler and the type system
   help with large refactorings. The code moves from MetaModelica-style Rust to
   idiomatic Rust crate by crate, through defined
   [levels](08-cross-cutting-concepts.md#from-metamodelica-style-rust-to-idiomatic-rust)
   ([ADR-1](09-architecture-decisions.md#adr-1-path-to-idiomatic-rust)). New
   code is idiomatic from the start.
2. **A pipeline with intermediate representations as interfaces.** `omc` is a
   sequence of stages: parse, frontend, backend, code generation. Between two
   stages there is one intermediate representation (IR). The IR and the entry
   function of the next stage are the interface. A stage depends on the IR it
   reads and the IR it writes, not on the internals of the stage before or
   after it. See
   [Interfaces between the compiler parts](05-building-block-view.md#interfaces-between-the-compiler-parts).
3. **Interfaces are crate boundaries.** Rust enforces visibility at the crate
   level. A stage is a crate (or a small group of crates) with a small public
   API. Everything else is `pub(crate)`. A dependency that is not in
   `Cargo.toml` cannot be used by accident.
4. **Replace behind an interface, then remove.** A new part is built behind
   the same interface as the old part, both run side by side, the testsuite
   compares them, and then the old part is removed. OpenModelica did this with
   the new frontend, and does it now with the new backend. The same applies to
   code generation (Susan to a new code generation) and to runtime
   algorithms (C to Rust).
5. **Explicit state.** A stage gets what it needs as arguments: options,
   caches and the place for its messages, in a compiler context
   ([ADR-2](09-architecture-decisions.md#adr-2-compiler-context-instead-of-global-state)).
   No new global state.
6. **One algorithm, several hosts.** A runtime algorithm (an ODE solver, a
   nonlinear solver, a result writer) does not know where the model comes from.
   It works against a model interface (a Rust trait). The C runtime, the Rust
   runtime, `wasm-jit` and FMUs are hosts that implement this interface.
   [OMNonlinearSolvers][oms-nls], [GBODE][gbode] and
   [openmodelica_solvers](../../../OMCompiler/SimulationRuntime/rust/openmodelica_solvers/src/lib.rs)
   follow this pattern.
7. **Extension points for research.** Where research replaces or adds
   building blocks, the architecture has an extension point: a trait that the
   alternative implements, and an option that selects it. A research project
   adds a crate; it does not edit the pipeline. See
   [Extension Points](08-cross-cutting-concepts.md#extension-points).
8. **Small steps that keep the output.** Each step is one pull request. A
   refactoring does not change the testsuite output. A behaviour change is a
   separate pull request.

## Quality Goals and Approaches

| Quality goal    | Approach                                                                                                                                                                                           |
| --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Correctness     | Regression testsuite with reference output on three simulation targets; refactorings keep the output; unit tests per crate                                                                         |
| Maintainability | Stages with IRs as interfaces (principles 2 and 3); crates move to idiomatic Rust through levels L0 to L4; remove the duplicated parts (old backend, two `SimCode`); this description as the map   |
| Performance     | Owned Rust data structures instead of the MetaModelica ones where profiles show a need ([cross-cutting concepts](08-cross-cutting-concepts.md#data-structures)); OMLT measurements                 |
| Portability     | One code base for native and wasm32; CI on Linux, macOS, Windows and wasm                                                                                                                          |
| Exchangeability | Extension points with a trait and a selecting option (principle 7); IRs that can be written and read, so that an alternative stage can be tested alone; a compiler context instead of global state |

## Architecture Milestones

**Starting point.** The flip is done ([#18480][i18480]): the Rust that
`mmtorust` generated from the MetaModelica sources is the source code of
`omc`, and the `.mo` sources of the compiler are deleted. Before the flip,
bootstrapping and the C build of `omc` ([#18485][i18485]), the old frontend
([#18487][i18487]), FMI 1.0 ([#6143][i6143]) and MetaModelica language
support with the MetaModelica runtime and Boehm GC ([#18488][i18488]) were
removed, and the scripting API moved to the new frontend
([#18486][i18486]). OpenModelica
1.28 is released; `maintenance/v1.28` keeps the MetaModelica sources and the C
`omc`. How the project got there is in the [migration plan][migration-plan].

The milestones below start from there; M1 does not wait for the flip and is
already in progress. They are a proposal. That the new code generation comes
first is decided (2026-12-15); the order of the others is open
([ADR-8](09-architecture-decisions.md#adr-8-order-of-the-redesign)).
The releases of OpenModelica are not milestones of the architecture: a
release ships the state of `master` at that time. This holds for 2.0.0
(planned for 2027-06-30) and for all later releases. OpenModelica does not
collect breaking changes for major releases, so no milestone waits for one.

```mermaid
flowchart LR
  M1[M1 New code generation,<br/>no Susan]
  S([Flip done,<br/>1.28 released]) --> M2[M2 Clean Rust]
  M2 --> M3[M3 Compiler interfaces]
  M3 --> M4[M4 Backend interface]
  S --> M5[M5 One Rust runtime]
  M1 -.-> M4
```

| ID  | Milestone           | Content                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Issues and decisions                                                                                                                                                                                                                                                                                                        | Date (preliminary)               | Status      |
| --- | ------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------- | ----------- |
| M1  | New code generation | The shared lowering (`cranelift`, `llvm`, `C.new`, `wasm-jit`) replaces the Susan templates. `CodegenC.tpl` is removed, not kept next to `C.new`. FMU export uses the lowering. For the C++ and embedded templates, it is open if they are ported or removed with their targets ([ADR-11](09-architecture-decisions.md#adr-11-replacing-susan)). The printers become print functions of the IR crates. Susan, the `tpl` crate and the `*TV.mo` files are removed. M1 reads the old `SimCode`. | [ADR-11](09-architecture-decisions.md#adr-11-replacing-susan), [#18759][i18759], [#18725][i18725]                                                                                                                                                                                                                           | now, before the flip if possible | In progress |
| M2  | Clean Rust          | Lint burn-down (all crates to level L1), `mmtorust` removed, frontend and backend crates renamed                                                                                                                                                                                                                                                                                                                                                                                              | [#18489][i18489], [#18490][i18490], [ADR-7](09-architecture-decisions.md#adr-7-crate-structure-and-names)                                                                                                                                                                                                                   | about 6 weeks after the flip     | In progress |
| M3  | Compiler interfaces | The IRs between the stages are explicit crates. The new backend reads a flat model, not the frontend internals. A compiler context replaces the global state. Typed options and diagnostics. Extension points for backend modules, matching and tearing. The crates of the IRs and the stages reach level L2 or L3.                                                                                                                                                                           | [ADR-4](09-architecture-decisions.md#adr-4-interface-between-frontend-and-backend), [ADR-2](09-architecture-decisions.md#adr-2-compiler-context-instead-of-global-state), [ADR-3](09-architecture-decisions.md#adr-3-errors-and-diagnostics), [ADR-6](09-architecture-decisions.md#adr-6-how-building-blocks-are-exchanged) | starts now, mostly after 2.0.0   | Proposed    |
| M4  | Backend interface   | One interface for all backends: a backend reads the flat IR and writes the SimCode IR, and the scripting API selects it by an option. The new backend and the old backend (with `NFConvertDAE` inside it) are both behind this interface. Work on the new backend goes on behind it without interruption. The code generation of M1 moves to the SimCode IR.                                                                                                                                  | [ADR-5](09-architecture-decisions.md#adr-5-interface-between-backend-and-code-generators), [ADR-6](09-architecture-decisions.md#adr-6-how-building-blocks-are-exchanged)                                                                                                                                                    | after M3                         | Proposed    |
| M5  | One Rust runtime    | Runtime algorithms as Rust crates, one at a time, used directly by the Rust runtime. One Rust runtime replaces the C and the C++ runtime, also in FMUs. Nonlinear solvers and GBODE first.                                                                                                                                                                                                                                                                                                    | [ADR-9](09-architecture-decisions.md#adr-9-runtime-migration-strategy), [ADR-10](09-architecture-decisions.md#adr-10-where-runtime-algorithms-live)                                                                                                                                                                         | after M3                         | Experiments |

The move to idiomatic Rust is not a milestone of its own. It goes on during
all milestones, crate by crate through the levels L0 to L4 of the
[cross-cutting concepts](08-cross-cutting-concepts.md#levels). M2 brings all
crates to L1. M1, M3 and M4 raise the crates they touch, because a
redesigned module is written at the target level. The level of each crate is
in the [building block view](05-building-block-view.md#level-2-omc-today).

M1 has started: most printers are hand-written Rust now, and the shared
lowering of `wasm-jit` also writes native code (`cranelift`, `llvm`) and C
(`C.new`) ([#18759][i18759]); see [Code Generation](#code-generation). M1
reads the old `SimCode` as it is. The SimCode IR of M4
([ADR-5](09-architecture-decisions.md#adr-5-interface-between-backend-and-code-generators))
changes one code generation instead of many templates (dashed line).

The new backend is also not a milestone of this architecture. It is
developed during all milestones, and the milestones must not stop that work.
M3 and M4 give it a defined place: from M4 on, it is one backend behind the
backend interface. When it passes the testsuite and the libraries, it becomes
the default, and the old backend, `NFConvertDAE` and the DAE toolbox are
removed. That date depends on the maturity of the new backend, not on the
architecture work, and no milestone waits for it.

## Code Generation

One lowering, several outputs. The shared lowering turns `SimCode` into one
set of operations on the C data types of the runtime. A small back end per
output translates these operations:

| Output    | `--simCodeTarget` | Use                                                                                              |
| --------- | ----------------- | ------------------------------------------------------------------------------------------------ |
| Cranelift | `cranelift`       | Fast compilation in `omc`, no C compiler. The probable default on all platforms                  |
| LLVM      | `llvm`            | Optimized object files, compiled in `omc` with the shared `libLLVM` that is installed with `omc` |
| C source  | `C.new`           | Source code for a C compiler, for source-code FMUs and for users who need C                      |
| wasm      | `wasm-jit`        | Simulation in the browser and in `omc`                                                           |

Because Cranelift and LLVM compile the model in `omc` for any target, the
same installation can make executables and FMUs for other platforms (see
[Deployment View](07-deployment-view.md#cross-compilation)). A C compiler is
needed only for `C.new` and for the code of `Include` annotations. On
Windows, OpenModelica cannot ship MSVC in its installer (license), so a
default without a C compiler matters most there. The default target is open
([ADR-11](09-architecture-decisions.md#adr-11-replacing-susan)).

## Runtime

One runtime: the Rust runtime replaces the C and the C++ runtime (M5), for
executables, `wasm-jit` and FMUs. The FMI export and import share as much
code as possible with it. FMI is not the interface between the generated
code and the runtime: a `get` and `set` call per value costs too much in the
inner loops of a simulation. See
[Runtime Target](05-building-block-view.md#runtime-target).

Before M5, two experiments outside of this repository
([OMNonlinearSolvers][oms-nls], [GBODE][gbode]) establish the pattern for
migrating a runtime algorithm
([cross-cutting concepts](08-cross-cutting-concepts.md#migrating-a-runtime-algorithm)).
The Rust runtime in
[OMCompiler/SimulationRuntime/rust](../../../OMCompiler/SimulationRuntime/rust)
already has ports of some C algorithms, see
[Building Block View](05-building-block-view.md#simulation-runtimes).

[migration-plan]: https://github.com/sjoelund/OpenModelica/blob/4581d872919e14a6a9388557018aa0d05b4638cf/OMCompiler/Compiler/OpenModelica.rs/doc/rust-migration-plan.md
[i6143]: https://github.com/OpenModelica/OpenModelica/issues/6143
[i18480]: https://github.com/OpenModelica/OpenModelica/issues/18480
[i18485]: https://github.com/OpenModelica/OpenModelica/issues/18485
[i18486]: https://github.com/OpenModelica/OpenModelica/issues/18486
[i18487]: https://github.com/OpenModelica/OpenModelica/issues/18487
[i18488]: https://github.com/OpenModelica/OpenModelica/issues/18488
[i18489]: https://github.com/OpenModelica/OpenModelica/issues/18489
[i18490]: https://github.com/OpenModelica/OpenModelica/issues/18490
[i18725]: https://github.com/OpenModelica/OpenModelica/issues/18725
[i18759]: https://github.com/OpenModelica/OpenModelica/issues/18759
[oms-nls]: https://github.com/OpenModelica/OMNonlinearSolvers
[gbode]: https://github.com/AMIT-HSBI/GBODE
