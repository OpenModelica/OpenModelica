# Introduction and Goals

OpenModelica is an open-source environment for modelling, simulation and
optimization with the [Modelica](https://modelica.org) language. Its centre is
the OpenModelica Compiler `omc`. `omc` loads Modelica libraries, checks and
instantiates models, transforms them into a form that can be solved
numerically, and generates simulation code. The generated code runs with one
of the simulation runtimes. Graphical and scripting clients such as OMEdit,
OMShell, OMNotebook, OMPython and OMJulia use `omc` through its scripting API.

This description covers `omc` and the simulation runtimes. The clients, OMSimulator
and the Modelica libraries are neighbours, see
[Context and Scope](03-context-and-scope.md).

## Driving Force

The OSMC board decided to move the development of OpenModelica to Rust
([discussion #18453][d18453]). `omc` was written in MetaModelica. On the
"flip" ([#18480][i18480]), the Rust that the tool `mmtorust` generated from the
MetaModelica sources became the source code, and the `.mo` sources of the
compiler were deleted. The flip kept the structure, the names and the data
model of the MetaModelica code: `omc` is now Rust written like MetaModelica.
It did not give `omc` a better architecture. The path from there to a clean
architecture in idiomatic Rust is the main topic of this description.

## Timeline

OpenModelica 2.0.0 is planned for 2027-06-30 ([milestone 2.0.0][m2]). It is
released with the state that `master` has at that time. It is not a
milestone of this architecture, and the architecture work does not plan
around it. The work on the new architecture starts now; most of the
structural changes land after 2.0.0.

The code generators change first: the shared lowering replaces the Susan
templates (milestone M1), before the flip if possible. After 2.0.0, the
architecture of the compiler itself changes: the frontend, the backend and
the code generation get clear interfaces, and the code moves to idiomatic
Rust (milestones M2 to M4, see
[Architecture Milestones](04-solution-strategy.md#architecture-milestones)).

After 2.0.0, the simulation runtime also moves to Rust, one algorithm at a
time, until one Rust runtime replaces the C and the C++ runtime. Two experiments in separate repositories set the tone for this
migration:
[OMNonlinearSolvers][oms-nls] (nonlinear solvers) and [GBODE][gbode]
(Runge-Kutta and multistep ODE solvers). They try out how a runtime algorithm
is split into crates, what its model interface and C API look like, how it is
tested against the C version, and how its design is documented. What works
there becomes the pattern for the other algorithms, see
[Migrating a Runtime Algorithm](08-cross-cutting-concepts.md#migrating-a-runtime-algorithm).

## Requirements Overview

| Function              | Description                                                                                                 |
| --------------------- | ----------------------------------------------------------------------------------------------------------- |
| Load libraries        | Parse Modelica files and packages, install library versions with the package manager                        |
| Edit models           | Give clients the structure, annotations and graphics of classes, and change them (OMEdit, the instance API) |
| Check and instantiate | Check a model against the Modelica Language Specification and flatten it to a flat model                    |
| Translate             | Transform the flat model (index reduction, matching, sorting, tearing, Jacobians) and generate code         |
| Simulate              | Compile and run the generated code with a simulation runtime and write the results                          |
| Exchange models       | Export and import FMUs (FMI 2.0 and 3.0)                                                                    |
| Script                | Run `.mos` scripts and serve the scripting API to clients                                                   |
| Run in the browser    | Translate and simulate in a web browser (WebAssembly, `wasm-jit`)                                           |
| Native code           | Compile the model code in `omc` to object files, without a C compiler (`cranelift`, `llvm`)                 |
| Other targets         | C++ runtime, embedded C, dynamic optimization, data reconciliation, and more                                |

## Quality Goals

The top quality goals for the architecture, in order of priority. The
[Quality Requirements](10-quality-requirements.md) make them measurable.

| Priority | Quality goal    | Motivation                                                                                                                                                                                                                                                                                                                   |
| -------- | --------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1        | Correctness     | Users trust the simulation results. `omc` follows the Modelica Language Specification and gives the same results after each refactoring.                                                                                                                                                                                     |
| 2        | Maintainability | Today only the source code documents the architecture, and the parts of the compiler have no clear interfaces. A developer must be able to change one part without knowing all others.                                                                                                                                       |
| 3        | Exchangeability | OpenModelica is a platform for research: universities and research institutes are members of the OSMC. A research project must be able to replace a building block with an alternative (a backend module, a solver, a code generator, a whole backend) or add an optional one, without changes to the other building blocks. |
| 4        | Performance     | Users expect fast translation of large models, fast simulation, and a short response time of OMEdit for large libraries.                                                                                                                                                                                                     |
| 5        | Portability     | Linux, macOS and Windows on x86_64 and arm64, and the web browser, with the same results.                                                                                                                                                                                                                                    |

## Stakeholders

| Role                                      | Expectations                                                                                                                                                                                                                                                                                                                                     |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| OSMC board and members                    | The OSMC has industrial and academic members (universities and research institutes). Industrial members expect a sustainable code base and industrial quality; academic members expect a platform for research and teaching, see [Exchangeability](#quality-goals). Both expect the 2.0.0 goals and a code base that more developers can work on |
| Industrial users of the runtimes          | ABB: many employees use the C++ runtime; a Rust runtime must work for them before the C++ runtime goes. RTE: Dynawo works on the generated C code of OpenModelica 1.12 and 1.24, and RTE moves to 1.28; what they need in the old C code generation is done in `maintenance/v1.28`                                                               |
| Compiler developers                       | Clear interfaces between frontend, backend, code generation and scripting API; idiomatic Rust; fast builds; unit tests per crate                                                                                                                                                                                                                 |
| Developers who know the MetaModelica code | Code they still recognize while it changes, and a documented path from MetaModelica-style Rust to idiomatic Rust, with examples ([levels](08-cross-cutting-concepts.md#from-metamodelica-style-rust-to-idiomatic-rust), [ADR-1](09-architecture-decisions.md#adr-1-path-to-idiomatic-rust))                                                      |
| Runtime and solver developers             | Solvers that can be developed and tested without `omc`, and used by the C runtime, the Rust runtime and FMUs                                                                                                                                                                                                                                     |
| Client developers (OMEdit, OMPython, ...) | A stable, documented scripting API with structured (JSON) output                                                                                                                                                                                                                                                                                 |
| Library developers and modellers          | Correct results, good error messages, fast translation and simulation                                                                                                                                                                                                                                                                            |
| Tool integrators                          | Standard-conforming FMUs, and an `omc` that can be embedded                                                                                                                                                                                                                                                                                      |
| Researchers and students                  | Building blocks that can be replaced or added for a research project, for example a new backend module, a new solver or a new code generator, without a fork of OpenModelica and with the rest of the toolchain unchanged                                                                                                                        |
| AI coding agents                          | Documented architecture and rules ([AGENTS.md](../../../AGENTS.md)), so that their changes fit the design                                                                                                                                                                                                                                        |

[d18453]: https://github.com/OpenModelica/OpenModelica/discussions/18453
[i18480]: https://github.com/OpenModelica/OpenModelica/issues/18480
[m2]: https://github.com/OpenModelica/OpenModelica/milestone/7
[oms-nls]: https://github.com/OpenModelica/OMNonlinearSolvers
[gbode]: https://github.com/AMIT-HSBI/GBODE
