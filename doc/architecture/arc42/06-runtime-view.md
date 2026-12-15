# Runtime View

## Simulate a Model (Today)

A script or a client calls `simulate(M)`. The function names are from
`OMCompiler/Compiler`.

```mermaid
sequenceDiagram
  participant C as Client or .mos script
  participant API as Scripting API<br/>(CevalScriptBackend)
  participant NF as New frontend<br/>(NFInst)
  participant SM as SimCodeMain
  participant BE as Backend<br/>(OB or NB)
  participant TPL as Code generator<br/>(Susan templates)
  participant CC as C compiler
  participant EXE as Simulation executable<br/>(C runtime)

  C->>API: simulate(M, stopTime = 1)
  API->>API: buildModel
  API->>SM: translateModel
  SM->>NF: instClassInProgram (via runFrontEndNF)
  NF-->>SM: FlatModel, FunctionTree
  alt --newBackend
    SM->>BE: NBackendDAE.lower(FlatModel), NB modules
    BE-->>SM: NSimCode, converted to SimCode
  else old backend
    SM->>SM: NFConvertDAE.convert → DAE
    SM->>BE: BackendDAECreate.lower(DAE), OB modules
    BE-->>SM: BackendDAE, then SimCodeUtil → SimCode
  end
  SM->>TPL: callTargetTemplates(SimCode)
  TPL-->>SM: C files, makefile
  API->>CC: compileModel (make)
  CC-->>API: executable
  API->>EXE: run with the simulation flags
  EXE-->>API: result file (.mat)
  API-->>C: SimulationResult record
```

Points to note:

* `SimCodeMain` decides between the two backends with the global flag
  `Flags.NEW_BACKEND`. Both paths end in the old `SimCode`.
* Messages from all stages go to the global error buffer. The client reads
  them with `getErrorString()`.
* With `--simCodeTarget=C+Rust` the same C code is linked with
  `libSimulationRuntimeRust` instead of the C runtime.
* With `--simCodeTarget=cranelift` or `llvm`, the shared lowering
  (`openmodelica_codegen_wasm_jit`) writes object files, no template runs,
  and `omc` links the objects with `lld`, without `make` and a C compiler. With `C.new` it writes C files from the same lowering, which the
  C compiler builds. All three use the C runtime.

## Simulate with wasm-jit

With `--simCodeTarget=wasm-jit`, the shared lowering
(`openmodelica_codegen_wasm_jit`) writes the model as a wasm module instead
of C code. It uses the C data types, as `cranelift` does. The runtime is one
precompiled wasm module: the C runtime files, the Rust runtime, the solvers
and libc, compiled to wasm32. `omc` links the two and runs them in its own
process with wasmtime (wasmer in the browser). No C compiler is needed, so
this path also works in the browser.

## Edit a Model in OMEdit

1. OMEdit loads `libOpenModelicaCompiler` and calls scripting API functions
   through the generated Qt binding.
2. For each class that OMEdit shows, it calls `getModelInstance`
   (`NFApi` in `openmodelica_nf_api`).
   `NFInstanceAPI` instantiates and types the class from the program in the
   global `SymbolTable`, and returns the result as JSON.
3. An edit (add a component, change a parameter) is a scripting API call that
   changes the `Absyn` of the loaded program. OMEdit then asks for the
   instance again.

The response time of step 2 for classes in large libraries is a 2.0.0 topic
([#10436](https://github.com/OpenModelica/OpenModelica/issues/10436),
[#18446](https://github.com/OpenModelica/OpenModelica/issues/18446)).

## Export an FMU

`buildModelFMU(M, version = "2.0")` follows the path of `simulate` up to
`SimCode`. Then the FMU templates (`CodegenFMU*.tpl`) write the model
description and the C sources, the C compiler builds the binaries, and the
result is packed into the FMU archive. The FMI interface of the C runtime is
the same for all models; the generated `<model>_FMU.c` only gives it the
tables of the model, and `resources/` has a part of `<model>_init.bin`. The FMU contains the parts of the C
runtime that it needs, as sources, as binaries, or both.

## Target: Translate a Model

After M2, the same scenario with explicit interfaces:

```mermaid
sequenceDiagram
  participant API as Scripting API
  participant FE as frontend
  participant BE as backend
  participant GEN as code generator

  API->>API: create Context (options, diagnostics, caches)
  API->>FE: instantiate(&ctx, &program, path)
  FE-->>API: FlatModel or Diagnostics
  API->>BE: lower(&ctx, FlatModel)
  BE-->>API: SimCode or Diagnostics
  API->>GEN: generate(&ctx, &SimCode, target)
  GEN-->>API: files
```

Each arrow carries an IR. Each stage can be called from a test with an IR from
a file.
