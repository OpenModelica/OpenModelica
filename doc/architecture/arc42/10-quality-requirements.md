# Quality Requirements

The quality goals are in [Introduction and Goals](01-introduction-and-goals.md#quality-goals).
This section makes them measurable. A value "to be defined" is an open task
for this description.

## Quality Tree

```mermaid
flowchart LR
  Q[Quality] --> C[Correctness]
  Q --> M[Maintainability]
  Q --> P[Performance]
  Q --> O[Portability]
  Q --> X[Exchangeability]
  C --> C1[Same results after a refactoring]
  C --> C2[Specification conformance]
  M --> MT1[Changes stay in one stage]
  M --> MT2[Stages testable alone]
  M --> MT3[Fast build for one change]
  M --> MT4[Idiomatic Rust, crate by crate]
  P --> P1[Translation time]
  P --> P2[Simulation time]
  P --> P3[OMEdit response time]
  O --> O1[Linux, macOS, Windows, web]
  X --> X1[Replace a building block]
  X --> X2[Add an optional building block]
  X --> X3[Compare an alternative with the default]
```

## Quality Scenarios

| ID                      | Quality         | Scenario                                                                                                 | Measure                                                                                                                                                                                                 |
| ----------------------- | --------------- | -------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| <a id="qs-1"></a>QS‑1   | Correctness     | A developer refactors a stage without the intention to change its behaviour.                             | The testsuite output for `C`, `C+Rust` and `wasm-jit` does not change.                                                                                                                                  |
| <a id="qs-2"></a>QS‑2   | Correctness     | A crate moves up one level on the path to idiomatic Rust.                                                | The testsuite output does not change. For changes of data structures in hot paths, the OMLT translation time does not get worse.                                                                        |
| <a id="qs-3"></a>QS‑3   | Correctness     | A runtime algorithm moves from C to Rust.                                                                | The same results as the C version on the testsuite models, within the tolerance of the reference files.                                                                                                 |
| <a id="qs-4"></a>QS‑4   | Maintainability | A developer adds a module to the backend.                                                                | Only backend crates change. (Target, after M3.)                                                                                                                                                         |
| <a id="qs-5"></a>QS‑5   | Maintainability | A developer tests a backend module or a code generator.                                                  | The test reads an IR from a file and runs without the frontend or the backend. (Target, after M3.)                                                                                                      |
| <a id="qs-6"></a>QS‑6   | Maintainability | A developer changes one `.rs` file in a stage.                                                           | Only that crate and the crates that depend on it are rebuilt. `cargo check -p <crate>` works in the source tree (since the flip).                                                                       |
| <a id="qs-7"></a>QS‑7   | Maintainability | A new developer looks for the code of a stage.                                                           | This description names the crate, its entry function and its IRs.                                                                                                                                       |
| <a id="qs-8"></a>QS‑8   | Performance     | OMLT translates the open-source libraries.                                                               | The translation time is not more than that of the C `omc` of release 1.28 (2026-11-18: the Rust `omc` needed 0.89x). Per library: to be defined.                                                        |
| <a id="qs-9"></a>QS‑9   | Performance     | A user simulates a model with the default settings.                                                      | To be defined, per target and library.                                                                                                                                                                  |
| <a id="qs-10"></a>QS‑10 | Performance     | A user opens a class of a large library in OMEdit.                                                       | To be defined ([#10436](https://github.com/OpenModelica/OpenModelica/issues/10436), [#18446](https://github.com/OpenModelica/OpenModelica/issues/18446)).                                               |
| <a id="qs-11"></a>QS‑11 | Portability     | A pull request changes a stage.                                                                          | It builds and passes CI on Linux; on Windows and macOS when labelled; on wasm32 for the `wasm-jit` lane.                                                                                                |
| <a id="qs-12"></a>QS‑12 | Exchangeability | A research project implements a new tearing method.                                                      | It is a new crate that implements the tearing trait and is selected by an option. No other crate changes. (Target, [ADR-6](09-architecture-decisions.md#adr-6-how-building-blocks-are-exchanged).)      |
| <a id="qs-13"></a>QS‑13 | Exchangeability | A research project adds an optional backend module, for example a new analysis after sorting.            | The module is registered at an extension point and is off by default. With the module off, the testsuite output does not change.                                                                        |
| <a id="qs-14"></a>QS‑14 | Exchangeability | A research project replaces the ODE solver of the runtime.                                               | The solver implements the model interface of the runtime and is selected with a simulation flag. The runtime driver does not change.                                                                    |
| <a id="qs-15"></a>QS‑15 | Exchangeability | A researcher compares an alternative backend module with the default.                                    | Both run on the same IR, read from a file, and their results can be compared without the frontend. (Target, after M3.)                                                                                  |
| <a id="qs-16"></a>QS‑16 | Exchangeability | A research project replaces a whole stage, for example the backend.                                      | The new stage reads the flat IR and writes the SimCode IR; the scripting API selects it by an option. (Target, after M4.)                                                                               |
| <a id="qs-17"></a>QS‑17 | Correctness     | A model contains an error.                                                                               | `omc` reports a message and does not stop the process (no `panic!` for user input).                                                                                                                     |
| <a id="qs-18"></a>QS‑18 | Maintainability | A developer who knows the MetaModelica code reads a crate at level L2 or higher.                         | They find the functions they know (names change only at L4), and the guide with before-and-after examples explains each change.                                                                         |
| <a id="qs-19"></a>QS‑19 | Correctness     | A model that a C++ runtime user (for example at ABB) simulates today is simulated with the Rust runtime. | The same results within the tolerances of the reference files, with the features and settings that the user needs. Condition for the removal of the C++ runtime.                                        |
| <a id="qs-20"></a>QS‑20 | Maintainability | A new developer or a research project clones the repository and builds `omc`.                            | `cargo build` builds `omc` without CMake and without a manual install of other tools than the Rust toolchain and a C compiler (target, [ADR-12](09-architecture-decisions.md#adr-12-build-with-cargo)). |
| <a id="qs-21"></a>QS‑21 | Portability     | A user on Windows installs OpenModelica and simulates a model.                                           | No C compiler is needed for models without external C code (target, [ADR-11](09-architecture-decisions.md#adr-11-replacing-susan)).                                                                     |
| <a id="qs-22"></a>QS‑22 | Portability     | A user on one platform exports an FMU for Linux, macOS and Windows on x86_64 and arm64.                  | The FMU has binaries for all these platforms, made without Docker and without source code (target, [Deployment View](07-deployment-view.md#cross-compilation)).                                         |
| <a id="qs-23"></a>QS‑23 | Maintainability | A user sets compiler and simulation options for a model.                                                 | All options can be given as annotations in the model, OMEdit checks them, and the set can be stored and loaded ([Configuration](08-cross-cutting-concepts.md#configuration-flags-and-settings)).        |
