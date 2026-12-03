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
  compiler -- generated C --> crt
  compiler -- generated C --> rsrt
  compiler -- generated C++ --> cpprt
  compiler -- wasm-jit --> rsrt
```

| Building block | Responsibility                                                                                             | Source                                                                                                                                   |
| -------------- | ---------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `omc`          | Compiler and scripting environment                                                                         | [OMCompiler/Compiler](../../../OMCompiler/Compiler)                                                                                      |
| C runtime      | Runs the generated C code: solvers, events, initialization, FMI export, result files (`--simCodeTarget=C`) | [OMCompiler/SimulationRuntime/c](../../../OMCompiler/SimulationRuntime/c)                                                                |
| C++ runtime    | Runs the generated C++ code (`--simCodeTarget=Cpp`)                                                        | [OMCompiler/SimulationRuntime/cpp](../../../OMCompiler/SimulationRuntime/cpp)                                                            |
| Rust runtime   | Runs the generated C code (`C+Rust`) or a wasm module in `omc` (`wasm-jit`)                                | [OMCompiler/SimulationRuntime/rust](../../../OMCompiler/SimulationRuntime/rust)                                                          |
| Clients        | User interfaces and language bindings; they use the scripting API                                          | [OMEdit](../../../OMEdit), [OMShell](../../../OMShell), [OMNotebook](../../../OMNotebook), [OMPlot](../../../OMPlot), other repositories |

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
  simcode -- SimCode --> wasm[wasm-jit generator]
  tpl --> code[/C, C++, FMU, XML/]
  wasm --> wmod[/wasm module/]

  api[Scripting API] --> parser
  api --> nf
  api --> simcode
  nf -. BackendInterface .-> api
```

The dotted arrow is a call-back from the frontend into the scripting API (I8).

| Building block          | Responsibility                                                                                   | Crates (`openmodelica_` omitted)                                                           | Main modules                                                     | Level                    |
| ----------------------- | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------ | ---------------------------------------------------------------- | ------------------------ |
| Parser                  | Modelica text to the abstract syntax tree `Absyn`                                                | `ast`                                                                                      | `Absyn`, the hand-written parser                                 | L0                       |
| Loader, package manager | Find, load and install libraries                                                                 | `loader`, `package_manager`                                                                | `ClassLoader`, `PackageManagement`                               | L0                       |
| SCode                   | Simplified AST that the frontend reads                                                           | `frontend_types`, `frontend_dump`                                                          | `SCode`, `AbsynToSCode`                                          | L0                       |
| Frontend (NF)           | Lookup, instantiation, typing, constant evaluation, flattening, connections                      | `nf_frontend`                                                                              | `NFInst`, `NFLookup`, `NFTyping`, `NFFlatten`, ...               | L0                       |
| Instance API            | Class structure and annotations for OMEdit (`getModelInstance`)                                  | `nf_api`                                                                                   | `NFApi`, `NFInstanceAPI`                                         | L0                       |
| DAE toolbox             | The `DAE` representation and its utilities, used by the old backend, `SimCode` and the templates | `frontend_base`, `frontend_types`, what remains of `frontend`                              | `DAE`, `Expression`, `ComponentReference`, `Types`, `Ceval`, ... | L0                       |
| Old backend (OB)        | Symbolic transformation of the DAE: matching, index reduction, sorting, tearing, Jacobians       | `backend`, `backend_types`, `backend_util`, `backend_tools`                                | `BackendDAE*`, `Matching`, `Tearing`, ...                        | L0                       |
| New backend (NB)        | The same on array-preserving data structures (`--newBackend`)                                    | `nbackend`                                                                                 | `NBackendDAE`, `NB*`, `NSim*`                                    | L0                       |
| SimCode                 | The input of the code generators: variables, equation blocks, Jacobians, functions, settings     | `simcode_types`, `simcode_util`, `backend` (`SimCodeUtil`), `backend_main` (`SimCodeMain`) | `SimCode`, `SimCodeUtil`, `SimCodeMain`                          | L0                       |
| Code generators         | C, C++, FMU, XML and other code from `SimCode`                                                   | `codegen*`, `tpl`, `susan`                                                                 | `Template/*.tpl` (Susan writes Rust in `build.rs`)               | generated                |
| wasm-jit generator      | wasm module from `SimCode`, run in the `omc` process                                             | `codegen_wasm_jit`, `wasm_jit`                                                             |                                                                  | hand-written             |
| Scripting API           | The `OpenModelica.Scripting` functions, the interpreter for `.mos`, the interactive modes        | `backend_main`, `script_util`, `program_util`, `scripting_qt`                              | `CevalScript`, `CevalScriptBackend`, `Interactive`, `Main`       | L0                       |
| Foundation              | MetaModelica runtime types, flags, errors, system functions, lists, maps                         | `metamodelica`, `util`, `util_datatypes_basic`, `error`, `ast_collections`                 | `List`, `Array`, `Flags`, `Error`, `System`, ...                 | L0 (partly hand-written) |
| Launcher, library       | The `omc` executable and the shared library that OMEdit loads                                    | `openmodelica`, `libopenmodelica_compiler`                                                 |                                                                  | hand-written             |

The crates are in [OMCompiler/Compiler](../../../OMCompiler/Compiler), one
directory per crate. The module files keep the names of the MetaModelica
packages, so `NFInst.mo` became `NFInst.rs`; `git log <flip>^ -- <file>.mo`
shows the history before the flip. The crates follow the
`__OpenModelica_Interface` annotations of the MetaModelica packages, not the
building blocks. For example, `openmodelica_backend` contains the old backend
and `SimCodeUtil`, and `openmodelica_backend_main` contains the scripting API,
`SimCodeMain` and `Main`.

The column "Level" is the level of the crates on the
[path to idiomatic Rust](08-cross-cutting-concepts.md#levels). Update it when
a crate moves up.

## Interfaces Between the Compiler Parts

This is the part of the architecture that is missing today. The table lists
each interface, what crosses it, and what is wrong with it. The target column
is a proposal; the decisions are in the [ADRs](09-architecture-decisions.md).

| ID  | From → to                  | Today                                                                                                                                                                       | Problem                                                                                                                                                                                                                                                                    | Target                                                                                                                                                                             |
| --- | -------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| I1  | Parser → frontend          | `Absyn.Program`, then `SCode.Program` from `AbsynToSCode`                                                                                                                   | Clean. `Absyn` still has MetaModelica constructs (`uniontype`, `list<>`, ...) that the builtin declaration files use ([#18489][i18489]).                                                                                                                                   | Keep. A syntax crate with `Absyn` and `SCode` only.                                                                                                                                |
| I2  | Frontend entry             | `NFInst.instClassInProgram(classPath, program, annotationProgram, ...) → (FlatModel, FunctionTree, String)`                                                                 | Options come from global flags, messages go to a global buffer, the third output is a dump string.                                                                                                                                                                         | `instantiate(&Context, &Program, &Path) → Result<FlatModel, Diagnostics>`                                                                                                          |
| I3  | Frontend → old backend     | `NFConvertDAE.convert` turns the `FlatModel` into `DAE.DAElist`                                                                                                             | A second representation of the same model. It keeps the DAE toolbox alive.                                                                                                                                                                                                 | Inside the old backend, behind the backend interface (M3). Removed with the old backend.                                                                                           |
| I4  | Frontend → new backend     | `NBackendDAE.lower(FlatModel, FunctionTree, ...)`                                                                                                                           | The flat model is not a closed IR. The new backend imports 44 of the 92 NF packages. A `ComponentRef` points to an `InstNode` of the instance tree. `NFVariable` has a `backendinfo` field of the package `NFBackendExtension`, which is backend data inside the frontend. | A flat-model IR crate that both depend on; the backend does not depend on the frontend crate ([ADR-4](09-architecture-decisions.md#adr-4-interface-between-frontend-and-backend)). |
| I5  | Backend → code generators  | The old `SimCode` record (`simcode_types`), with DAE expressions and `BackendDAE` types. The new backend builds `NSimCode` and converts it with `NSimCode.SimCode.convert`. | Two `SimCode`s and a conversion. The code generators depend on the DAE toolbox (`frontend_base`). The templates read any field of `SimCode`, so a change of `SimCode` can break a generator that nobody tests.                                                             | One `SimCode` on the new types, in its own crate ([ADR-5](09-architecture-decisions.md#adr-5-interface-between-backend-and-code-generators)).                                      |
| I6  | Generated code → runtime   | C ABI: `openmodelica_func.h`, `simulation_data.h` (`DATA`, `MODEL_DATA`, callbacks). For `wasm-jit`: the `openmodelica_sim_meta` wire format.                               | Documented only by the headers and the templates. The Rust runtime implements the same ABI for `C+Rust`.                                                                                                                                                                   | A documented, versioned ABI ([ADR-9](09-architecture-decisions.md#adr-9-runtime-migration-strategy)).                                                                              |
| I7  | Scripting API → stages     | `CevalScriptBackend` calls the parser, the frontend, `SimCodeMain` and many utilities directly                                                                              | It passes `FCore.Cache` and `FGraph.Graph`, left over from the old frontend, through hundreds of signatures that do not need them.                                                                                                                                         | The scripting API calls each stage through its entry function (I2, I4, I5).                                                                                                        |
| I8  | Frontend → scripting API   | `BackendInterface.evalScriptingFunction` and `lookupScriptVariable`: the frontend calls back into the scripting API                                                         | A dependency in the wrong direction, solved today with a function pointer in a global root.                                                                                                                                                                                | A trait object in the compiler context.                                                                                                                                            |
| I9  | Scripting API declarations | `OpenModelica.Scripting` in `ModelicaBuiltin.mo` and in `NFModelicaBuiltin.mo`                                                                                              | Two copies to keep in sync. The Qt binding for OMEdit is generated from them.                                                                                                                                                                                              | One declaration; `scripting_api_gen` writes the Rust API and the Qt binding ([#18481][i18481]).                                                                                    |
| I10 | Cross-cutting              | `Flags`, the `Global` roots (`thread_local` in `Globals.rs`), `ErrorExt`, `SymbolTable`                                                                                     | Every stage reads and writes global state. Not visible in any signature.                                                                                                                                                                                                   | A compiler context ([ADR-2](09-architecture-decisions.md#adr-2-compiler-context-instead-of-global-state)).                                                                         |

## Level 2: omc Target

A proposal for the structure after M3. The names are placeholders until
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
  gen[code generation]
  api[scripting API]

  syntax --> frontend
  frontend --> flat
  flat --> backend
  backend --> sim
  sim --> gen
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

With this structure, a developer can test a backend module with a flat model
from a file, without the frontend, and a code generator with a `SimCode`
from a file, without the backend. This needs a text or binary form of the IRs
([ADR-4](09-architecture-decisions.md#adr-4-interface-between-frontend-and-backend)).

## Simulation Runtimes

### C Runtime

The C runtime ([OMCompiler/SimulationRuntime/c](../../../OMCompiler/SimulationRuntime/c))
is the default runtime. Its main parts are in `simulation/` (the solver loop,
events, initialization, the ODE solvers, the linear and nonlinear system
solvers, result writers), `fmi/` (FMI export and import), `meta/` (the
MetaModelica runtime that the generated function code uses), `gc/`, `util/`,
`math-support/`, `optimization/`, `dataReconciliation/` and `linearization/`.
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
| `openmodelica_simulation_runtime`               | `libSimulationRuntimeRust` for `C+Rust`: the runtime half of the C ABI of the generated C code                 |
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
  rsrt[Rust runtime] --> trait
  wasmjit[wasm-jit] --> trait
  fmu[FMUs] --> trait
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
* When the Rust runtime covers what the users of the C runtime need, it
  becomes the default. The C runtime gets no new algorithms.
* The C++ runtime has its own users (for example at ABB). The Rust runtime
  replaces it only when it covers what these users need.
* Removing the C or the C++ runtime is a breaking change for a major release
  (3.0).

[i18481]: https://github.com/OpenModelica/OpenModelica/issues/18481
[i18489]: https://github.com/OpenModelica/OpenModelica/issues/18489
[i18490]: https://github.com/OpenModelica/OpenModelica/issues/18490
[oms-nls]: https://github.com/OpenModelica/OMNonlinearSolvers
[gbode]: https://github.com/AMIT-HSBI/GBODE
[gbode-arch]: https://github.com/AMIT-HSBI/GBODE/blob/main/docs/architecture/README.md
