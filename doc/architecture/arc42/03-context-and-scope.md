# Context and Scope

The system in this description is `omc` and the simulation runtimes. Everything
else is a neighbour.

## Business Context

```mermaid
flowchart LR
  modeller([Modeller])
  scripter([Script user])
  integrator([Tool integrator])

  subgraph clients [Clients]
    omedit[OMEdit]
    omshell[OMShell / OMNotebook]
    ompython[OMPython / OMJulia / OMMatlab]
    web[Web playground]
  end

  subgraph system [OpenModelica compiler and runtimes]
    omc[omc]
    rt[Simulation runtimes]
  end

  libs[(Modelica libraries)]
  index[(Package index)]
  cc[C/C++ compiler]
  fmitools[Other FMI tools]
  omsim[OMSimulator]
  julia[OMBackend.jl]

  modeller --> omedit
  scripter --> omshell
  scripter --> ompython
  modeller --> web
  omedit --> omc
  omshell --> omc
  ompython --> omc
  web --> omc
  omc --> libs
  omc --> index
  omc --> cc
  cc --> rt
  omc -- FMU --> fmitools
  fmitools -- FMU --> omc
  omc -- FMU --> omsim
  omc -- flat model --> julia
  integrator --> fmitools
```

| Neighbour                                    | Input to `omc`                                         | Output from `omc`                                                    |
| -------------------------------------------- | ------------------------------------------------------ | -------------------------------------------------------------------- |
| Modeller (OMEdit)                            | Model edits, simulation settings                       | Class structure, annotations, graphics, messages, simulation results |
| Script user (`.mos`, OMShell, OMPython, ...) | Scripting API calls                                    | Values, messages, files                                              |
| Modelica libraries                           | Modelica source files (MSL, Buildings, user libraries) | (saved models)                                                       |
| Package index                                | Library versions and their dependencies                | -                                                                    |
| C/C++ compiler                               | -                                                      | Generated C/C++ code, build files                                    |
| Other FMI tools, OMSimulator                 | FMUs to import                                         | FMUs                                                                 |
| Dynawo (RTE)                                 | -                                                      | Generated C code of OpenModelica 1.x, which Dynawo uses directly     |
| OMBackend.jl (through OMCompiler.jl)         | -                                                      | The flat model, which a backend in Julia translates and simulates    |
| Web browser                                  | Models and scripts in the playground                   | Results, plots, wasm FMUs                                            |

## Technical Context

| Channel                                    | Used by                             | Format                                                                                                         |
| ------------------------------------------ | ----------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| Command line `omc file.mos`, `omc file.mo` | Script users, testsuite, CI         | `.mos` scripts, Modelica; text output                                                                          |
| `libOpenModelicaCompiler` (shared library) | OMEdit, OMShell, OMNotebook, OMPlot | C ABI; the Qt binding `OpenModelicaScriptingAPIQt` is generated from the scripting API declarations            |
| ZeroMQ (`--interactive=zmq`)               | OMPython, OMJulia, OMMatlab         | Scripting API expressions as strings; results as Modelica values                                               |
| TCP (`--interactive=tcp`)                  | Clients that connect over TCP       | As ZeroMQ                                                                                                      |
| `libOMCDLL` (crate `omc_capi`)             | C programs that embed `omc`         | C API (`OMC.h`)                                                                                                |
| WebAssembly                                | Browser (playground)                | `omc` compiled to wasm32; simulation with `wasm-jit` in the same process                                       |
| File system                                | All                                 | Libraries in `$HOME/.openmodelica/libraries`, generated code, executables, results (`.mat`, `.csv`, ...), FMUs |
| HTTP                                       | Package manager                     | Package index and library archives                                                                             |
| Generated code and runtime                 | Simulation executable, FMU          | C ABI between the generated code and the runtime (`openmodelica_func.h`, `simulation_data.h`)                  |
| Init file `<model>_init.bin`               | Runtimes, FMUs                      | Binary model data from `omc` (sizes, variables, sparsity patterns, systems), see `util/omc_init_bin.h`         |

The scripting API is the main interface for all clients. It is declared in the
package `OpenModelica.Scripting` in
the builtin declaration file `NFModelicaBuiltin.mo`,
and implemented in
`CevalScriptBackend` (crate `openmodelica_backend_main`).
2.0.0 restructures it, with JSON output where it helps
([discussion #18453](https://github.com/OpenModelica/OpenModelica/discussions/18453),
[#15219](https://github.com/OpenModelica/OpenModelica/issues/15219)). Target:
structured results and errors for each call, see
[Scripting API Results](08-cross-cutting-concepts.md#scripting-api-results).
