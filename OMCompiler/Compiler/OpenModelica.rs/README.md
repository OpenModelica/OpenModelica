# OpenModelica Rust Target

New to this code base, or to Rust? Start with [ONBOARDING.md](ONBOARDING.md):
VS Code and rust-analyzer setup, where the MetaModelica modules ended up, and
how mmtorust translates them. The rules for writing Rust here are in
[Formatting and style](#formatting-and-style).

Builds are done using cmake. It first compiles an executable that creates the
Qt API bindings.

Once that is done, mmtorust converts all the MetaModelica code into
Rust and starts compiling that.

Once compiled, it works just like the regular OMC (MMC), albeit a bit slower
(especially for array-heavy parts of the Backend).
The target uses 32-bit integers rather than 63-bit in MMC.
99.9% of the testsuite passes if ignoring the manual list of testcases failing
because of the 32-bit integer issue and some differences in columns for error-
messages.

There is also `--simCodeTarget=wasm-jit` which can be used with `simulate()`
to skip code generation and create a WASM-file that is loaded into memory to
run the simulation.
It runs on the C simulation runtime, compiled to one WASM module
(`openmodelica_c_runtime_wasm`). An FMU for the platform `wasm` has the FMI build
of that runtime (`openmodelica_fmu_runtime_wasm`).
The web target only supports the `wasm-jit` target (and does not compile the other
code generators into the image).

Performance when running the testsuite is within 90% of MMC for the release build.
Rust debug builds are very slow - only use them if you think compiling the
release takes too long (we could perhaps introduce a profile with -O1 as a middle
ground).

## Two cargo workspaces

This directory is the compiler workspace: mmtorust generates most of its `.rs`,
so a clean checkout cannot load it until the CMake build has run.

The simulation runtime crates live in `OMCompiler/SimulationRuntime/rust`, beside
the C runtime they stand in for, but are members of *this* workspace -- an omc
build compiles each of them exactly once, since omc has the same integrators for
the FMUs that it runs, and the same result readers and writers.

That directory is also the root of a second workspace, which reaches the same
crates as ordinary path dependencies rather than members. Cargo resolves those
without loading their own workspace root, so nothing there is generated and

```bash
cd ../../SimulationRuntime/rust
cargo check                                                # the whole runtime
cargo build --release -p openmodelica_simulation_runtime   # libSimulationRuntimeRust
```

work on a pristine checkout, with no transpile and no CMake. Its `exclude` list
is what keeps cargo from claiming those crates as its own members.

CMake mirrors both trees into one per-build working copy reproducing the
`OMCompiler/` shape, since the crates are addressed by relative path; see
`.cmake/rust_omc.cmake`.

## Setup

```bash
apt install rustup binaryen
# binaryen 120+ (else -DWASM_OPT_EXECUTABLE=<newer wasm-opt>)
# We use this toolchain in Jenkins
rustup toolchain install nightly-2026-05-31 \
  --profile minimal \
  --component rustc-codegen-cranelift-preview \
  --component clippy \
  --component rustfmt \
  --component rust-analyzer \
  --target wasm32-unknown-unknown
# For the web targets. wasm-bindgen is not installed: the build compiles
# `openmodelica_wasm_bindgen` from the pinned wasm-bindgen-cli-support, so cargo
# keeps its schema version equal to the one the bindgen'd crates depend on.
rustup target add wasm32-unknown-unknown
# The web wasm-jit ModelicaExternalC side module (modelicaexternalc.wasm) is compiled
# from C with clang targeting wasm32-wasi (real WASI file I/O via path_open, unlike
# Emscripten). Needs wasi-libc, lld (wasm-ld), and the wasm32 compiler-rt builtins.
# Install BOTH clang-rt packages: the versioned one ships the archive, the unversioned
# one adds the path the clang driver looks in.
apt install clang lld wasi-libc libclang-rt-21-dev-wasm32 libclang-rt-dev-wasm32
# Arch Linux:
pacman -S clang lld wasi-libc wasi-compiler-rt
# Without these builtins, configure with -DRUST_OMC_DOWNLOAD_WASI_BUILTINS=ON to
# link those of wasi-sdk.
# Overridable: OMC_WASI_CLANG (default `clang`), OMC_WASI_SYSROOT (default `/usr`).
# For the pre-commit hook that formats Rust and TOML files (see below).
cargo install taplo-cli --locked
```

## Formatting and style

### Formatting is automatic

Rust files are formatted with **rustfmt** and TOML files with **taplo**. Nobody
formats by hand, and nobody discusses layout in a review. The Rust project
explains why this is worth it:

- The Rust Book,
  [Appendix D: Automatic Formatting with `rustfmt`](https://doc.rust-lang.org/book/appendix-04-useful-development-tools.html#automatic-formatting-with-rustfmt):
  "Many collaborative projects use `rustfmt` to prevent arguments about which
  style to use when writing Rust."
- The Rust Style Guide,
  [Motivation - why use a formatting tool?](https://doc.rust-lang.org/style-guide/#motivation---why-use-a-formatting-tool):
  one common layout makes unfamiliar code easier to read, and nobody has to
  invent or debate style rules.

The rules:

- Rust uses the [default Rust style](https://doc.rust-lang.org/style-guide/)
  with one change, a line width of 120 ([`rustfmt.toml`](rustfmt.toml)).
- TOML uses the taplo defaults with the same width and without key reordering
  ([`.taplo.toml`](../../../.taplo.toml)).
- The rules apply to every Rust and TOML file of both cargo workspaces, and
  all of them are formatted.

How they are applied:

- **Pre-commit hook.** Install `common/pre-commit.sh` as described in
  [CONTRIBUTING.md](../../../CONTRIBUTING.md#git-hooks). It formats the Rust and
  TOML files of every commit, so there is nothing to remember. It never blocks a
  commit: if rustfmt or taplo is missing it prints a warning instead.
- **CI.** `.github/workflows/rust-format.yml` checks the Rust and TOML files a
  pull request adds or changes, and nothing else.
- **By hand.** [`./format.sh FILE...`](format.sh) formats the given files, and
  `./format.sh --check FILE...` only reports. It works on a clean checkout.
  `cargo fmt` only works in the build copy, because it needs a loadable
  workspace.
- **Editor.** Format-on-save with rust-analyzer and a taplo extension (VS Code:
  "Even Better TOML") uses the same two configuration files.

### Generated code

- Never edit generated files. Your change is lost on the next build, and the
  files are not in git anyway.
- mmtorust formats the code it generates with the same
  `rustfmt.toml`, so it looks the same as hand-written code.
  `MMTORUST_RUSTFMT=off` gives the raw generator output.
- Generated code keeps MetaModelica naming (`camelCase` functions, `UPPER`
  record names) and allows the matching lints (`non_snake_case`, ...). Do not
  "fix" the names.

### Hand-written code

- **Naming.** Code that replaces a MetaModelica item keeps its MetaModelica
  name and signature, because generated callers use `Package::item`. Everything
  else uses normal Rust naming: `snake_case` for functions, variables and
  modules, `CamelCase` for types, `SCREAMING_SNAKE_CASE` for constants.
- **Signatures must match the `.mo` declaration**, including whether the
  function can fail. A replacement that returns `T` where the `.mo` version can
  fail (or the reverse) does not compile against the generated callers.
- **Errors.** Report failure that MetaModelica code can observe as
  `metamodelica::Result<T>` (`Err(&'static str)`) and pass errors on with `?`.
  Use `panic!`, `unwrap()` and `expect()` only for broken invariants, never for
  user input or I/O. Report messages for the user through `Error`/`ErrorExt`,
  the same as in MetaModelica.
- **Integers.** `Integer` is `i32`, and overflow wraps (the dev profile sets
  `overflow-checks = false` to match the C runtime and release builds). Use
  `wrapping_*` explicitly where you depend on wrapping.
- **Cloning.** MetaModelica values are reference-counted (`Arc`, `ArcStr`,
  `List`), so `.clone()` copies a pointer, not the data. Cloning is the normal
  way to deal with ownership errors here. Avoid real deep copies (`Vec` of
  large data) in hot paths.
- **Comments.** Explain why, not what. Give public items a `///` doc comment.
  When porting C code, name the original file
  (`// mirrors OMCompiler/Compiler/runtime/printimpl.c`), as the existing files
  do.
- **`unsafe`** only for FFI and with a `// SAFETY:` comment that explains why
  it is sound.
- **Dependencies.** Add new crates to `[workspace.dependencies]` in
  [`Cargo.toml`](Cargo.toml) with a comment saying what they are for, and refer
  to them with `foo.workspace = true` in the crate. `check-unused-deps.py` finds
  dependencies that are no longer used.
- **Tests.** Unit tests live in `src/unittests/` of the crate (for example
  `openmodelica_frontend_dump/src/unittests/`). Run them with
  `cargo test -p <crate>` in the build copy. The testsuite runs through ctest.

## For development (debug builds compile faster but are much slower)

```bash
cd ../../..
cmake -S . -B build-cmake-rust -DRUST_OMC_PROFILE=debug
cmake --build build-cmake-rust --target install -j16
cmake --build build-cmake-rust --target ctestsuite-depends -j16
cd build && ctest --output-on-failure --output-junit junit.xml # Note that tests take a while to compile - they use a different profile than the builds
```

## CI native build (release, no incremental for CI since it does not need the cache)

```bash
cd ../../..
cmake -S . -B build -DRUST_OMC_CI=ON
cmake --build build --target install -j16
```

The native cargo builds link with `mold` by default when it is found on `PATH`
(`RUST_OMC_MOLD=ON`); pass `-DRUST_OMC_MOLD=OFF` to fall back to the toolchain's
default linker. mold must be reasonably recent — versions before 1.7 (e.g.
Ubuntu 22.04's 1.0.3) lack `--export-dynamic-symbol`, which the omc launcher
needs; the Jenkins image installs a pinned current mold for this.

Add `-DRUST_OMC_THREADS=N` to parallelise the rustc front-end (`-Zthreads=N`,
nightly only) — useful for the few huge generated crates that bottleneck the
otherwise-parallel `cargo` build.

Add `-DRUST_OMC_FAST_RELEASE=ON` for development: the release profile is then
built without LTO, with 16 codegen units and `opt-level` 1, which is about
twice as fast. This applies to the build tools and to the omc artifacts of
`RUST_OMC_PROFILE=release`. The programs run slower; do not use it for packages.

## Cross-compiling to Windows (x86_64-pc-windows-msvc)

[OMCompiler/README.Windows.md](../../README.Windows.md) tells how to set up and
run this build, in WSL or on any Linux. This section tells how it works. It
needs two settings:

- `-DRUST_OMC_TARGET=x86_64-pc-windows-msvc` cross-compiles the omc
  *artifacts* (the cdylib `OpenModelicaCompiler.dll` and the launcher
  `omc.exe`) with [`cargo-xwin`](https://github.com/rust-cross/cargo-xwin):
  clang-cl and lld-link against a cached MSVC CRT/SDK. The build *tools*
  (mmtorust, scripting_api_gen) always run on and target the host. A
  cross build requires the release profile (the dev profile's cranelift backend
  cannot target MSVC).
- `-DCMAKE_TOOLCHAIN_FILE=OMCompiler/Compiler/OpenModelica.rs/.cmake/xwin-toolchain.cmake`
  does the same for the C/C++ half of the tree (3rdParty, the simulation
  runtimes, the GUI clients) with the same CRT/SDK, so the ABIs match. Without
  it, the C/C++ half is built for the host. It finds the sysroot in
  `$XWIN_CACHE_DIR`, `$CARGO_HOME/xwin` or `~/.cache/cargo-xwin/xwin`, so run
  `cargo xwin cache xwin` once before the first configure. xwin ships no debug
  CRT, so everything links the release CRT (`/MD`).

Both need `clang-cl`, `lld-link`, `llvm-lib` (cc-rs calls the archiver by this
name) and `llvm-rc` on `PATH` under these names. Where only the versioned names
are installed, link them, e.g.:

```bash
ln -s "$(command -v llvm-lib-21)" ~/.local/bin/llvm-lib
ln -s "$(command -v llvm-rc-21)" ~/.local/bin/llvm-rc
ln -s "$(rustc --print sysroot)/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld" \
      ~/.local/bin/lld-link                      # rust's bundled lld speaks lld-link
```

The native libraries are handled per target, so no MSVC-ABI build of a system
library is needed:

- In the crates: LAPACK is `openmodelica_lapack` on every target; libcurl is
  built from source (`static-curl`, with schannel for TLS); libzmq is built
  from source by the `zmq` crate. libffi (for compile-time
  `external "C"` evaluation) *is* built: a workspace `[patch.crates-io]`
  pointing libffi-sys at the `cargo-xwin-assembler` branch of
  `github.com/sjoelund/libffi-rs` makes it assemble libffi's GNU-syntax
  `win64.S` trampoline with clang-cl's integrated assembler instead of the MASM
  `win64_intel.S` (which needs ml64, unavailable here) — see that crate's
  `build/msvc.rs`.
- For the C/C++ half: `.cmake/windows-deps.cmake`, which the top-level
  `CMakeLists.txt` includes when cross-compiling to Windows (toggle with
  `OM_WINDOWS_FETCH_DEPS`), fetches the prebuilt MSVC release of OpenBLAS at
  configure time.
- Fortran is off (`-DOM_OMC_ENABLE_FORTRAN=OFF`, and with it
  `OM_OMC_ENABLE_MOO` and `OM_OMC_ENABLE_OPTIMIZATION`): flang can compile
  Fortran to windows-msvc objects but cannot yet link them (no
  flang_rt/clang_rt.builtins for that target).

Everything any of this downloads goes into one directory, `OM_DOWNLOADS_DIR`
(default `<build>/downloads`, shared with the wasm toolchain pieces
`rust_omc.cmake` fetches). Point it outside the build tree to survive a wiped
build directory, or at an in-source directory to bundle it into an offline source
tarball. Only the downloads live there; everything unpacked or built from them
stays under the build directory.

The GUI clients take the Windows Qt kit (`msvc2022_64`) in `CMAKE_PREFIX_PATH`
and the host kit of the same version in `QT_HOST_PATH`. windeployqt is a Windows
program, so `.cmake/windows-qt-deploy.cmake` copies the DLLs that `OMEdit.exe`
and `QtWebEngineProcess.exe` import, found with objdump, into the installation
instead. The nightly builds the GUI clients in a second build directory, linked
against the cdylib of the first (`RUST_OMC_PREBUILT_CDYLIB`, see
`buildRustTargetGUI()` in `.CI/common.groovy`), so that cargo does not build the
compiler twice.

The nightly Windows distribution (zips, installer and MSI) is built this way
(`.CI/Jenkinsfile.rust-nightly`). The `cross-build-omc-msvc` stage of the pull
request builds does the same and runs the Windows smoke tests against the result
under wine (`testsuite/runWindowsTests.sh --wine`).

`-DRUST_OMC_ENGINE_WASMER=ON` runs the wasm-jit simulations on wasmer instead of
wasmtime — the *web* target's host code (`sim_runtime_wasmer.rs`, external "C"
through the ModelicaExternalC side module rather than a dynamic library), which
is otherwise only reachable from a browser.

## Cross-compiling to macOS (`*-apple-darwin`)

`RUST_OMC_TARGET` takes an Apple triple as well; there it drives
[`cargo-zigbuild`](https://github.com/rust-cross/cargo-zigbuild) instead of
cargo-xwin, with the macOS SDK as the sysroot (zig ships no Apple frameworks).
`.cmake/darwin-toolchain.cmake` does the same for the C/C++ half with `zig cc`,
so both halves agree on one SDK — see the `DARWIN_SDK` / `DARWIN_ARCH` options
there.

```bash
# One-time setup, in addition to the SDK
rustup target add --toolchain nightly-2026-05-31 aarch64-apple-darwin x86_64-apple-darwin
cargo install cargo-zigbuild && pip install ziglang

cd ../../..
cmake -S . -B build-mac \
  -DCMAKE_TOOLCHAIN_FILE=OMCompiler/Compiler/OpenModelica.rs/.cmake/darwin-toolchain.cmake \
  -DDARWIN_SDK=/path/to/MacOSX26.5.sdk -DDARWIN_ARCH=arm64 \
  -DCMAKE_BUILD_TYPE=Release -DRUST_OMC_CI=ON \
  -DRUST_OMC_TARGET=aarch64-apple-darwin -DOM_ENABLE_GUI_CLIENTS=OFF \
  -DOM_OMC_ENABLE_FORTRAN=OFF -DOM_OMC_ENABLE_MOO=OFF -DOM_OMC_ENABLE_OPTIMIZATION=OFF \
  -DOM_ENABLE_OMSIMULATOR=OFF -DOM_OMC_ENABLE_COLPACK=OFF
```

ColPack is off because its SMPGC includes `omp.h` unconditionally and zig ships
no OpenMP; the rest are the same reductions the Windows cross build starts from
(no Fortran linker). A universal distribution is the two architectures
built separately and merged with `lipo` — `.CI/scripts/mac-universal.sh` does
that over two install trees. Status and open items: see
`HANDOFF-rust-nightly-cross.md`.

## Cross-compiling to FreeBSD (`x86_64-unknown-freebsd`)

FreeBSD needs no cargo wrapper: clang and lld build and link it with the headers
and libraries of a FreeBSD release, from `usr/include`, `usr/lib` and `lib` of
`https://download.freebsd.org/releases/amd64/amd64/<version>-RELEASE/base.txz`.

```bash
# omc uses the pinned nightly, the simulation runtime the default toolchain
rustup target add --toolchain nightly-2026-05-31 x86_64-unknown-freebsd
rustup target add x86_64-unknown-freebsd
cmake -S . -B build-freebsd -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_TOOLCHAIN_FILE=OMCompiler/Compiler/OpenModelica.rs/.cmake/freebsd-toolchain.cmake \
  -DFREEBSD_SYSROOT=/path/to/base \
  -DRUST_OMC_TARGET=x86_64-unknown-freebsd -DRUST_OMC_PROFILE=release \
  -DOM_ENABLE_GUI_CLIENTS=OFF -DOM_ENABLE_OMSIMULATOR=OFF -DOM_BUILD_OPENBLAS=ON \
  -DOM_OMC_ENABLE_FORTRAN=OFF -DOM_OMC_ENABLE_MOO=OFF -DOM_OMC_ENABLE_OPTIMIZATION=OFF
cmake --build build-freebsd --target install
```

omc then needs only the base system of FreeBSD for `--simCodeTarget=wasm-jit` and
`cranelift`; the C target also needs `pkg install gmake`, and a C FMU
`pkg install cmake`. There is no LLVM backend, no Ipopt and no MAT v7.3. The lld of
the base system links only ELF: omc on FreeBSD exports FMUs for FreeBSD and Linux,
but not for Windows and macOS. The nightly publishes this build as
`OpenModelica-CLI-*-x86_64-freebsd.zip`.

## Building the wasm parts once for several targets

Everything omc embeds or ships as wasm is the same whatever platform omc is
built *for*, but producing it needs a wasm toolchain and several minutes. One
build can therefore produce it for the others:

```bash
cmake -S . -B build-stage1 -DRUST_OMC_CI=ON \
      -DRUST_OMC_WASM_ARTIFACTS_OUT=/somewhere/wasm
cmake --build build-stage1 --target rust_codegen rust_wasm_artifacts

cmake -S . -B build-win -DRUST_OMC_CI=ON \
      -DCMAKE_TOOLCHAIN_FILE=OMCompiler/Compiler/OpenModelica.rs/.cmake/xwin-toolchain.cmake \
      -DRUST_OMC_TARGET=x86_64-pc-windows-msvc \
      -DRUST_OMC_PREBUILT_WASM_DIR=/somewhere/wasm \
      -DRUST_OMC_FMU_LOADERS=build-stage1/OMCompiler/Compiler/fmu-loaders \
      -DRUST_OMC_PREBUILT_GENERATED_SRC=ON      # with the generated .rs in place
```

The second build runs no `clang --target=wasm32` at all: the PIC wasi-libc
sysroot, the SUNDIALS/KLU/Lis/PRIMME and HDF5 archives and the preview1 adapter
come from the directory, and the crates' build scripts take each blob from
`<dir>/blobs` (`OMC_WASM_PREBUILT_IN`) rather than compiling it. Trusted, not
checked. This is what
`.CI/Jenkinsfile.rust-nightly` stage 1 hands to its per-platform stages.

## Web bundle only (make all builds just the wasm)

```bash
cd ../../..
cmake -S . -B build-web -DCMAKE_C_COMPILER=clang -DCMAKE_CXX_COMPILER=clang++ -DOM_OMC_WASM=ON -DRUST_OMC_WASM_MODE=web-release -DRUST_OMC_CI=ON
cmake --build build-web --target install
# To test locally. Not `python3 -m http.server`: without the COOP/COEP headers
# there is no SharedArrayBuffer, and the features below silently stop working.
python3 OMCompiler/Compiler/OpenModelica.rs/wasm/coi_server.py 8000 \
  build-web/install_cmake/share/omc/web
# Then open a browser at http://localhost:8000
```

[wasm/README.md](wasm/README.md) tells how to deploy the bundle with Python or
Apache, and what can be customized after the build. It is installed into the
bundle and the zip files at <https://playground.openmodelica.org>.

The bundle also carries `fmu-aot.wasm`, `openmodelica_fmi_ls_wasm_aot` built for
`wasm32-wasip1`: wasmtime's compiler half, which
`buildModelFMU(..., platforms={"wasm","linux64"})` runs in a worker to compile the
exported component for a native platform (the browser omc cannot do it in
process — cranelift's pass timing calls `Instant::now()`, which panics on
wasm32-unknown-unknown). It is fetched only when such an export runs, and it
answers over a `SharedArrayBuffer`, so serve the bundle with the cross-origin
isolation headers (`wasm/coi_server.py`) or the platform list stays empty.
The FMI simulator page uses the same compiler to add native binaries to an FMU
someone else produced.

The browser omc also exports the FMUs of `--simCodeTarget=cranelift`: it
compiles the model for each platform and links it with `fmu-lld/lld.wasm`, lld
built for `wasm32-wasip1`, which `wasm/fmu-lld-worker.js` runs in a worker. The
linker comes from `-DRUST_OMC_FMU_LLD=<lld.wasm>`, or `-DRUST_OMC_FMU_LLD_KIT=ON`
downloads the `lld-wasm32-wasip1` kit of build-deps. The runtime libraries of
the platforms go into `fmu-libs/`, from the OpenModelica installations in
`-DRUST_OMC_FMU_LIBS=<dir>;<dir>` (a nightly has them for every platform); lld
fetches each one when it opens it. Without both, the simulator page and OMEdit
offer no Cranelift export.

The OMPlot page (`wasm/omplot`) plots and compares result files without omc:
`openmodelica_result_web` wraps `openmodelica_result_files` — the readers and
the `diffSimulationResults` tube comparison shared with `openmodelica_script_util`.

## Native platforms for an FMU (`RUST_OMC_FMU_NATIVE_TARGETS`)

An exported wasm FMU can also carry, per platform, the component as machine code
plus the loader library that serves the FMI C API from it. One build of
`openmodelica_fmi_ls_wasm_to_native` serves both FMI 2.0 and FMI 3.0 — it exports
both symbol sets and an FMU declares one `fmiVersion` — so omc needs one per
platform; the host's own is always built, the rest are named as rustc triples:

```bash
cmake -S . -B build \
  -DRUST_OMC_FMU_NATIVE_TARGETS=aarch64-unknown-linux-gnu,x86_64-pc-windows-msvc,aarch64-apple-darwin \
  -DRUST_OMC_MACOS_SDK=/path/to/MacOSX15.5.sdk
```

They are installed to `lib/omc/fmu-loaders/`, or staged in the web bundle as
`fmu-loaders/` for the page and the omc worker to fetch on demand — not linked
into omc. **A named target that will not build fails the build**, rather than
quietly shipping an omc that offers fewer platforms; `OMC_FMU_NATIVE_OPTIONAL=1`
makes the whole set best-effort again. Each needs its Rust target (`rustup target
add`) and a C toolchain, since `wasmtime-wasi` compiles a C fiber:

| target | needs |
| --- | --- |
| `*-pc-windows-msvc` | `cargo install cargo-xwin`, plus `llvm-lib` on `PATH` (`ln -s $(command -v llvm-lib-21) ~/.local/bin/llvm-lib`). For the 32-bit target the xwin cache must hold the x86 CRT: `XWIN_ARCH=x86,x86_64`. |
| non-host `*-linux-gnu`, `x86_64-unknown-freebsd` | `cargo install cargo-zigbuild` + `pip install ziglang` |
| `*-apple-darwin` | the same zig setup **and** an unpacked `MacOSX<version>.sdk` in `RUST_OMC_MACOS_SDK` (or `SDKROOT`; a macOS host needs neither) — `cap-time-ext` links `CoreFoundation`, which zig does not ship. Nothing else: the SDK's `.tbd` stubs are all the link needs. |

Only x86-64 and aarch64 can be served: the component is turned into machine code
by cranelift, whose backends are x86-64, aarch64, riscv64 and s390x. There is no
32-bit x86 route, so `i686-*` is rejected when asked for.

`OMC_FMU_NATIVE_CARGO_<triple with _ for ->` overrides the cargo subcommand for
one target, e.g. `cargo build` when a real cross gcc is installed.

`-DRUST_OMC_FMU_LOADERS=<dir>` takes every platform found in `<dir>` from there
instead of cross-building it again — a multi-stage CI points its wasm stage at the
native stage's `fmu-loaders/`. Trusted, not checked.
