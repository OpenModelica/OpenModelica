# Building Block View

## Level 1: OpenModelica

```mermaid
flowchart TB
  subgraph clients [Clients, not in scope]
    omedit[OMEdit, OMShell, OMNotebook, OMPlot]
    zmq[OMPython, OMJulia, OMMatlab]
  end

  subgraph omcbox [omc]
    api[Scripting API]
    compiler[Compiler pipeline]
  end

  subgraph runtimes [Simulation runtimes]
    crt[C runtime]
    cpprt[C++ runtime]
    rsrt[Rust runtime]
  end

  omedit -- C ABI --> api
  zmq -- ZeroMQ --> api
  api --> compiler
  compiler -- generated C, native objects --> crt
  compiler -- generated C --> rsrt
  compiler -- generated C++ --> cpprt
  compiler -- wasm-jit --> rsrt
```

| Building block | Responsibility                                                                                                                                                     | Source                                                                                                                                   |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `omc`          | Compiler and scripting environment                                                                                                                                 | [OMCompiler/Compiler](../../../OMCompiler/Compiler)                                                                                      |
| C runtime      | Runs the generated C code: solvers, events, initialization, FMI export, result files (`--simCodeTarget=C`), and the native code of `C.new`, `cranelift` and `llvm` | [OMCompiler/SimulationRuntime/c](../../../OMCompiler/SimulationRuntime/c)                                                                |
| C++ runtime    | Runs the generated C++ code (`--simCodeTarget=Cpp`)                                                                                                                | [OMCompiler/SimulationRuntime/cpp](../../../OMCompiler/SimulationRuntime/cpp)                                                            |
| Rust runtime   | Runs the generated C code (`C+Rust`), or, with parts of the C runtime compiled to wasm32, a wasm module in `omc` (`wasm-jit`)                                      | [OMCompiler/SimulationRuntime/rust](../../../OMCompiler/SimulationRuntime/rust)                                                          |
| Clients        | User interfaces and language bindings; they use the scripting API                                                                                                  | [OMEdit](../../../OMEdit), [OMShell](../../../OMShell), [OMNotebook](../../../OMNotebook), [OMPlot](../../../OMPlot), other repositories |

## Level 2: omc Today

The compiler is a pipeline. The scripting API drives it and also calls into
most stages directly.

```mermaid
flowchart LR
  src[/Modelica files/] --> parser[Parser]
  parser -- Absyn --> scode[AbsynToSCode]
  scode -- SCode --> nf[Frontend NF]
  nf -- FlatModel --> conv[NFConvertDAE]
  conv -- DAE --> ob[Old backend OB]
  nf -- FlatModel + NF internals --> nb[New backend NB]
  ob -- BackendDAE --> simcode[SimCodeUtil]
  nb -- NSimCode --> nsconv[NSimCode.convert]
  nsconv -- SimCode --> tpl
  simcode -- SimCode --> tpl[Susan templates]
  simcode -- SimCode --> low[Shared lowering]
  tpl --> code[/C, C++, FMU, embedded C/]
  low --> wmod[/wasm module, object files, C/]

  api[Scripting API] --> parser
  api --> nf
  api --> simcode
  nf -. BackendInterface .-> api
```

The dotted arrow is a call-back from the frontend into the scripting API (I8).

| Building block          | Responsibility                                                                                                                                                            | Crates (`openmodelica_` omitted)                                                                        | Main modules                                                           | Level                    |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- | ------------------------ |
| Parser                  | Modelica text to the abstract syntax tree `Absyn`                                                                                                                         | `ast`                                                                                                   | `Absyn`, the hand-written parser                                       | L0                       |
| Loader, package manager | Find, load and install libraries                                                                                                                                          | `loader`, `package_manager`                                                                             | `ClassLoader`, `PackageManagement`                                     | L0                       |
| SCode                   | Simplified AST that the frontend reads                                                                                                                                    | `frontend_types`, `frontend_dump`                                                                       | `SCode`, `AbsynToSCode`                                                | L0                       |
| Frontend (NF)           | Lookup, instantiation, typing, constant evaluation, flattening, connections                                                                                               | `nf_frontend`                                                                                           | `NFInst`, `NFLookup`, `NFTyping`, `NFFlatten`, ...                     | L0                       |
| Instance API            | Class structure and annotations for OMEdit (`getModelInstance`)                                                                                                           | `nf_api`                                                                                                | `NFApi`, `NFInstanceAPI`                                               | L0                       |
| DAE toolbox             | The `DAE` representation and its utilities, used by the old backend, `SimCode` and the templates                                                                          | `frontend_base`, `frontend_types`, what remains of `frontend`                                           | `DAE`, `Expression`, `ComponentReference`, `Types`, `Ceval`, ...       | L0                       |
| Old backend (OB)        | Symbolic transformation of the DAE: matching, index reduction, sorting, tearing, Jacobians                                                                                | `backend`, `backend_opt`, `backend_pipeline`, `backend_types`, `backend_util`, `backend_tools`, `hpcom` | `BackendDAE*`, `BackendDAEPipeline`, `Matching`, `Tearing`, ...        | L0                       |
| New backend (NB)        | The same on array-preserving data structures (`--newBackend`)                                                                                                             | `nbackend`                                                                                              | `NBackendDAE`, `NB*`, `NSim*`                                          | L0                       |
| SimCode                 | The input of the code generators: variables, equation blocks, Jacobians, functions, settings, and the init file `_init.bin`                                               | `simcode_types`, `simcode_util`, `simcode` (`SimCodeUtil`), `backend_main` (`SimCodeMain`)              | `SimCode`, `SimCodeUtil`, `SerializeInitBin`, `SimCodeMain`            | L0                       |
| Code generators         | C, C++, FMU and embedded C code from `SimCode`                                                                                                                            | `codegen*`, `tpl`, `susan`                                                                              | `Template/*.tpl` (Susan writes Rust in `build.rs`)                     | generated                |
| Shared lowering         | Lowers `SimCode` to one set of operations, and writes them as a wasm module (`wasm-jit`), as object files with Cranelift or LLVM (`cranelift`, `llvm`), or as C (`C.new`) | `codegen_wasm_jit`, `wasm_jit`                                                                          | `CodegenWasmJit`                                                       | hand-written             |
| Printers                | Modelica text of `Absyn`, the flat model, DAE expressions, variable names, GraphML, visualization XML                                                                     | in the crates of the modules that they print                                                            | `*.handwritten.rs` (for example `Dump`, `DAEDump`, `ExpressionBasics`) | hand-written             |
| Scripting API           | The `OpenModelica.Scripting` functions, the interpreter for `.mos`, the interactive modes                                                                                 | `backend_main`, `script_util`, `program_util`, `scripting_qt`                                           | `CevalScript`, `CevalScriptBackend`, `Interactive`, `Main`             | L0                       |
| Foundation              | MetaModelica runtime types, flags, errors, system functions, lists, maps                                                                                                  | `metamodelica`, `util`, `util_datatypes_basic`, `error`, `ast_collections`                              | `List`, `Array`, `Flags`, `Error`, `System`, ...                       | L0 (partly hand-written) |
| Launcher, library       | The `omc` executable, the shared library that OMEdit loads, and `libOMCDLL`                                                                                               | `openmodelica`, `libopenmodelica_compiler`, `omc_capi`                                                  |                                                                        | hand-written             |

The crates are in [OMCompiler/Compiler](../../../OMCompiler/Compiler), one
directory per crate. The module files keep the names of the MetaModelica
packages, so `NFInst.mo` became `NFInst.rs`; `git log <flip>^ -- <file>.mo`
shows the history before the flip. The crates follow the
`__OpenModelica_Interface` annotations of the MetaModelica packages, not the
building blocks. For example, `openmodelica_backend_main` contains the
scripting API, `SimCodeMain` and `Main`. The old backend is split into crates
by build order ([#18681][p18681]): `backend_pipeline` contains the pipeline
and the modules that run it again (`SymbolicJacobian`, `Initialization`,
`DAEMode`, `DataReconciliation`, ...).

The column "Level" is the level of the crates on the
[path to idiomatic Rust](08-cross-cutting-concepts.md#levels). Update it when
a crate moves up.

## Interfaces Between the Compiler Parts

This is the part of the architecture that is missing today. The table lists
each interface, what crosses it, and what is wrong with it. The target column
is a proposal; the decisions are in the [ADRs](09-architecture-decisions.md).

| ID  | From → to                  | Today                                                                                                                                                                                                                                                                                                                                     | Problem                                                                                                                                                                                                                                                                    | Target                                                                                                                                                                             |
| --- | -------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| I1  | Parser → frontend          | `Absyn.Program`, then `SCode.Program` from `AbsynToSCode`                                                                                                                                                                                                                                                                                 | Clean. `Absyn` still has MetaModelica constructs (`uniontype`, `list<>`, ...) that the builtin declaration files use ([#18489][i18489]).                                                                                                                                   | Keep. A syntax crate with `Absyn` and `SCode` only.                                                                                                                                |
| I2  | Frontend entry             | `NFInst.instClassInProgram(classPath, program, annotationProgram, ...) → (FlatModel, FunctionTree, String)`                                                                                                                                                                                                                               | Options come from global flags, messages go to a global buffer, the third output is a dump string.                                                                                                                                                                         | `instantiate(&Context, &Program, &Path) → Result<FlatModel, Diagnostics>`                                                                                                          |
| I3  | Frontend → old backend     | `NFConvertDAE.convert` turns the `FlatModel` into `DAE.DAElist`                                                                                                                                                                                                                                                                           | A second representation of the same model. It keeps the DAE toolbox alive.                                                                                                                                                                                                 | Inside the old backend, behind the backend interface (M4). Removed with the old backend.                                                                                           |
| I4  | Frontend → new backend     | `NBackendDAE.lower(FlatModel, FunctionTree, ...)`                                                                                                                                                                                                                                                                                         | The flat model is not a closed IR. The new backend imports 43 of the 86 NF packages. A `ComponentRef` points to an `InstNode` of the instance tree. `NFVariable` has a `backendinfo` field of the package `NFBackendExtension`, which is backend data inside the frontend. | A flat-model IR crate that both depend on; the backend does not depend on the frontend crate ([ADR-4](09-architecture-decisions.md#adr-4-interface-between-frontend-and-backend)). |
| I5  | Backend → code generators  | The old `SimCode` record (`simcode_types`), with DAE expressions and `BackendDAE` types. The new backend builds `NSimCode` and converts it with `NSimCode.SimCode.convert`. The templates and the shared lowering both read it.                                                                                                           | Two `SimCode`s and a conversion. The code generators depend on the DAE toolbox (`frontend_base`). The templates read any field of `SimCode`, so a change of `SimCode` can break a generator that nobody tests.                                                             | One `SimCode` on the new types, in its own crate ([ADR-5](09-architecture-decisions.md#adr-5-interface-between-backend-and-code-generators)).                                      |
| I6  | Generated code → runtime   | C ABI: `openmodelica_func.h`, `simulation_data.h` (`DATA`, `MODEL_DATA`, callbacks), with the same struct layout on all targets (`util/omc_abi.h`). The model data that does not change is in `<model>_init.bin` (`util/omc_init_bin.h`). `wasm-jit` uses the same C data types; its metadata is the `openmodelica_sim_meta` wire format. | Documented only by the headers and the templates. The Rust runtime implements the same ABI for `C+Rust` and `wasm-jit`, with a Rust mirror of the structs (`abi.rs`).                                                                                                      | A documented, versioned ABI ([ADR-9](09-architecture-decisions.md#adr-9-runtime-migration-strategy)).                                                                              |
| I7  | Scripting API → stages     | `CevalScriptBackend` calls the parser, the frontend, `SimCodeMain` and many utilities directly                                                                                                                                                                                                                                            | No entry function per stage: the scripting API knows the internals of each stage. (`FCore.Cache` and `FGraph.Graph` of the old frontend are removed, [#18625][p18625], [#18663][p18663].)                                                                                  | The scripting API calls each stage through its entry function (I2, I4, I5).                                                                                                        |
| I8  | Frontend → scripting API   | `BackendInterface.evalScriptingFunction` and `lookupScriptVariable`: the frontend calls back into the scripting API                                                                                                                                                                                                                       | A dependency in the wrong direction, solved today with a function pointer in a global root.                                                                                                                                                                                | A trait object in the compiler context.                                                                                                                                            |
| I9  | Scripting API declarations | `OpenModelica.Scripting` in `NFModelicaBuiltin.mo` only ([#18720][p18720]). `scripting_api_gen` writes `OpenModelicaScriptingAPI.mo` from it, and `mmtorust` the Qt binding for OMEdit.                                                                                                                                                   | Two generators, and one of them is `mmtorust`, which goes away after the flip.                                                                                                                                                                                             | `scripting_api_gen` writes the Rust API and the Qt binding ([#18481][i18481]).                                                                                                     |
| I10 | Cross-cutting              | `Flags`, the `Global` roots (`thread_local` in `Globals.rs`), `ErrorExt`, `SymbolTable`                                                                                                                                                                                                                                                   | Every stage reads and writes global state. Not visible in any signature.                                                                                                                                                                                                   | A compiler context ([ADR-2](09-architecture-decisions.md#adr-2-compiler-context-instead-of-global-state)).                                                                         |

## Level 2: omc Target

A proposal for the structure after M4. The names are placeholders until
[ADR-7](09-architecture-decisions.md#adr-7-crate-structure-and-names) and
[#18490][i18490] are decided.

```mermaid
flowchart LR
  subgraph base [Foundation]
    context[context: options,<br/>diagnostics, caches]
  end

  syntax[syntax:<br/>parser, Absyn, SCode]
  frontend[frontend]
  flat[(flat IR)]
  backend[backends:<br/>new, old, research]
  sim[(SimCode IR)]
  gen[code generation:<br/>lowering]
  out[outputs:<br/>Cranelift, LLVM, C, wasm]
  api[scripting API]

  syntax --> frontend
  frontend --> flat
  flat --> backend
  backend --> sim
  sim --> gen
  gen --> out
  api --> syntax
  api --> frontend
  api --> backend
  api --> gen
```

Rules for the target structure:

* An arrow is a crate dependency. There are no other dependencies between
  these blocks. All blocks depend on the foundation.
* The backend depends on the flat IR, not on the frontend. The code
  generators depend on the SimCode IR, not on the backend.
* More than one backend can be behind the backend interface. The old backend
  stays there until the new backend is done; a research project can add its
  own.
* An IR crate has data types and functions to read, print and check them. It
  has no algorithms of a stage.
* Each stage has one entry function that takes the compiler context and the
  input IR, and gives the output IR or diagnostics.
* Inside a stage, the steps that research replaces or adds (backend modules,
  matching, tearing, solvers, code generators) are behind
  [extension points](08-cross-cutting-concepts.md#extension-points).
* The scripting API is the only block that knows all stages. It holds the
  session state (loaded classes, settings) and creates the compiler context.
* There is one code generation: the shared lowering, with one small output
  per kind of code (see
  [Code Generation](04-solution-strategy.md#code-generation)). There are no
  Susan templates, and no C++ code generator for a C++ runtime.

With this structure, a developer can test a backend module with a flat model
from a file, without the frontend, and a code generator with a `SimCode`
from a file, without the backend. This needs a text or binary form of the IRs
([ADR-4](09-architecture-decisions.md#adr-4-interface-between-frontend-and-backend)).

## Simulation Runtimes

### C Runtime

The C runtime ([OMCompiler/SimulationRuntime/c](../../../OMCompiler/SimulationRuntime/c))
is the default runtime. Its main parts are in `simulation/` (the solver loop,
events, initialization, the ODE solvers, the linear and nonlinear system
solvers, result writers), `fmi/` (FMI export and import, one interface for
all models), `gc/` (the memory interface of the generated code), `util/`
(also the init file and the ABI headers), `math-support/`, `optimization/`,
`dataReconciliation/` and `linearization/`. The MetaModelica runtime
(`meta/`) and Boehm GC are removed.
See its [README](../../../OMCompiler/SimulationRuntime/c/README.md) and
[AGENTS.md](../../../OMCompiler/SimulationRuntime/c/AGENTS.md).

### Rust Runtime

The Rust runtime ([OMCompiler/SimulationRuntime/rust](../../../OMCompiler/SimulationRuntime/rust))
serves two targets with the same algorithms:

| Crate                                           | Responsibility                                                                                                 |
| ----------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `openmodelica_solvers`                          | ODE solvers, step size control, event location, interpolation, against the `Ode` trait (`no_std`)              |
| `openmodelica_nls`                              | Port of the C nonlinear solver ladder (Newton, homotopy, hybrd, KINSOL), against `NlsModel` and related traits |
| `openmodelica_sim_meta`                         | Simulation driver and the wire format between the `wasm-jit` generator and the in-wasm driver                  |
| `openmodelica_simulation_runtime`               | `libSimulationRuntimeRust` for `C+Rust` and `wasm-jit`: the runtime half of the C ABI of the generated code    |
| `openmodelica_init_file`                        | Reads `<model>_init.bin`                                                                                       |
| `openmodelica_simulation_runtime_fmu`           | The runtime in FMUs                                                                                            |
| `openmodelica_result_*`, `*_writer`, `*_reader` | Result files: write, read, compare, plot                                                                       |
| `daskr`, `minpack`                              | Rust ports of DASKR and MINPACK                                                                                |

### Experiments Outside This Repository

These repositories are experiments. Their purpose is to find the pattern for
migrating the runtime algorithms to Rust
([cross-cutting concepts](08-cross-cutting-concepts.md#migrating-a-runtime-algorithm)).
GBODE stays a separate repository, owned by HSBI. For the other algorithms,
the experiments do not decide where they live in the end
([ADR-10](09-architecture-decisions.md#adr-10-where-runtime-algorithms-live)).

| Repository                    | Contents                                                                                                                                                                                             |
| ----------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [OMNonlinearSolvers][oms-nls] | Nonlinear solvers as small crates (`openmodelica_newton`, `openmodelica_homotopy`, ...), a model trait (`openmodelica_nls_model`) and a generic C API (`openmodelica_homotopy_capi`)                 |
| [GBODE][gbode]                | The GBODE Runge-Kutta and multistep solver as a stand-alone library, owned by HSBI, with its own [arc42 description][gbode-arch]. Stays a separate repository; OpenModelica uses it as a dependency. |

### Runtime Target

A proposal for M5
([ADR-9](09-architecture-decisions.md#adr-9-runtime-migration-strategy)):

```mermaid
flowchart TB
  subgraph algos [Runtime algorithms, Rust]
    ode[ODE solvers: GBODE, ...]
    nls[Nonlinear solvers]
    ls[Linear solvers]
    res[Result files]
  end
  trait[[Model interface: Rust traits]]
  capi[[Generic C API per algorithm]]

  algos --> trait
  algos -.-> capi
  rsrt[Rust runtime:<br/>executables, wasm-jit, FMUs] --> trait
  chost[C hosts, if needed] -.-> capi
```

* Each algorithm is a crate with a Rust model interface (a trait). The
  algorithm crate does not know `DATA` or `threadData`.
* The Rust runtime, which is a translation of the C runtime, uses the new
  algorithm crates one by one, directly through the trait. A new algorithm
  replaces the translated one without a flag, when CI and OMLT on the pull
  request show that it works.
* A generic C API without OpenModelica types is added only where a C host
  needs the algorithm (dashed lines).
* In the end there is one runtime: the Rust runtime replaces the C and the
  C++ runtime. When it covers what the users of the C runtime need, it
  becomes the default. The C runtime gets no new algorithms.
* The C++ runtime has its own users (for example at ABB). The Rust runtime
  replaces it when it covers what these users need. Neither removal waits
  for a major release.
* FMUs use the same runtime, and the FMI export and import share as much
  code as possible with it. The generated code reaches the runtime through
  the model interface, not through the FMI functions: a `get` and `set` call
  per value costs too much in the inner loops.

[i18481]: https://github.com/OpenModelica/OpenModelica/issues/18481
[p18625]: https://github.com/OpenModelica/OpenModelica/pull/18625
[p18663]: https://github.com/OpenModelica/OpenModelica/pull/18663
[p18681]: https://github.com/OpenModelica/OpenModelica/pull/18681
[p18720]: https://github.com/OpenModelica/OpenModelica/pull/18720
[i18489]: https://github.com/OpenModelica/OpenModelica/issues/18489
[i18490]: https://github.com/OpenModelica/OpenModelica/issues/18490
[oms-nls]: https://github.com/OpenModelica/OMNonlinearSolvers
[gbode]: https://github.com/AMIT-HSBI/GBODE
[gbode-arch]: https://github.com/AMIT-HSBI/GBODE/blob/main/docs/architecture/README.md
