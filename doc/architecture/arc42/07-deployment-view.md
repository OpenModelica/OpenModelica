# Deployment View

## Native Installation

```mermaid
flowchart TB
  subgraph machine [User machine: Linux, macOS or Windows]
    subgraph install [Installation]
      omc[bin/omc<br/>launcher]
      libomc[libOpenModelicaCompiler<br/>compiler library]
      clients[OMEdit, OMShell,<br/>OMNotebook, OMPlot]
      rtlibs[lib/.../omc<br/>runtime libraries]
      headers[include/omc<br/>runtime headers]
      share[share/omc<br/>runtime sources, scripts]
    end
    libs[(~/.openmodelica/libraries)]
    work[(Working directory:<br/>generated code, executable,<br/>results, FMUs)]
    cc[C compiler]
  end

  omc --> libomc
  clients --> libomc
  libomc --> libs
  libomc --> work
  cc --> headers
  cc --> rtlibs
  cc --> work
```

| Element                     | Contents                                                                                                                                                                                                      |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bin/omc`                   | A thin launcher. In the Rust build, the compiler is in `libOpenModelicaCompiler`, which OMEdit also loads.                                                                                                    |
| `lib/<triple>/omc`          | Static and shared libraries of the simulation runtimes and their third-party libraries, for the host triple. The nightly builds also have the FMU libraries of the other nightly platforms ([#18842][p18842]) |
| `include/omc`               | Headers for the generated code: C and C++ runtime, FMI, SUNDIALS, and others                                                                                                                                  |
| `share/omc`                 | Runtime sources for source-code FMUs, scripts                                                                                                                                                                 |
| `~/.openmodelica/libraries` | Modelica libraries installed by the package manager                                                                                                                                                           |
| Working directory           | Generated code, the simulation executable and its result files                                                                                                                                                |

`omc` finds its libraries and runtime relative to its own location, so an
installation can be moved as a whole.

`omc` is built with MSVC on Windows
([migration plan, D11](https://github.com/sjoelund/OpenModelica/blob/4581d872919e14a6a9388557018aa0d05b4638cf/OMCompiler/Compiler/OpenModelica.rs/doc/rust-migration-plan.md#4-decisions-to-make-before-the-branch)).
The default C compiler for the generated code is Clang, or `cl` for
`--target=msvc`; on Linux and macOS it is the system compiler. `wasm-jit`
needs no C compiler. `cranelift` and `llvm` need one only for the code of
`Include` annotations; `llvm` uses the shared `libLLVM` and `lld` that are
installed next to `libOpenModelicaCompiler`.

The Windows installer cannot include MSVC (license). Target: the default
target needs no C compiler (probably `cranelift`,
[ADR-11](09-architecture-decisions.md#adr-11-replacing-susan)), and a C
toolchain is an optional install that OMEdit can use when the user has it.

## Cross-compilation

Today, an installation has the runtime libraries of its own triple. An FMU
for another platform is built in a Docker image (the `platforms` argument of
`buildModelFMU`, for example with `ghcr.io/openmodelica/crossbuild`), or it
carries its source code and the importer builds it.

Target: multiarch. One installation makes executables and FMUs for all
supported triples (Linux, macOS and Windows on x86_64 and arm64):

* `cranelift` and `llvm` compile the model for any target in `omc`, and
  `lld` links it. No C compiler of the target is needed.
* `lib/<triple>/omc` has the prebuilt runtime libraries of each target
  triple, as the nightly builds already have for FMUs.
* Users cross-compile FMUs without Docker and without source-code FMUs, also
  for Windows from Linux or WSL and the reverse.
* The code of `Include` annotations and external libraries is the hard part:
  it needs a C compiler for the target, or prebuilt libraries per triple.

## Web

The web bundle (`-DOM_OMC_WASM=ON`) contains `omc` compiled to wasm32, the
simulation runtime for `wasm-jit`, and the web pages (playground, FMI
simulator, OMPlot page). It runs in the browser without a server-side
compiler. Libraries are installed from the package index into the storage of
the browser. It is published at <https://playground.openmodelica.org>.
See the README of the web bundle.

## FMUs

An exported FMU runs in other tools, without OpenModelica. It contains the
model code and the parts of the runtime that it needs, as binaries for one or
more platforms, as sources, or both. A `wasm` FMU can also carry native
binaries.

## Build and CI

| Build           | Result                                                                                                                                         |
| --------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| CMake and cargo | CMake builds 3rdParty, the C/C++ runtimes and the clients, and calls cargo for the Rust `omc`. There is no bootstrapping and no transpilation. |
| Jenkins         | Testsuite for `C`, `C+Rust` and `wasm-jit`; Windows and macOS with labels                                                                      |
| Native builds   | Linux, macOS, and Windows with Visual Studio and MSVC. Target: also Windows on arm64 (GitHub has runners for it)                               |
| Cross builds    | Windows (MSVC, with `cargo-xwin`) and macOS (with `cargo-zigbuild`) from Linux                                                                 |

Target ([ADR-12](09-architecture-decisions.md#adr-12-build-with-cargo)): `omc` is a normal Rust
workspace. `cargo build` and `cargo test` work on a clean checkout, without
CMake, and give an `omc` that can at least translate models and simulate them
with `wasm-jit`. CMake, if it stays, is only for what is not Rust (for
example the Qt clients).

See [README.cmake.md](../../../README.cmake.md) and the README in
[OMCompiler/Compiler](../../../OMCompiler/Compiler).

[p18842]: https://github.com/OpenModelica/OpenModelica/pull/18842
