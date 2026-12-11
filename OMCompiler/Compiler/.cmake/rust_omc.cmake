# Build omc from the MetaModelica sources with mmtorust and cargo.
#
# The chain, all native Rust (no system omc, no shell scripts):
#
#   1. cargo build the build *tools* (mmtorust, susan) -- always --release, since
#      they run during the build and release is dramatically faster.
#   2. `mmtorust susan` transpiles the Susan-subset crates; cargo builds `susan`.
#   3. `susan` compiles every *.tpl -> *.mo (the omc_add_template_target rules,
#      which use ${OMC_EXE}, the susan binary).
#   4. `mmtorust` (full) transpiles all of compilerSources.txt -> crate .rs.
#   5. cargo builds the omc artifacts (openmodelica, libopenmodelica_compiler)
#      with a selectable profile (RUST_OMC_PROFILE, default "debug").
#
# mmtorust writes the generated *.rs into the crate src/ dirs and cargo builds
# there, so each build gets its OWN copy (RUST_OMC_DIR) mirrored from the source
# (RUST_OMC_SRC_DIR) — a shared in-source tree let concurrent builds clobber each
# other's generated sources. Hand-written and generated *.rs share src/ dirs, so
# the whole hand-written set (.cmake/rust_src_files.txt) is copied.

find_program(CARGO_EXECUTABLE cargo REQUIRED)

set(RUST_OMC_SRC_DIR ${CMAKE_CURRENT_SOURCE_DIR}/OpenModelica.rs
    CACHE PATH "Canonical Rust omc source tree (mirrored into the per-build copy).")
# sccache hashes CARGO_MANIFEST_DIR into the Rust cache key, so a per-checkout
# working copy makes every crate a guaranteed miss; CI pins this (.CI/common.groovy
# rustWorkDir()).
set(RUST_OMC_WORK_DIR ${CMAKE_CURRENT_BINARY_DIR}
    CACHE PATH "Parent directory of the per-build Rust working copy (rust-src).")
# The working copy reproduces the OMCompiler/ tree shape, because the two cargo
# workspaces path-reference each other across it: the compiler's crates name
# ../../SimulationRuntime/rust/*, the runtime's name ../../Compiler/OpenModelica.rs/*,
# and openmodelica_wasi include_str!s ../../../FrontEnd/*.mo.
# Not cached: a normal set() shadows a stale cache from before this was per-build,
# so reconfiguring an existing build dir picks up the new path.
set(RUST_OMC_TREE ${RUST_OMC_WORK_DIR}/rust-src)
set(RUST_OMC_DIR ${RUST_OMC_TREE}/Compiler/OpenModelica.rs)
set(RUST_SRC_MANIFEST ${CMAKE_CURRENT_SOURCE_DIR}/.cmake/rust_src_files.txt)
# The simulation runtime is a workspace of its own (no generated sources); it is
# mirrored only so the compiler workspace's path dependencies resolve in here.
set(RUST_SIMRT_SRC_DIR ${CMAKE_CURRENT_SOURCE_DIR}/../SimulationRuntime/rust)
set(RUST_SIMRT_DIR ${RUST_OMC_TREE}/SimulationRuntime/rust)

# Mirror now so the configure-time reads below (.gitignore, susanSources.txt) see
# a populated copy; the rust_src_sync target re-mirrors before each build step.
set(_rust_src_sync_cmd ${CMAKE_COMMAND}
    -DSRC=${RUST_OMC_SRC_DIR} -DDST=${RUST_OMC_DIR} -DMANIFEST=${RUST_SRC_MANIFEST} -DBUILTINS=ON
    -P ${CMAKE_CURRENT_SOURCE_DIR}/.cmake/rust_src_sync.cmake)
set(_rust_simrt_sync_cmd ${CMAKE_COMMAND}
    -DSRC=${RUST_SIMRT_SRC_DIR} -DDST=${RUST_SIMRT_DIR}
    -DMANIFEST=${RUST_SIMRT_SRC_DIR}/.cmake/rust_src_files.txt
    -P ${CMAKE_CURRENT_SOURCE_DIR}/.cmake/rust_src_sync.cmake)
foreach(_cmd _rust_src_sync_cmd _rust_simrt_sync_cmd)
  execute_process(COMMAND ${${_cmd}} RESULT_VARIABLE _rust_src_sync_rc)
  if(_rust_src_sync_rc)
    message(FATAL_ERROR "Initial Rust source mirror failed (${_cmd}).")
  endif()
endforeach()

# rustup installs the toolchain of rust-toolchain.toml here, not in the parallel
# cargo builds, which would all try to install it at the same time.
execute_process(COMMAND ${CARGO_EXECUTABLE} --version
                WORKING_DIRECTORY ${RUST_OMC_DIR}
                OUTPUT_VARIABLE _rust_omc_cargo_version OUTPUT_STRIP_TRAILING_WHITESPACE
                RESULT_VARIABLE _rust_omc_cargo_rc)
if(_rust_omc_cargo_rc)
  message(FATAL_ERROR "rust_omc: `cargo --version` failed in ${RUST_OMC_DIR}.")
endif()
message(STATUS "rust_omc: ${_rust_omc_cargo_version}")

add_custom_target(rust_src_sync
  COMMAND ${_rust_src_sync_cmd}
  COMMAND ${_rust_simrt_sync_cmd}
  COMMENT "Rust: syncing hand-written sources -> per-build working copy"
  VERBATIM)

# Bootstrap placeholder src/lib.rs for the crates whose lib.rs is emitted by the
# mmtorust transpile (and therefore .gitignore'd). On a clean checkout these
# files don't exist yet, but every `cargo` invocation loads the whole workspace,
# and a member with a Cargo.toml but no src/lib.rs (or main.rs) aborts the load
# with "no targets specified in the manifest". That kills the very first cargo
# build (mmtorust / scripting_api_gen / susan, all run *before* the full codegen)
# before mmtorust ever runs to emit them. Drop an empty placeholder so the
# manifest has a target; the transpile overwrites it (the susan-subset crates at
# `mmtorust susan`, the rest at the full transpile). Only write it when missing,
# so a real generated lib.rs is never clobbered (mtimes / codegen DEPENDS stay
# put). The set IS the `*/src/lib.rs` entries of OpenModelica.rs/.gitignore —
# read them straight from there so this never drifts from the ignore list.
file(STRINGS ${RUST_OMC_DIR}/.gitignore _rust_gitignore_lines)
foreach(_line ${_rust_gitignore_lines})
  if(_line MATCHES "/src/lib\\.rs$" AND NOT _line MATCHES "^#")
    if(NOT EXISTS ${RUST_OMC_DIR}/${_line})
      file(WRITE ${RUST_OMC_DIR}/${_line}
           "// Bootstrap placeholder; overwritten by the mmtorust transpile. See rust_omc.cmake.\n")
    endif()
  endif()
endforeach()

# CI builds: one switch that flips the defaults to a clean, reproducible build —
# the release profile and cargo incremental compilation OFF (incremental
# artifacts are pure overhead for a from-scratch CI build and bloat the cache).
# It only changes the *defaults* of RUST_OMC_PROFILE / RUST_OMC_INCREMENTAL, so
# either can still be overridden explicitly on the command line.
# It also fails on a Cargo.lock that does not match its manifests: the builds
# update only the working copy's, and the source tarball vendors with --locked.
option(RUST_OMC_CI "CI build of the Rust omc: default to the release profile with cargo incremental compilation disabled, and check Cargo.lock." OFF)
if(RUST_OMC_CI)
  set(_rust_omc_profile_default "release")
  set(_rust_omc_incremental_default OFF)
  get_filename_component(_rust_simrt_src ${RUST_SIMRT_SRC_DIR} ABSOLUTE)
  file(GLOB _rust_locks
       ${RUST_OMC_SRC_DIR}/Cargo.lock ${RUST_OMC_SRC_DIR}/*/Cargo.lock
       ${_rust_simrt_src}/Cargo.lock ${_rust_simrt_src}/*/Cargo.lock)
  foreach(_lock ${_rust_locks})
    get_filename_component(_dir ${_lock} DIRECTORY)
    # The compiler workspace loads only with the placeholders above.
    if(_dir STREQUAL RUST_OMC_SRC_DIR)
      set(_dir ${RUST_OMC_DIR})
    endif()
    execute_process(COMMAND ${CARGO_EXECUTABLE} metadata --locked --format-version 1
                    WORKING_DIRECTORY ${_dir} OUTPUT_QUIET RESULT_VARIABLE _rc)
    if(_rc)
      message(FATAL_ERROR "rust_omc: ${_lock} does not match the Cargo.toml files, or cargo failed (see above). `cargo metadata` in ${_dir} writes the updated file.")
    endif()
  endforeach()
else()
  set(_rust_omc_profile_default "debug")
  set(_rust_omc_incremental_default ON)
endif()

# The omc artifacts (the deliverables) honour this profile; default debug.
# The build tools (mmtorust, susan) are always release regardless.
set(RUST_OMC_PROFILE "${_rust_omc_profile_default}"
    CACHE STRING "Cargo profile for the Rust omc artifacts: debug or release.")
if(RUST_OMC_PROFILE STREQUAL "release")
  set(RUST_OMC_PROFILE_FLAG "--release")
  set(RUST_OMC_TARGET_SUBDIR "release")
else()
  set(RUST_OMC_PROFILE_FLAG "")
  set(RUST_OMC_TARGET_SUBDIR "debug")
endif()

# ---------------------------------------------------------------------------
# Cross-compile the omc *artifacts* (cdylib + launcher + GUI clients) for
# RUST_OMC_TARGET; the build tools stay on/for the host. Empty = native build.
# Two families are wired, each with the cargo wrapper that can link for it:
# *-windows-msvc through cargo-xwin (clang-cl + a cached MSVC CRT/SDK) and
# *-apple-darwin through cargo-zigbuild + RUST_OMC_MACOS_SDK. The artifacts land
# in target/<triple>/<profile>/ under that platform's file names.
set(RUST_OMC_TARGET "" CACHE STRING
    "Rust target triple to cross-compile the omc artifacts for (e.g. x86_64-pc-windows-msvc, aarch64-apple-darwin). Empty = native host build.")
if(RUST_OMC_TARGET)
  if(RUST_OMC_TARGET MATCHES "windows-msvc$")
    set(RUST_OMC_EXE_SUFFIX ".exe")
    set(RUST_OMC_CDYLIB_NAME "OpenModelicaCompiler.dll")
  elseif(RUST_OMC_TARGET MATCHES "apple-darwin$")
    set(RUST_OMC_EXE_SUFFIX "")
    set(RUST_OMC_CDYLIB_NAME "libOpenModelicaCompiler.dylib")
  elseif(RUST_OMC_TARGET MATCHES "linux-gnu$")
    set(RUST_OMC_EXE_SUFFIX "")
    set(RUST_OMC_CDYLIB_NAME "libOpenModelicaCompiler.so")
  else()
    message(FATAL_ERROR "RUST_OMC_TARGET=${RUST_OMC_TARGET} is unsupported; only *-windows-msvc (cargo-xwin), *-apple-darwin (cargo-zigbuild) and *-linux-gnu (the distribution's GNU cross toolchain) triples are wired.")
  endif()
  # The dev profile selects the cranelift rustc backend, which has no backend for
  # these targets; a cross build must use release (LLVM backend).
  if(NOT RUST_OMC_PROFILE STREQUAL "release")
    message(FATAL_ERROR "Cross-compiling (RUST_OMC_TARGET set) requires -DRUST_OMC_PROFILE=release (the dev profile's cranelift backend cannot target ${RUST_OMC_TARGET}).")
  endif()
  set(RUST_OMC_ARTIFACT_SUBDIR ${RUST_OMC_TARGET}/${RUST_OMC_TARGET_SUBDIR})
else()
  set(RUST_OMC_ARTIFACT_SUBDIR ${RUST_OMC_TARGET_SUBDIR})
  if(CMAKE_HOST_WIN32)
    set(RUST_OMC_EXE_SUFFIX ".exe")
    set(RUST_OMC_CDYLIB_NAME "OpenModelicaCompiler.dll")
  elseif(CMAKE_HOST_APPLE)
    set(RUST_OMC_EXE_SUFFIX "")
    set(RUST_OMC_CDYLIB_NAME "libOpenModelicaCompiler.dylib")
  else()
    set(RUST_OMC_EXE_SUFFIX "")
    set(RUST_OMC_CDYLIB_NAME "libOpenModelicaCompiler.so")
  endif()
endif()
if(RUST_OMC_TARGET MATCHES "linux-gnu$" OR (NOT RUST_OMC_TARGET AND CMAKE_HOST_SYSTEM_NAME STREQUAL "Linux"))
  set(RUST_OMC_TARGET_LINUX ON)
else()
  set(RUST_OMC_TARGET_LINUX OFF)
endif()
if(RUST_OMC_TARGET MATCHES "windows-msvc$" OR (NOT RUST_OMC_TARGET AND CMAKE_HOST_WIN32))
  set(RUST_OMC_TARGET_WINDOWS ON)
else()
  set(RUST_OMC_TARGET_WINDOWS OFF)
endif()
# The build tools (mmtorust, susan, ...) are built for the host.
if(CMAKE_HOST_WIN32)
  set(RUST_HOST_EXE_SUFFIX ".exe")
else()
  set(RUST_HOST_EXE_SUFFIX "")
endif()

# Cargo incremental compilation: ON for fast local iteration, OFF for CI (set by
# RUST_OMC_CI). Honoured by every cargo invocation via CARGO_ENV below.
option(RUST_OMC_INCREMENTAL "Use cargo incremental compilation for the Rust omc build (OFF for CI)." ${_rust_omc_incremental_default})

# Emit cargo's --timings HTML report for the omc artifact builds (cdylib +
# launcher) to <target-dir>/cargo-timings/. CI archives it; off by default.
option(RUST_OMC_TIMINGS "Emit cargo --timings HTML reports for the omc artifact builds." OFF)
if(RUST_OMC_TIMINGS)
  # Bare --timings (defaults to the HTML report); this cargo rejects --timings=html.
  set(RUST_OMC_TIMINGS_FLAG --timings)
else()
  set(RUST_OMC_TIMINGS_FLAG "")
endif()

# Compile the OMEdit C-ABI (the `scripting_api` cdylib feature) independently of
# whether the Qt GUI clients are built in THIS configuration. Defaults to
# OM_ENABLE_GUI_CLIENTS (so every existing build is unchanged), but a split CI
# can force it ON: stage 1 builds the Rust omc with the GUI subdirs OFF yet still
# emits a cdylib carrying the OMEdit symbols, which stage 2 links the GUI against
# (see RUST_OMC_PREBUILT_CDYLIB below).
option(RUST_OMC_SCRIPTING_API
  "Compile the OMEdit C-ABI (scripting_api) into the cdylib even when the GUI clients are not built in this configuration."
  ${OM_ENABLE_GUI_CLIENTS})

# Prebuilt-cdylib hand-off (mirrors RUST_OMC_WASM_RUNTIME below): point a GUI-only
# build at an already-built libOpenModelicaCompiler.so + the generated Qt API
# sources from an earlier stage, so configuring with the GUI clients ON does NOT
# run cargo or the codegen at all (Compiler/CMakeLists.txt takes the prebuilt
# branch). Empty = build the cdylib normally via cargo.
set(RUST_OMC_PREBUILT_CDYLIB "" CACHE FILEPATH
    "Prebuilt libOpenModelicaCompiler.so to link the GUI against (empty = build it via cargo). Set in the GUI-only CI stage to skip the Rust build entirely.")
set(RUST_OMC_PREBUILT_SCRIPTING_API_QT_DIR "" CACHE PATH
    "Directory holding the prebuilt OpenModelicaScriptingAPIQt.{cpp,h} (used with RUST_OMC_PREBUILT_CDYLIB).")

option(RUST_OMC_PREBUILT_GENERATED_SRC
  "Assume the mmtorust-generated *.rs are already present (e.g. unstashed from an earlier CI stage) and skip the transpile."
  OFF)

# The client is a separate cargo build resolving the workspace to a different
# feature set than the cdylib, sharing one target directory: cargo cannot reuse
# the fingerprints, so every compiler crate is rebuilt for it, every build.
# The browser OMShell page comes from the wasm target and is not affected.
option(RUST_OMC_OMSHELL_CLIENTS
  "Build the desktop egui OMShell client. Off by default: it is a separate cargo feature resolution and rebuilds every compiler crate."
  OFF)

# The target always exists (`--target rust_omgendoc`); this adds it to ALL. The
# installed bin/omgendoc of a Linux build is a launcher into the cdylib instead;
# the standalone binary is only installed by `--component omgendoc`.
option(RUST_OMC_OMGENDOC "Build omgendoc, the standalone library-documentation generator." OFF)

# cargo target/ lives in the build tree, not the source crate tree.
set(RUST_OMC_TARGET_DIR ${CMAKE_CURRENT_BINARY_DIR}/rust-target
    CACHE PATH "Directory for cargo's target/ output of the Rust omc build.")
set(RUST_TARGET_DIR ${RUST_OMC_TARGET_DIR})
# Published so the sibling libSimulationRuntimeRust build (SimulationRuntime/rust)
# can share this working copy and target directory instead of building the same
# crates a second time from the canonical tree.
set_property(GLOBAL PROPERTY OMC_RUST_WORKSPACE_DIR ${RUST_OMC_DIR})
set_property(GLOBAL PROPERTY OMC_RUST_TARGET_DIR ${RUST_TARGET_DIR})
include(${CMAKE_CURRENT_LIST_DIR}/rust_cargo.cmake)
# Env prefix for every cargo invocation. When incremental compilation is off we
# export CARGO_INCREMENTAL=0, which covers all profiles (including the
# always-debug `cargo test` build) without editing per-profile Cargo.toml keys.
set(CARGO_ENV ${CMAKE_COMMAND} -E env ${OMC_RUST_PROFILE_ENV})
if(NOT RUST_OMC_INCREMENTAL)
  list(APPEND CARGO_ENV CARGO_INCREMENTAL=0)
endif()

# Linker + front-end parallelism for the native cargo builds, applied via
# CARGO_TARGET_<host-triple>_RUSTFLAGS so they are scoped to the host (the wasm32
# cross-build's .wasm is never touched).
#
#   * mold (RUST_OMC_MOLD, default ON): link with mold when it is found on PATH.
#     When OFF the fallback is the toolchain default (rust's bundled lld).
#   * RUST_OMC_THREADS (>0): pass nightly rustc's -Zthreads=N to parallelise the
#     compiler front-end, which dominates the build of the huge generated crates
#     (their dependency chain is near-linear, so the front-ends sit on the serial
#     critical path). Off by default; needs the nightly toolchain.
#   * OM_TARGET_CPU (cmake/omc_target_cpu.cmake): -Ctarget-cpu, here for the host
#     or else for RUST_OMC_TARGET.
option(RUST_OMC_MOLD "Link the native cargo builds with mold when found on PATH." ON)
set(RUST_OMC_THREADS "0" CACHE STRING
    "If >0, pass rustc -Zthreads=N to parallelise the compiler front-end (nightly only).")
set(_rust_host_rustflags "")
if(RUST_OMC_MOLD)
  find_program(MOLD_EXECUTABLE mold)
  if(MOLD_EXECUTABLE)
    list(APPEND _rust_host_rustflags "-Clink-arg=-fuse-ld=mold")
  endif()
endif()
if(RUST_OMC_THREADS GREATER 0)
  list(APPEND _rust_host_rustflags "-Zthreads=${RUST_OMC_THREADS}")
endif()
if(RUST_OMC_TARGET)
  omc_cargo_target_cpu_env(_rust_cpu_env)
  if(_rust_cpu_env)
    list(APPEND CARGO_ENV "${_rust_cpu_env}")
  endif()
elseif(OM_TARGET_CPU)
  list(APPEND _rust_host_rustflags "-Ctarget-cpu=${OM_TARGET_CPU}")
endif()
if(_rust_host_rustflags)
  execute_process(COMMAND ${CARGO_EXECUTABLE} -vV
                  OUTPUT_VARIABLE _rust_cargo_vv OUTPUT_STRIP_TRAILING_WHITESPACE)
  if(_rust_cargo_vv MATCHES "host: ([A-Za-z0-9_-]+)")
    string(TOUPPER "${CMAKE_MATCH_1}" _rust_host_env)
    string(REPLACE "-" "_" _rust_host_env "${_rust_host_env}")
    string(REPLACE ";" " " _rust_host_rustflags "${_rust_host_rustflags}")
    # On top of those the environment has, which this would replace.
    if(DEFINED ENV{CARGO_TARGET_${_rust_host_env}_RUSTFLAGS})
      string(PREPEND _rust_host_rustflags "$ENV{CARGO_TARGET_${_rust_host_env}_RUSTFLAGS} ")
    endif()
    list(APPEND CARGO_ENV "CARGO_TARGET_${_rust_host_env}_RUSTFLAGS=${_rust_host_rustflags}")
  endif()
endif()
# Forward the configured generated-code link flags to the cargo build; Autoconf.rs
# reads them via option_env! (with a cfg!-based fallback). Single source of truth
# shared with the C runtime build (only platform booleans, so it's safe here).
include(${CMAKE_CURRENT_SOURCE_DIR}/.cmake/rt_ldflags_generated_code.cmake)

# ---------------------------------------------------------------------------
# The wasm half of the build, handed from one CI stage to the next.
#
# Everything omc embeds or ships as wasm is the same whatever platform omc
# itself is built for, but producing it needs a wasm toolchain (clang +
# wasi-libc + wasm-ld) and a good few minutes. So one stage builds it with
# RUST_OMC_WASM_ARTIFACTS_OUT set and stashes that directory, and every later
# stage points RUST_OMC_PREBUILT_WASM_DIR at it and builds no wasm at all --
# which is what lets the Windows and macOS cross builds run without one.
# Trusted, not checked, like RUST_OMC_WASM_RUNTIME. The layout is:
#
#   <dir>/wasi-pic-sysroot/    the PIC wasi-libc sysroot omc's own side modules
#                              are built against
#   <dir>/sundials-wasm/       SUNDIALS/KLU/Lis/PRIMME archives+headers
#   <dir>/wasi_snapshot_preview1.reactor.wasm
#   <dir>/blobs/               every wasm blob the cargo build scripts produce,
#                              the wasm-jit runtime.wasm among them
# ---------------------------------------------------------------------------
set(RUST_OMC_PREBUILT_WASM_DIR "" CACHE PATH
    "Directory of prebuilt wasm artifacts to use instead of building them (empty = build them).")
set(RUST_OMC_WASM_ARTIFACTS_OUT "" CACHE PATH
    "Collect the wasm artifacts into this directory, for RUST_OMC_PREBUILT_WASM_DIR of a later build (empty = do not).")
if(RUST_OMC_PREBUILT_WASM_DIR AND RUST_OMC_WASM_ARTIFACTS_OUT)
  message(FATAL_ERROR "RUST_OMC_PREBUILT_WASM_DIR and RUST_OMC_WASM_ARTIFACTS_OUT are the two ends of the same hand-off; set one of them, not both.")
endif()

# ---------------------------------------------------------------------------
# WASI toolchain discovery (shared by wasi-libc PIC sysroot and sundials wasm).
# ---------------------------------------------------------------------------
find_program(LLVM_AR_EXECUTABLE llvm-ar)
find_program(LLVM_RANLIB_EXECUTABLE llvm-ranlib)
if(NOT LLVM_AR_EXECUTABLE OR NOT LLVM_RANLIB_EXECUTABLE)
  execute_process(COMMAND clang -dumpversion OUTPUT_VARIABLE _clang_ver
                  OUTPUT_STRIP_TRAILING_WHITESPACE ERROR_QUIET)
  if(_clang_ver MATCHES "^([0-9]+)")
    set(_clang_major "${CMAKE_MATCH_1}")
    find_program(LLVM_AR_EXECUTABLE llvm-ar-${_clang_major})
    find_program(LLVM_RANLIB_EXECUTABLE llvm-ranlib-${_clang_major})
  endif()
endif()

find_program(_omc_wasi_clang clang)

# libc.so and omc's wasm side modules link the compiler-rt builtins (128-bit
# integer and long double helpers).
option(RUST_OMC_DOWNLOAD_WASI_BUILTINS
       "Link wasm32 code with the compiler-rt builtins of wasi-sdk instead of those of clang." OFF)
if(NOT RUST_OMC_PREBUILT_WASM_DIR)
  if(RUST_OMC_DOWNLOAD_WASI_BUILTINS)
    set(_wasi_rt_dir ${CMAKE_BINARY_DIR}/rust-wasi-builtins)
    set(_wasi_builtins ${_wasi_rt_dir}/libclang_rt-32.0/wasm32-unknown-wasip1/libclang_rt.builtins.a)
    if(NOT EXISTS ${_wasi_builtins})
      set(_wasi_rt_tgz ${OM_DOWNLOADS_DIR}/libclang_rt-32.0.tar.gz)
      omc_download(https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-32/libclang_rt-32.0.tar.gz
                   ${_wasi_rt_tgz} e42ba168766a4a1161d44b740d22c336b39424190ca7a672acbd8b71b8d4372a _wasi_rt_dl)
      if(_wasi_rt_dl)
        message(FATAL_ERROR "Failed to download the wasi-sdk compiler-rt builtins (${_wasi_rt_dl})")
      endif()
      file(MAKE_DIRECTORY ${_wasi_rt_dir})
      execute_process(COMMAND ${CMAKE_COMMAND} -E tar xzf ${_wasi_rt_tgz}
                      WORKING_DIRECTORY ${_wasi_rt_dir}
                      RESULT_VARIABLE _wasi_rt_untar)
      if(NOT _wasi_rt_untar EQUAL 0)
        message(FATAL_ERROR "Failed to unpack ${_wasi_rt_tgz}")
      endif()
    endif()
  elseif(_omc_wasi_clang)
    # wasm32-wasip1 finds LLVM's per-target layout (lib/wasm32-unknown-wasip1/,
    # e.g. Arch), wasm32-wasi the older lib/wasi/ of Debian and Ubuntu.
    foreach(_triple wasm32-wasip1 wasm32-wasi)
      execute_process(
        COMMAND ${_omc_wasi_clang} --target=${_triple} -print-libgcc-file-name
        OUTPUT_VARIABLE _wasi_builtins OUTPUT_STRIP_TRAILING_WHITESPACE ERROR_QUIET)
      if(EXISTS "${_wasi_builtins}")
        break()
      endif()
    endforeach()
  endif()
  if(NOT EXISTS "${_wasi_builtins}")
    message(FATAL_ERROR
      "clang has no compiler-rt builtins for wasm32-wasip1. Install them "
      "(Debian/Ubuntu: libclang-rt-<version>-dev-wasm32, Arch: wasi-compiler-rt) "
      "or configure with -DRUST_OMC_DOWNLOAD_WASI_BUILTINS=ON to use those of wasi-sdk.")
  endif()
endif()

# PIC wasi-libc sysroot (for external "C" in wasm FMUs).
#
# Built by CMake using wasi-libc's own CMakeLists.txt with BUILD_SHARED=ON
# so it produces a -fPIC libc.so (Debian's is non-PIC).
# ---------------------------------------------------------------------------
# Only when this build produces the sysroot: with a hand-over it is already
# there, and a wasm toolchain is exactly what such a build does not need.
if(NOT RUST_OMC_PREBUILT_WASM_DIR)
  if(NOT LLVM_AR_EXECUTABLE OR NOT LLVM_RANLIB_EXECUTABLE)
    message(FATAL_ERROR "llvm-ar/llvm-ranlib not found; required to build the wasi-libc PIC sysroot.")
  endif()
endif()

if(RUST_OMC_PREBUILT_WASM_DIR)
  set(RUST_WASI_PIC_SYSROOT ${RUST_OMC_PREBUILT_WASM_DIR}/wasi-pic-sysroot
      CACHE PATH "PIC wasi-libc sysroot (handed over, not built here).")
else()
  set(RUST_WASI_PIC_SYSROOT ${CMAKE_BINARY_DIR}/rust-wasi-pic-sysroot
      CACHE PATH "Output directory for the PIC wasi-libc sysroot.")
endif()

# Write the wasm32-wasip1 toolchain file for CMake to use when cross-compiling.
# Keep the host's distro flags out of the wasm build: x86-64-only options
# break clang --target=wasm32-wasip1.
set(_wasi_toolchain ${CMAKE_CURRENT_BINARY_DIR}/wasi-toolchain.cmake)
file(WRITE ${_wasi_toolchain}
  "set(CMAKE_SYSTEM_NAME WASI)\n"
  "set(CMAKE_SYSTEM_PROCESSOR wasm32)\n"
  "unset(ENV{CFLAGS})\n"
  "unset(ENV{CPPFLAGS})\n"
  "unset(ENV{CXXFLAGS})\n"
  "unset(ENV{LDFLAGS})\n"
  "set(CMAKE_C_COMPILER \"${_omc_wasi_clang}\")\n"
  "set(CMAKE_C_COMPILER_TARGET wasm32-wasip1)\n"
  # For projects that enable CXX too (SuiteSparse): the host clang++ of a
  # Windows host is MSVC-like, and CMake then drops --target from the C rules.
  "set(CMAKE_CXX_COMPILER clang++)\n"
  "set(CMAKE_CXX_COMPILER_TARGET wasm32-wasip1)\n"
  "set(CMAKE_SYSROOT \"${RUST_WASI_PIC_SYSROOT}\")\n"
  "set(CMAKE_AR \"${LLVM_AR_EXECUTABLE}\")\n"
  "set(CMAKE_RANLIB \"${LLVM_RANLIB_EXECUTABLE}\")\n"
  "set(CMAKE_C_FLAGS_INIT \"-O2\")\n"
  "set(CMAKE_CXX_FLAGS_INIT \"\")\n"
  "set(CMAKE_EXE_LINKER_FLAGS_INIT \"\")\n"
  "set(CMAKE_SHARED_LINKER_FLAGS_INIT \"\")\n"
  "set(CMAKE_MODULE_LINKER_FLAGS_INIT \"\")\n"
  "set(CMAKE_STATIC_LINKER_FLAGS_INIT \"\")\n"
  "set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)\n"
  "set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)\n")
set(_wasi_libc_src ${CMAKE_BINARY_DIR}/rust-wasi-libc-src/wasi-libc-wasi-sdk-32)
if(NOT RUST_OMC_PREBUILT_WASM_DIR AND NOT EXISTS ${_wasi_libc_src}/CMakeLists.txt)
  set(_wasi_tgz ${OM_DOWNLOADS_DIR}/wasi-libc-wasi-sdk-32.tar.gz)
  omc_download(https://github.com/WebAssembly/wasi-libc/archive/refs/tags/wasi-sdk-32.tar.gz
               ${_wasi_tgz} ea9827495c0f35bca3b3d0a953e854cac112c43bea3196b5a4f7f8fc4704b9a4 _wasi_dl)
  if(_wasi_dl)
    message(FATAL_ERROR "Failed to download wasi-libc source (${_wasi_dl})")
  endif()
  file(MAKE_DIRECTORY ${CMAKE_BINARY_DIR}/rust-wasi-libc-src)
  execute_process(COMMAND ${CMAKE_COMMAND} -E tar xzf ${_wasi_tgz}
                  WORKING_DIRECTORY ${CMAKE_BINARY_DIR}/rust-wasi-libc-src
                  RESULT_VARIABLE _wasi_untar)
  if(NOT _wasi_untar EQUAL 0)
    message(FATAL_ERROR "Failed to unpack wasi-libc source")
  endif()
endif()

if(NOT RUST_OMC_PREBUILT_WASM_DIR)
  # Clang may default to libgcc, whose bare filename gives wasi-libc no resource-relative path.
  set(_wasi_builtins_cmake ${_wasi_libc_src}/cmake/builtins.cmake)
  file(READ ${_wasi_builtins_cmake} _wasi_builtins_original)
  string(REPLACE "--target=\${TARGET_TRIPLE} --print-libgcc-file-name"
                 "--target=\${TARGET_TRIPLE} --rtlib=compiler-rt --print-libgcc-file-name"
                 _wasi_builtins_patched "${_wasi_builtins_original}")
  if(NOT _wasi_builtins_patched STREQUAL _wasi_builtins_original)
    file(WRITE ${_wasi_builtins_cmake} "${_wasi_builtins_patched}")
  endif()
endif()

# Build wasi-libc PIC sysroot via ExternalProject (honours jobserver, proper progress).
include(ExternalProject)
# CMP0225 NEW sets CMAKE_INSTALL_PREFIX to <INSTALL_DIR>; harmless here,
# none of the wasm projects below installs via that prefix.
if(POLICY CMP0225)
  cmake_policy(SET CMP0225 NEW)
endif()
set(_wasi_libc_ep_build ${CMAKE_BINARY_DIR}/rust-wasi-libc-wasm-ep-build)
if(RUST_OMC_PREBUILT_WASM_DIR)
  # A stand-in for the targets that order themselves after the sysroot.
  add_custom_target(rust_wasi_pic_sysroot)
else()
# wasi-libc generates bits/alltypes.h with sed. Windows has one in usr/bin of
# Git for Windows and MSYS2, which is not on PATH: its link.exe is not MSVC's.
find_program(SED_EXECUTABLE sed PATHS "$ENV{ProgramFiles}/Git/usr/bin" C:/msys64/usr/bin)
set(_wasi_link_flags "--rtlib=compiler-rt")
execute_process(COMMAND ${_omc_wasi_clang} --help OUTPUT_VARIABLE _wasi_clang_help ERROR_QUIET)
if(_wasi_clang_help MATCHES "--no-wasm-opt")
  string(APPEND _wasi_link_flags " --no-wasm-opt")
endif()
ExternalProject_Add(rust_wasi_pic_sysroot
  SOURCE_DIR ${_wasi_libc_src}
  BINARY_DIR ${_wasi_libc_ep_build}
  CMAKE_ARGS
    -DCMAKE_TOOLCHAIN_FILE=${_wasi_toolchain}
    -DBUILD_SHARED=ON -DBUILD_TESTS=OFF
    -DCMAKE_LINK_DEPENDS_USE_LINKER=OFF
    -DBUILTINS_LIB=${_wasi_builtins}
    "-DSED=${SED_EXECUTABLE}"
    # Pin flags explicitly too: some CMake seeds them from the environment anyway.
    -DCMAKE_C_FLAGS=-O2
    -DCMAKE_CXX_FLAGS=
    "-DCMAKE_EXE_LINKER_FLAGS=${_wasi_link_flags}"
    "-DCMAKE_SHARED_LINKER_FLAGS=${_wasi_link_flags}"
    "-DCMAKE_MODULE_LINKER_FLAGS=${_wasi_link_flags}"
    -DCMAKE_STATIC_LINKER_FLAGS=
  BUILD_ALWAYS ON
  BUILD_COMMAND ${CMAKE_COMMAND} --build ${_wasi_libc_ep_build} --parallel
  # _if_different, not copy_directory: the latter rewrites every file's mtime
  # on every build, and `libc.so` is a `cargo:rerun-if-changed` of
  # openmodelica_wasi_libc's build script. That rebuilt it, wasm_jit,
  # codegen_wasm_jit, backend_main, the cdylib and omc on every no-op build.
  INSTALL_COMMAND ${CMAKE_COMMAND} -E copy_directory_if_different
    ${_wasi_libc_ep_build}/sysroot ${RUST_WASI_PIC_SYSROOT}
  # The builtins libc.so links, for the CI stages that get only the sysroot.
  COMMAND ${CMAKE_COMMAND} -E copy_if_different ${_wasi_builtins}
    ${RUST_WASI_PIC_SYSROOT}/lib/wasm32-wasip1/libclang_rt.builtins-wasm32.a
  EXCLUDE_FROM_ALL ON)
endif()

# ---------------------------------------------------------------------------
# SUNDIALS/KLU/Lis wasm cross-compile.
#
# Separate from the native C runtime build (3rdParty/CMakeLists.txt). Uses the
# same sources but a wasm32-wasip1 toolchain and a distinct build directory.
# Produces static archives linked into the wasm-jit runtimes (FMI/web), which is
# what makes `-ls`/`-lss`/`-idaLS` name the same solvers the C runtime does.
# ---------------------------------------------------------------------------
option(RUST_OMC_ENABLE_SUNDIALS "Build the 3rd-party solver archives (SUNDIALS/KLU/Lis) for wasm32-wasip1, as used by the wasm-jit runtime." ON)

if(RUST_OMC_ENABLE_SUNDIALS AND RUST_OMC_PREBUILT_WASM_DIR)
  set(RUST_SUNDIALS_WASM_DIR ${RUST_OMC_PREBUILT_WASM_DIR}/sundials-wasm
      CACHE PATH "SUNDIALS/KLU wasm32-wasip1 archives (handed over, not built here).")
  add_custom_target(rust_sundials_collect)
elseif(RUST_OMC_ENABLE_SUNDIALS)
  set(_sundials_sources ${CMAKE_CURRENT_SOURCE_DIR}/../3rdParty/sundials)
  # SuiteSparse configure_file()s SuiteSparse_config.h, with the timer of the
  # platform, into its source tree, where the native build of SuiteSparse reads
  # it too: MSVC has no clock_gettime. So the wasm build gets a copy of the
  # projects KLU needs, kept up to date before each build.
  set(_suitesparse_sources ${CMAKE_BINARY_DIR}/rust-suitesparse-wasm)
  set(_suitesparse_sync ${CMAKE_CURRENT_BINARY_DIR}/suitesparse-wasm-sync.cmake)
  set(_ss_tree ${CMAKE_CURRENT_SOURCE_DIR}/../3rdParty/SuiteSparse)
  file(WRITE ${_suitesparse_sync}
    "file(COPY \"${_ss_tree}/CMakeLists.txt\" \"${_ss_tree}/SuiteSparse_config\"\n"
    "     \"${_ss_tree}/AMD\" \"${_ss_tree}/BTF\" \"${_ss_tree}/COLAMD\" \"${_ss_tree}/KLU\"\n"
    "     DESTINATION \"${_suitesparse_sources}\" PATTERN SuiteSparse_config.h EXCLUDE)\n")
  execute_process(COMMAND ${CMAKE_COMMAND} -P ${_suitesparse_sync})

  # SuiteSparse toolchain: base wasi toolchain + include dirs for KLU headers.
  # CMAKE_C_FLAGS_INIT is a STRING (not list) so no semicolon issues.
  #
  # `-fPIC`: one archive set serves both users. wasm-ld relaxes the GOT/`__memory_base`
  # relocations away in a non-PIC link, so the wasip1 runtime that links these
  # statically gets a byte-identical module -- while an FMU's `--experimental-pic
  # --shared` SUNDIALS side module can only be linked from PIC objects at all.
  #
  # `-ffile-prefix-map`: the `__FILE__` of SUNDIALS' and Lis' error messages ends
  # up in the wasm blobs, which the blob store shares between checkouts.
  set(_sundials_cflags "-O2 -fPIC -ffile-prefix-map=${CMAKE_SOURCE_DIR}=. -I${_suitesparse_sources}/AMD/Include -I${_suitesparse_sources}/COLAMD/Include -I${_suitesparse_sources}/BTF/Include -I${_suitesparse_sources}/SuiteSparse_config")
  set(_sundials_toolchain ${CMAKE_CURRENT_BINARY_DIR}/sundials-wasi-toolchain.cmake)
  file(WRITE ${_sundials_toolchain}
    "set(CMAKE_SYSTEM_NAME WASI)\n"
    "set(CMAKE_SYSTEM_PROCESSOR wasm32)\n"
    "unset(ENV{CFLAGS})\n"
    "unset(ENV{CPPFLAGS})\n"
    "unset(ENV{CXXFLAGS})\n"
    "unset(ENV{LDFLAGS})\n"
    "set(CMAKE_C_COMPILER clang)\n"
    "set(CMAKE_C_COMPILER_TARGET wasm32-wasip1)\n"
    "set(CMAKE_CXX_COMPILER clang++)\n"
    "set(CMAKE_CXX_COMPILER_TARGET wasm32-wasip1)\n"
    "set(CMAKE_SYSROOT \"${RUST_WASI_PIC_SYSROOT}\")\n"
    "set(CMAKE_AR \"${LLVM_AR_EXECUTABLE}\")\n"
    "set(CMAKE_RANLIB \"${LLVM_RANLIB_EXECUTABLE}\")\n"
    "set(CMAKE_C_FLAGS_INIT \"${_sundials_cflags}\")\n"
    "set(CMAKE_CXX_FLAGS_INIT \"${_sundials_cflags}\")\n"
    "set(CMAKE_EXE_LINKER_FLAGS_INIT \"\")\n"
    "set(CMAKE_SHARED_LINKER_FLAGS_INIT \"\")\n"
    "set(CMAKE_MODULE_LINKER_FLAGS_INIT \"\")\n"
    "set(CMAKE_STATIC_LINKER_FLAGS_INIT \"\")\n"
    "set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)\n"
    "set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)\n")

  # SuiteSparse wasm via ExternalProject.
  set(_suitesparse_ep_build ${CMAKE_BINARY_DIR}/rust-suitesparse-wasm-build)
  ExternalProject_Add(rust_suitesparse_wasm
    SOURCE_DIR ${_suitesparse_sources}
    BINARY_DIR ${_suitesparse_ep_build}
    LIST_SEPARATOR |
    CMAKE_ARGS
      -DCMAKE_TOOLCHAIN_FILE=${_sundials_toolchain}
      -DCMAKE_C_FLAGS=${_sundials_cflags}
      -DCMAKE_CXX_FLAGS=${_sundials_cflags}
      -DCMAKE_EXE_LINKER_FLAGS=
      -DCMAKE_SHARED_LINKER_FLAGS=
      -DCMAKE_MODULE_LINKER_FLAGS=
      -DCMAKE_STATIC_LINKER_FLAGS=
      -DBUILD_SHARED_LIBS=OFF
      -DSUITESPARSE_ENABLE_PROJECTS=suitesparse_config|amd|colamd|btf|klu
      -DSUITESPARSE_USE_FORTRAN=OFF
      -DSUITESPARSE_USE_OPENMP=OFF
      -DSUITESPARSE_USE_CUDA=OFF
      -DSUITESPARSE_DEMOS=OFF
      -DSUITESPARSE_USE_STRICT=OFF
      -DKLU_USE_CHOLMOD=OFF
      # No enabled project calls BLAS. BLA_VENDOR must still be non-empty.
      -DSUITESPARSE_REQUIRE_BLAS=OFF
      -DBLA_VENDOR=Generic
    BUILD_COMMAND ${CMAKE_COMMAND} -P ${_suitesparse_sync}
    COMMAND ${CMAKE_COMMAND} --build ${_suitesparse_ep_build} --parallel
      --target KLU_static AMD_static COLAMD_static BTF_static SuiteSparseConfig_static
    INSTALL_COMMAND ""
    BUILD_ALWAYS ON
    EXCLUDE_FROM_ALL ON)
  add_dependencies(rust_suitesparse_wasm rust_wasi_pic_sysroot)

  # -------------------------------------------------------------------------
  # Lis wasm (`-ls lis` / `-lss lis`). 3rdParty/lis-1.4.12 has no standalone
  # CMake entry point: its top-level CMakeLists needs the C-runtime build's
  # helper modules already included, and `configure_file`s the generated
  # `lis_config.h` back into the *source* tree, where the native build's copy
  # (8-byte long, x87 FPU) sits. So run upstream's own recipe from a project of
  # ours, with the header in the build tree ahead of the source include dir.
  # -------------------------------------------------------------------------
  set(_lis_sources ${CMAKE_CURRENT_SOURCE_DIR}/../3rdParty/lis-1.4.12)
  set(_lis_ep_dir ${CMAKE_BINARY_DIR}/rust-lis-wasm)
  set(_lis_ep_build ${CMAKE_BINARY_DIR}/rust-lis-wasm-ep-build)
  file(WRITE ${_lis_ep_dir}/CMakeLists.txt.tmp
"# Generated by OMCompiler/Compiler/.cmake/rust_omc.cmake - do not edit.
cmake_minimum_required(VERSION 3.14)
project(LisWasm C)
include(CheckTypeSize)
include(CheckIncludeFile)

# The checks lis-1.4.12/CMakeLists.txt runs, answered for wasm32-wasip1.
set(HAS_X87_FPU FALSE)
check_type_size(double SIZEOF_DOUBLE)
check_type_size(float SIZEOF_FLOAT)
check_type_size(int SIZEOF_INT)
check_type_size(long SIZEOF_LONG)
check_type_size(\"long double\" SIZEOF_LONG_DOUBLE)
check_type_size(\"long long\" SIZEOF_LONG_LONG)
check_type_size(size_t SIZEOF_SIZE_T)
set(SIZEOF_VOID_P \${CMAKE_SIZEOF_VOID_P})
set(STDC_HEADERS 1)
foreach(_h dlfcn.h inttypes.h malloc.h memory.h stdint.h stdlib.h strings.h
           string.h sys/stat.h sys/time.h sys/types.h unistd.h sys/mount.h)
  string(TOUPPER \"HAVE_\${_h}\" _def)
  string(REGEX REPLACE \"[./]\" \"_\" _def \"\${_def}\")
  check_include_file(\${_h} \${_def})
endforeach()
configure_file(${_lis_sources}/include/lis_config.h.in.cmake
               \${CMAKE_CURRENT_BINARY_DIR}/include/lis_config.h)

foreach(_d matrix vector matvec precon solver esolver system precision)
  file(GLOB _s ${_lis_sources}/src/\${_d}/*.c)
  list(APPEND LIS_SOURCES \${_s})
endforeach()
add_library(lis STATIC \${LIS_SOURCES})
target_compile_definitions(lis PRIVATE HAVE_CONFIG_H)
target_include_directories(lis PRIVATE
  \${CMAKE_CURRENT_BINARY_DIR}/include ${_lis_sources}/include)
")
  execute_process(COMMAND ${CMAKE_COMMAND} -E copy_if_different
                  ${_lis_ep_dir}/CMakeLists.txt.tmp ${_lis_ep_dir}/CMakeLists.txt)
  ExternalProject_Add(rust_lis_wasm
    SOURCE_DIR ${_lis_ep_dir}
    BINARY_DIR ${_lis_ep_build}
    CMAKE_ARGS
      -DCMAKE_TOOLCHAIN_FILE=${_sundials_toolchain}
      -DCMAKE_C_FLAGS=${_sundials_cflags}
      -DCMAKE_CXX_FLAGS=
      -DCMAKE_EXE_LINKER_FLAGS=
      -DCMAKE_SHARED_LINKER_FLAGS=
      -DCMAKE_MODULE_LINKER_FLAGS=
      -DCMAKE_STATIC_LINKER_FLAGS=
      -DBUILD_SHARED_LIBS=OFF
    BUILD_COMMAND ${CMAKE_COMMAND} --build ${_lis_ep_build} --parallel
    INSTALL_COMMAND ""
    BUILD_ALWAYS ON
    EXCLUDE_FROM_ALL ON)
  add_dependencies(rust_lis_wasm rust_wasi_pic_sysroot)

  # -------------------------------------------------------------------------
  # PRIMME wasm (`-lv=LOG_NLS_SVD` with `-svdCount`, the partial SVD of a
  # nonlinear system's Jacobian). 3rdParty/primme-3.2.3's own CMakeLists wants a
  # BLAS/LAPACK to link against, which wasm has none of; the archive needs none,
  # so build the sources directly. Its BLAS/LAPACK calls resolve against
  # `openmodelica_lapack`'s Fortran ABI when the runtime links it.
  #
  # `-ffunction-sections` matters: `--gc-sections` then drops every precision but
  # the double-real one, which is what keeps the undefined set down to the dozen
  # entry points that crate exports. `__unix__` picks `wtime.c`'s POSIX timer
  # (the alternative is `windows.h`), and the process clocks it includes are
  # emulated.
  # -------------------------------------------------------------------------
  set(_primme_sources ${CMAKE_CURRENT_SOURCE_DIR}/../3rdParty/primme-3.2.3)
  set(_primme_ep_dir ${CMAKE_BINARY_DIR}/rust-primme-wasm)
  set(_primme_ep_build ${CMAKE_BINARY_DIR}/rust-primme-wasm-ep-build)
  file(WRITE ${_primme_ep_dir}/CMakeLists.txt.tmp
"# Generated by OMCompiler/Compiler/.cmake/rust_omc.cmake - do not edit.
cmake_minimum_required(VERSION 3.14)
project(PrimmeWasm C)
file(GLOB PRIMME_SOURCES ${_primme_sources}/src/eigs/*.c ${_primme_sources}/src/linalg/*.c
                         ${_primme_sources}/src/svds/*.c)
# The runtime's entry point into it, kept in C so `primme_svds_params` is never
# described twice.
list(APPEND PRIMME_SOURCES ${RUST_SIMRT_DIR}/openmodelica_nls/src/primme_svds.c)
add_library(primme STATIC \${PRIMME_SOURCES})
target_compile_definitions(primme PRIVATE
  PRIMME_WITHOUT_FLOAT F77UNDERSCORE __unix__ _WASI_EMULATED_PROCESS_CLOCKS)
target_compile_options(primme PRIVATE -std=c99 -ffunction-sections -fdata-sections)
target_include_directories(primme PRIVATE
  ${_primme_sources}/include ${_primme_sources}/src/include)
")
  execute_process(COMMAND ${CMAKE_COMMAND} -E copy_if_different
                  ${_primme_ep_dir}/CMakeLists.txt.tmp ${_primme_ep_dir}/CMakeLists.txt)
  ExternalProject_Add(rust_primme_wasm
    SOURCE_DIR ${_primme_ep_dir}
    BINARY_DIR ${_primme_ep_build}
    CMAKE_ARGS
      -DCMAKE_TOOLCHAIN_FILE=${_sundials_toolchain}
      -DCMAKE_C_FLAGS=${_sundials_cflags}
      -DCMAKE_CXX_FLAGS=
      -DCMAKE_EXE_LINKER_FLAGS=
      -DCMAKE_SHARED_LINKER_FLAGS=
      -DCMAKE_MODULE_LINKER_FLAGS=
      -DCMAKE_STATIC_LINKER_FLAGS=
      -DBUILD_SHARED_LIBS=OFF
    BUILD_COMMAND ${CMAKE_COMMAND} --build ${_primme_ep_build} --parallel
    INSTALL_COMMAND ""
    BUILD_ALWAYS ON
    EXCLUDE_FROM_ALL ON)
  add_dependencies(rust_primme_wasm rust_wasi_pic_sysroot rust_src_sync)

  # SUNDIALS wasm via ExternalProject.
  set(_sundials_ep_build ${CMAKE_BINARY_DIR}/rust-sundials-wasm-ep-build)
  set(RUST_SUNDIALS_WASM_DIR ${CMAKE_BINARY_DIR}/rust-sundials-wasm
      CACHE PATH "Output directory for the SUNDIALS/KLU wasm32-wasip1 archives.")
  ExternalProject_Add(rust_sundials_wasm
    SOURCE_DIR ${_sundials_sources}
    BINARY_DIR ${_sundials_ep_build}
    CMAKE_ARGS
      -DCMAKE_TOOLCHAIN_FILE=${_sundials_toolchain}
      -DCMAKE_C_FLAGS=${_sundials_cflags}
      -DCMAKE_CXX_FLAGS=
      -DCMAKE_EXE_LINKER_FLAGS=
      -DCMAKE_SHARED_LINKER_FLAGS=
      -DCMAKE_MODULE_LINKER_FLAGS=
      -DCMAKE_STATIC_LINKER_FLAGS=
      # Keep in sync with 3rdParty/CMakeLists.txt.
      -DBUILD_STATIC_LIBS=ON
      -DBUILD_SHARED_LIBS=OFF
      -DSUNDIALS_ENABLE_LAPACK=OFF
      -DSUNDIALS_ENABLE_C_EXAMPLES=OFF
      -DSUNDIALS_ENABLE_CXX_EXAMPLES=OFF
      -DSUNDIALS_ENABLE_EXAMPLES_INSTALL=OFF
      -DSUNDIALS_ENABLE_BENCHMARKS=OFF
      -DSUNDIALS_TEST_ENABLE_UNIT_TESTS=OFF
      -DSUNDIALS_ENABLE_ERROR_CHECKS=OFF
      -DSUNDIALS_ENABLE_FORTRAN=OFF
      -DSUNDIALS_ENABLE_KLU=ON
      # The KLU compatibility checks try_compile() against the archives below.
      # The toolchain builds try_compile targets as static libraries, so nothing
      # is actually linked and the check cannot tell us anything.
      -DSUNDIALS_ENABLE_KLU_CHECKS=OFF
      -DSUNDIALS_INDEX_SIZE=32
      # SundialsPOSIXTimers.cmake probes the timers by generating a *sub-project*
      # and try_compile()ing an executable in it. That sub-project is handed the
      # compiler and the flags but not CMAKE_TOOLCHAIN_FILE, so it never sees the
      # sysroot or the wasm32-wasip1 target and always fails here. Answer the
      # question up front instead - wasi-libc has clock_gettime/clock_getres and
      # CLOCK_MONOTONIC - otherwise sundials_profiler.c stops the build with
      # "#error SUNProfiler needs POSIX or Windows timers".
      -DSUNDIALS_POSIX_TIMERS=TRUE
      -DKLU_INCLUDE_DIR=${_suitesparse_sources}/KLU/Include
      -DKLU_LIBRARY=${_suitesparse_ep_build}/KLU/libklu.a
      -DAMD_LIBRARY=${_suitesparse_ep_build}/AMD/libamd.a
      -DCOLAMD_LIBRARY=${_suitesparse_ep_build}/COLAMD/libcolamd.a
      -DBTF_LIBRARY=${_suitesparse_ep_build}/BTF/libbtf.a
      -DSUITESPARSECONFIG_LIBRARY=${_suitesparse_ep_build}/SuiteSparse_config/libsuitesparseconfig.a
    BUILD_COMMAND ${CMAKE_COMMAND} --build ${_sundials_ep_build} --parallel
      --target
      sundials_core_static
      sundials_kinsol_static sundials_idas_static sundials_cvode_static
      sundials_nvecserial_static sundials_sunmatrixdense_static
      sundials_sunmatrixsparse_static sundials_sunlinsoldense_static
      sundials_sunlinsolklu_static
      # The Krylov `-idaLS` solvers and the SUNNonlinearSolver implementations.
      # SUNDIALS bundles a copy of each into every integrator archive, so the
      # wasip1 runtime resolves them either way; an FMU links one side module per
      # solver library, and a symbol with no archive of its own has no group to
      # belong to.
      sundials_sunlinsolspgmr_static sundials_sunlinsolspbcgs_static
      sundials_sunlinsolsptfqmr_static
      sundials_sunnonlinsolnewton_static sundials_sunnonlinsolfixedpoint_static
    INSTALL_COMMAND ""
    BUILD_ALWAYS ON
    EXCLUDE_FROM_ALL ON)
  add_dependencies(rust_sundials_wasm rust_suitesparse_wasm)

  # RUST_SUNDIALS_WASM_DIR is the whole wasm solver hand-off: the archives the
  # wasip1 runtimes link statically and an FMU's PIC side module is linked from,
  # plus the generated headers. A CI stage with only this directory, not the
  # ExternalProject tree, can build every wasm artifact that needs them.
  add_custom_target(rust_sundials_collect
    COMMAND ${CMAKE_COMMAND} -E make_directory ${RUST_SUNDIALS_WASM_DIR}/lib
    COMMAND ${CMAKE_COMMAND} -E copy_directory
      ${_sundials_ep_build}/include ${RUST_SUNDIALS_WASM_DIR}/include
    # copy_if_different: build.rs keys the runtime blobs on these mtimes.
    COMMAND ${CMAKE_COMMAND} -E copy_if_different
      ${_suitesparse_ep_build}/KLU/libklu.a
      ${_suitesparse_ep_build}/AMD/libamd.a
      ${_suitesparse_ep_build}/COLAMD/libcolamd.a
      ${_suitesparse_ep_build}/BTF/libbtf.a
      ${_suitesparse_ep_build}/SuiteSparse_config/libsuitesparseconfig.a
      ${_sundials_ep_build}/src/sundials/libsundials_core.a
      ${_sundials_ep_build}/src/kinsol/libsundials_kinsol.a
      ${_sundials_ep_build}/src/idas/libsundials_idas.a
      ${_sundials_ep_build}/src/cvode/libsundials_cvode.a
      ${_sundials_ep_build}/src/nvector/serial/libsundials_nvecserial.a
      ${_sundials_ep_build}/src/sunmatrix/dense/libsundials_sunmatrixdense.a
      ${_sundials_ep_build}/src/sunmatrix/sparse/libsundials_sunmatrixsparse.a
      ${_sundials_ep_build}/src/sunlinsol/dense/libsundials_sunlinsoldense.a
      ${_sundials_ep_build}/src/sunlinsol/klu/libsundials_sunlinsolklu.a
      ${_sundials_ep_build}/src/sunlinsol/spgmr/libsundials_sunlinsolspgmr.a
      ${_sundials_ep_build}/src/sunlinsol/spbcgs/libsundials_sunlinsolspbcgs.a
      ${_sundials_ep_build}/src/sunlinsol/sptfqmr/libsundials_sunlinsolsptfqmr.a
      ${_sundials_ep_build}/src/sunnonlinsol/newton/libsundials_sunnonlinsolnewton.a
      ${_sundials_ep_build}/src/sunnonlinsol/fixedpoint/libsundials_sunnonlinsolfixedpoint.a
      ${_lis_ep_build}/liblis.a
      ${_primme_ep_build}/libprimme.a
      ${RUST_SUNDIALS_WASM_DIR}/lib/
    COMMENT "Rust: collecting SUNDIALS/KLU/Lis/PRIMME wasm archives + headers -> ${RUST_SUNDIALS_WASM_DIR}/"
    VERBATIM)
  add_dependencies(rust_sundials_collect rust_sundials_wasm rust_lis_wasm rust_primme_wasm)
endif()

# The host SUNDIALS and Ipopt archives are collected by
# SimulationRuntime/rust/native_solver_archives.cmake, which runs before this
# file so that libSimulationRuntimeRust gets them without a Rust omc.
get_property(RUST_SUNDIALS_NATIVE_DIR GLOBAL PROPERTY OMC_RUST_SUNDIALS_NATIVE_DIR)
get_property(RUST_SUNDIALS_NATIVE_INDEX_SIZE GLOBAL PROPERTY OMC_RUST_SUNDIALS_INDEX_SIZE)
get_property(RUST_IPOPT_NATIVE_DIR GLOBAL PROPERTY OMC_RUST_IPOPT_NATIVE_DIR)

# ---------------------------------------------------------------------------
# Preview1→preview2 reactor adapter (mandatory for FMI wasm FMU export).
# ---------------------------------------------------------------------------
if(RUST_OMC_PREBUILT_WASM_DIR)
  set(_wasi_p1_adapter ${RUST_OMC_PREBUILT_WASM_DIR}/wasi_snapshot_preview1.reactor.wasm)
else()
  set(_wasi_p1_adapter ${OM_DOWNLOADS_DIR}/wasi_snapshot_preview1.reactor.wasm)
endif()
if(NOT RUST_OMC_PREBUILT_WASM_DIR)
  omc_download(https://github.com/bytecodealliance/wasmtime/releases/download/v27.0.0/wasi_snapshot_preview1.reactor.wasm
               ${_wasi_p1_adapter} cf26d826c3b1b81faa86c5b6352a725fcf55c50a8806fdf58ba658f675971ff2 _wasi_p1_dl)
  if(_wasi_p1_dl)
    message(FATAL_ERROR "Failed to download the wasi preview1 adapter (${_wasi_p1_dl})")
  endif()
endif()

# ---------------------------------------------------------------------------
# CARGO_ENV: env vars forwarded to every cargo invocation.
# Prebuilt artifacts (PIC sysroot, sundials wasm) are passed as output paths
# so the cargo build.rs uses them rather than rebuilding.
# ---------------------------------------------------------------------------
# The revision this omc reports, tagged "rust" (SOURCE_REVISION_RUST, see
# cmake/omc_git_revision.cmake).
# file(GENERATE), not file(WRITE): it keeps the timestamp when the revision is
# unchanged, so reconfiguring alone rebuilds nothing.
set(RUST_OMC_REVISION_FILE ${CMAKE_CURRENT_BINARY_DIR}/omc-revision.txt)
file(GENERATE OUTPUT ${RUST_OMC_REVISION_FILE} CONTENT "${SOURCE_REVISION_RUST}\n")
list(APPEND CARGO_ENV
     "OMC_RT_LDFLAGS_GENERATED_CODE=${RT_LDFLAGS_GENERATED_CODE}"
     "OMC_RT_LDFLAGS_GENERATED_CODE_SIM=${RT_LDFLAGS_GENERATED_CODE_SIM}"
     "OMC_RT_LDFLAGS_GENERATED_CODE_SIM_RUST=${RT_LDFLAGS_GENERATED_CODE_SIM_RUST}"
     "OMC_RT_LDFLAGS_GENERATED_CODE_SOURCE_FMU=${RT_LDFLAGS_GENERATED_CODE_SOURCE_FMU}"
     "OMC_HDF5_LDFLAGS=${OMC_HDF5_LDFLAGS}"
     "OMC_FMILIB_LDFLAGS=${OMC_FMILIB_LDFLAGS}"
     # The runtime headers openmodelica_simulation_runtime's ABI test compiles;
     # `|`-separated, since a `;` would split the assignment into arguments.
     "OMC_SIMRT_INCLUDE_DIRS=${CMAKE_CURRENT_SOURCE_DIR}/../SimulationRuntime/c"
     # ModelicaExternalC C-Sources dir (the crate builds from a synced copy whose
     # relative path can't reach the real location).
     "OMC_EXTERNAL_C_SOURCES=${CMAKE_CURRENT_SOURCE_DIR}/../SimulationRuntime/ModelicaExternalC/C-Sources"
     # A *path*, not the revision itself: that in the environment would be part
     # of every rustc invocation and miss the whole compilation cache on each
     # commit. Only the leaf openmodelica_revision crate reads the file.
     "OMC_REVISION_FILE=${RUST_OMC_REVISION_FILE}"
     # Prebuilt PIC wasi-libc sysroot (with -fPIC libc.so) built by rust_wasi_pic_sysroot.
     "OMC_WASI_PIC_SYSROOT=${RUST_WASI_PIC_SYSROOT}"
    "OMC_WASI_CLANG=${_omc_wasi_clang}"
    "OMC_WASI_CLANG_FLAGS=${_wasi_link_flags}"
     "OMC_WASM_BUILTINS=${_wasi_builtins}"
     # Preview1 adapter for FMI wasm FMU export.
     "OMC_WASI_P1_ADAPTER=${_wasi_p1_adapter}")

# Native platforms an exported wasm FMU can also serve
# (`buildModelFMU(..., platforms={"wasm","win64"})`). omc embeds one loader
# library per platform, so each is a cross build of
# `openmodelica_fmi_ls_wasm_to_native` and needs that platform's C toolchain —
# cargo-xwin for the MSVC targets, cargo-zigbuild for Apple and non-host Linux.
# A named target that will not build fails the build (OMC_FMU_NATIVE_OPTIONAL=1
# makes the set best-effort). The host's own platform is always built and need
# not be listed.
set(RUST_OMC_FMU_NATIVE_TARGETS "" CACHE STRING
    "Extra rustc target triples to build FMU loader libraries for (comma-separated).")
if(RUST_OMC_FMU_NATIVE_TARGETS)
  list(APPEND CARGO_ENV "OMC_FMU_NATIVE_TARGETS=${RUST_OMC_FMU_NATIVE_TARGETS}")
endif()
# Loaders from a previous build, reused instead of cross-built again; whatever is
# missing is still built. Same hand-off as RUST_OMC_WASM_RUNTIME.
set(RUST_OMC_FMU_LOADERS "" CACHE PATH
    "Directory of prebuilt FMU loader libraries to reuse (empty = build them).")
if(RUST_OMC_FMU_LOADERS)
  list(APPEND CARGO_ENV "OMC_FMU_LOADERS_IN=${RUST_OMC_FMU_LOADERS}")
endif()
# zig ships no Apple frameworks, so an *-apple-darwin loader needs an SDK.
set(RUST_OMC_MACOS_SDK "" CACHE PATH
    "macOS SDK for the *-apple-darwin FMU loaders (MacOSX<version>.sdk).")
if(RUST_OMC_MACOS_SDK)
  list(APPEND CARGO_ENV "OMC_FMU_MACOS_SDK=${RUST_OMC_MACOS_SDK}")
endif()
# The libraries themselves are not linked into omc — a native one reads them from
# lib/omc/fmu-loaders, the browser one fetches them from the web bundle — so the
# build script drops them here for CMake to install.
set(RUST_FMU_LOADERS_DIR ${CMAKE_CURRENT_BINARY_DIR}/fmu-loaders)
list(APPEND CARGO_ENV "OMC_FMU_LOADERS_OUT=${RUST_FMU_LOADERS_DIR}")

if(RUST_OMC_ENABLE_SUNDIALS)
  list(APPEND CARGO_ENV "OMC_SUNDIALS_WASM_DIR=${RUST_SUNDIALS_WASM_DIR}")
  # Off leaves the omc cdylib without the wasm-jit sundials feature, so it does
  # not get the host archives either; libSimulationRuntimeRust still does.
  if(RUST_SUNDIALS_NATIVE_DIR)
    list(APPEND CARGO_ENV
         "OMC_SUNDIALS_NATIVE_DIR=${RUST_SUNDIALS_NATIVE_DIR}"
         "OMC_SUNDIALS_NATIVE_INDEX_SIZE=${RUST_SUNDIALS_NATIVE_INDEX_SIZE}")
  endif()
endif()

if(TARGET rust_ipopt_native_collect)
  list(APPEND CARGO_ENV "OMC_IPOPT_NATIVE_DIR=${RUST_IPOPT_NATIVE_DIR}")
endif()

# OMEncryption's interface for loading encrypted packages, with the SEMLA tool
# library and its OpenSSL (the `encryption` feature). OMEncryption is configured
# before OMCompiler.
if(OM_ENABLE_ENCRYPTION AND NOT OM_OMC_WASM)
  set(RUST_ENCRYPTION_NATIVE_DIR ${CMAKE_BINARY_DIR}/rust-encryption-native)
  add_custom_target(rust_encryption_native_collect
    COMMAND ${CMAKE_COMMAND} -E make_directory ${RUST_ENCRYPTION_NATIVE_DIR}/lib
    COMMAND ${CMAKE_COMMAND} -E copy $<TARGET_FILE:parse_encryption> $<TARGET_FILE:tool>
      $<TARGET_PROPERTY:ssl,IMPORTED_LOCATION> $<TARGET_PROPERTY:crypto,IMPORTED_LOCATION>
      ${RUST_ENCRYPTION_NATIVE_DIR}/lib/
    COMMENT "Rust: collecting the OMEncryption archives -> ${RUST_ENCRYPTION_NATIVE_DIR}/lib/"
    VERBATIM)
  add_dependencies(rust_encryption_native_collect parse_encryption tool)
  if(TARGET openssl)
    add_dependencies(rust_encryption_native_collect openssl)
  endif()
  list(APPEND CARGO_ENV "OMC_ENCRYPTION_NATIVE_DIR=${RUST_ENCRYPTION_NATIVE_DIR}")
endif()

# The two ends of the wasm blob hand-off (see RUST_OMC_PREBUILT_WASM_DIR): the
# build scripts take each blob from _IN when it is there, and copy every blob
# they produce to _OUT.
if(RUST_OMC_PREBUILT_WASM_DIR)
  list(APPEND CARGO_ENV "OMC_WASM_PREBUILT_IN=${RUST_OMC_PREBUILT_WASM_DIR}/blobs")
endif()
if(RUST_OMC_WASM_ARTIFACTS_OUT)
  list(APPEND CARGO_ENV "OMC_WASM_PREBUILT_OUT=${RUST_OMC_WASM_ARTIFACTS_OUT}/blobs")
endif()

# Where the build scripts leave the blobs omc loads at run time rather than links
# in -- 30 MB, identical on every platform. Installed below; an omc run out of the
# build tree finds this path compiled in (see openmodelica_wasm_jit::blobs).
set(RUST_OMC_WASM_BLOB_DIR ${CMAKE_CURRENT_BINARY_DIR}/wasm-blobs)
list(APPEND CARGO_ENV "OMC_WASM_BLOB_OUT=${RUST_OMC_WASM_BLOB_DIR}")

# The nested cargo builds of openmodelica_wasm_jit's build script go 150
# characters below its OUT_DIR, too deep for cl.exe and link.exe.
if(CMAKE_HOST_WIN32)
  list(APPEND CARGO_ENV "OMC_NESTED_TARGET_DIR=${CMAKE_BINARY_DIR}/rust-nested")
endif()

# Source paths (fallback for raw cargo builds without CMake).
if(EXISTS ${_wasi_libc_src}/CMakeLists.txt)
  list(APPEND CARGO_ENV "OMC_WASI_LIBC_SRC=${_wasi_libc_src}")
endif()

# ---------------------------------------------------------------------------
# wasm-opt, found once and used by the web target, the wasm-jit runtime and --
# through the cargo environment below -- openmodelica_wasm_jit's build script.
# ---------------------------------------------------------------------------
find_program(WASM_OPT_EXECUTABLE wasm-opt
             HINTS $ENV{CARGO_HOME}/bin $ENV{HOME}/.cargo/bin)
# wasm-opt -Oz on the 130+ MB debug/omc wasm takes many minutes and only shrinks
# the shipped bundle — skip it for dev iteration. Clearing the executable var makes
# every `if(WASM_OPT_EXECUTABLE)` site below fall through to the no-op branch.
option(RUST_OMC_WASM_OPT "Run wasm-opt -Oz on the produced wasm (slow; OFF for faster dev builds)" ON)
if(NOT RUST_OMC_WASM_OPT)
  set(WASM_OPT_EXECUTABLE "")
  message(STATUS "rust_omc: wasm-opt disabled (RUST_OMC_WASM_OPT=OFF)")
elseif(NOT WASM_OPT_EXECUTABLE)
  set(WASM_OPT_EXECUTABLE "")
endif()
# Older wasm-opt cannot parse the wasm-bindgen output (table.fill).
set(RUST_OMC_WASM_OPT_MIN_VERSION 120)
if(WASM_OPT_EXECUTABLE)
  execute_process(COMMAND ${WASM_OPT_EXECUTABLE} --version
                  OUTPUT_VARIABLE _wasm_opt_version_out ERROR_QUIET)
  string(REGEX MATCH "version ([0-9]+)" _wasm_opt_version_match "${_wasm_opt_version_out}")
  if(_wasm_opt_version_match AND CMAKE_MATCH_1 LESS RUST_OMC_WASM_OPT_MIN_VERSION)
    message(FATAL_ERROR
      "rust_omc: ${WASM_OPT_EXECUTABLE} is binaryen ${CMAKE_MATCH_1}, need "
      "${RUST_OMC_WASM_OPT_MIN_VERSION}+. Set -DWASM_OPT_EXECUTABLE or -DRUST_OMC_WASM_OPT=OFF.")
  endif()
endif()

# wasm-opt feature flags, shared by every wasm-opt invocation below. rustc/LLVM
# emit wasm32-unknown-unknown with these post-MVP features on, but the release
# `strip` drops the target_features custom section binaryen would auto-detect
# from — so it defaults to MVP and rejects the bulk-memory/sign-ext/etc. ops.
# Enable exactly the set rustc reports (`rustc --print cfg --target
# wasm32-unknown-unknown`), plus `simd`: faer's kernels are
# `#[target_feature(enable = "simd128")]`, so every module linking them carries
# v128 ops. Blindly enabling the rest could let wasm-opt emit instructions the
# JIT/browser consumers don't support.
set(WASM_OPT_FEATURES
    --enable-bulk-memory --enable-multivalue --enable-mutable-globals
    --enable-nontrapping-float-to-int --enable-reference-types --enable-sign-ext
    --enable-simd)

# The FMI3 adapters and the solver side modules are produced inside
# openmodelica_wasm_jit's build script rather than by a CMake command, so it runs
# wasm-opt itself. Every exported FMU links those modules and they are built once per
# omc build and stamped, so this is paid here instead of per export. Empty when
# binaryen is missing or RUST_OMC_WASM_OPT is OFF.
string(JOIN " " _wasm_opt_features ${WASM_OPT_FEATURES})
list(APPEND CARGO_ENV
     "OMC_WASM_OPT=${WASM_OPT_EXECUTABLE}"
     "OMC_WASM_OPT_FEATURES=${_wasm_opt_features}")

# Always via ${CARGO_BUILD} so target/ is never the in-source default.
set(CARGO_BUILD ${CARGO_ENV} ${CARGO_EXECUTABLE} build --target-dir ${RUST_TARGET_DIR})
# The build tools (mmtorust, susan, scripting_api_gen) always run on and target
# the host, so they use ${CARGO_BUILD} and live in target/<profile>/.
set(SUSAN_BIN   ${RUST_TARGET_DIR}/release/susan${RUST_HOST_EXE_SUFFIX})
set(MMTORUST_BIN ${RUST_TARGET_DIR}/release/mmtorust${RUST_HOST_EXE_SUFFIX})

# ${CARGO_BUILD_ARTIFACT}: the cargo invocation for the omc *artifacts* (cdylib,
# launcher, native GUI clients). Identical to ${CARGO_BUILD} for a native build;
# for a cross build (RUST_OMC_TARGET set) it is the cargo wrapper that can link
# for that platform, since neither target links with the host toolchain:
#   * *-windows-msvc: `cargo xwin build`, clang-cl + a cached MSVC CRT/SDK.
#   * *-apple-darwin: `cargo zigbuild`, zig's clang + the macOS SDK as sysroot
#     (zig ships no Apple frameworks, so SDKROOT is mandatory off a macOS host).
# Both are separate cargo subcommand binaries; require the one in use up front.
if(RUST_OMC_TARGET MATCHES "windows-msvc$")
  find_program(CARGO_XWIN_EXECUTABLE cargo-xwin REQUIRED
               HINTS $ENV{CARGO_HOME}/bin $ENV{HOME}/.cargo/bin)
  set(CARGO_BUILD_ARTIFACT ${CARGO_ENV} XWIN_ACCEPT_LICENSE=1
      ${CARGO_EXECUTABLE} xwin build --target ${RUST_OMC_TARGET} --target-dir ${RUST_TARGET_DIR})
elseif(RUST_OMC_TARGET MATCHES "apple-darwin$")
  find_program(CARGO_ZIGBUILD_EXECUTABLE cargo-zigbuild REQUIRED
               HINTS $ENV{CARGO_HOME}/bin $ENV{HOME}/.cargo/bin)
  # CMAKE_OSX_SYSROOT is what darwin-toolchain.cmake sets for the C/C++ half of
  # the same build, so the two agree on one SDK by default.
  if(CMAKE_OSX_SYSROOT)
    set(_rust_omc_sdkroot ${CMAKE_OSX_SYSROOT})
  else()
    set(_rust_omc_sdkroot ${RUST_OMC_MACOS_SDK})
  endif()
  if(NOT EXISTS ${_rust_omc_sdkroot}/System/Library/Frameworks)
    message(FATAL_ERROR "RUST_OMC_TARGET=${RUST_OMC_TARGET} needs an unpacked macOS SDK: '${_rust_omc_sdkroot}' has no System/Library/Frameworks. Pass -DRUST_OMC_MACOS_SDK=<MacOSX*.sdk> (or configure with .cmake/darwin-toolchain.cmake, which sets CMAKE_OSX_SYSROOT).")
  endif()
  set(CARGO_BUILD_ARTIFACT ${CARGO_ENV} SDKROOT=${_rust_omc_sdkroot}
      ${CARGO_EXECUTABLE} zigbuild --target ${RUST_OMC_TARGET} --target-dir ${RUST_TARGET_DIR})
elseif(RUST_OMC_TARGET MATCHES "linux-gnu$")
  # Another Linux architecture needs no cargo wrapper at all -- rustc links it
  # with the distribution's GNU cross gcc, which is also what the C/C++ half of
  # the build uses (linux-cross-toolchain.cmake). Only the linker has to be named:
  # cargo would otherwise invoke the host `cc`.
  string(TOUPPER ${RUST_OMC_TARGET} _rust_omc_target_env)
  string(REPLACE "-" "_" _rust_omc_target_env ${_rust_omc_target_env})
  # pkg-config has to be told this is a cross build and pointed at the target's
  # multiarch .pc files, or a -sys crate (openssl-sys, via curl) either refuses to
  # run at all or answers with the host's libraries.
  set(CARGO_BUILD_ARTIFACT ${CARGO_ENV}
      CARGO_TARGET_${_rust_omc_target_env}_LINKER=${CMAKE_C_COMPILER}
      PKG_CONFIG_ALLOW_CROSS=1
      PKG_CONFIG_LIBDIR=/usr/lib/${CMAKE_LIBRARY_ARCHITECTURE}/pkgconfig:/usr/share/pkgconfig
      ${CARGO_EXECUTABLE} build --target ${RUST_OMC_TARGET} --target-dir ${RUST_TARGET_DIR})
else()
  set(CARGO_BUILD_ARTIFACT ${CARGO_BUILD})
endif()

# ---------------------------------------------------------------------------
# ctest: run the workspace's cargo tests. The top-level CMakeLists already calls
# include(CTest)/enable_testing(), so this registers a CTest test and CI can do
# `cmake --build . && ctest`. The unit tests use the default dev profile (the
# cranelift backend, opt-level 0) — far faster to compile than the release
# artifacts — not RUST_OMC_PROFILE. --workspace covers every crate's tests. The
# test does not run codegen itself, so the omc targets must be built first (CTest
# has no build dependency on them) — the standard build-then-ctest order.
#
# `openmodelica` is excluded: it is the thin omc launcher, which links against
# libOpenModelicaCompiler.so of the *build's* profile. That library is only ever
# produced in RUST_OMC_PROFILE, so building the package's test target in the dev
# profile fails to link. It carries no tests of its own.
# ---------------------------------------------------------------------------
add_test(NAME rust_cargo_test
  COMMAND ${CARGO_ENV} ${CARGO_EXECUTABLE} test --target-dir ${RUST_TARGET_DIR}
          --workspace --exclude openmodelica
  WORKING_DIRECTORY ${RUST_OMC_DIR})

# ---------------------------------------------------------------------------
# wasm-jit runtime artifact (CI hand-off). The wasm-jit simCodeTarget embeds a
# precompiled linear-memory runtime (the openmodelica_codegen_wasm_jit_runtime
# crate, a standalone wasm32 cdylib) into the compiler via include_bytes!.
# Normally that crate's build.rs builds it on demand during *any* omc build
# (native or wasm); it never runs the wasm-opt binary on it.
#
# Two knobs let a multi-stage CI build it once, optimise it, and reuse it:
#   * rust_wasm_runtime (target): build the runtime crate for wasm32 and, if
#     binaryen is present, `wasm-opt -Oz` it, writing RUST_OMC_WASM_RUNTIME_OUT.
#     Stage 1 (a normal native Rust build) runs this and archives the output.
#   * RUST_OMC_WASM_RUNTIME (cache path): a prebuilt runtime.wasm to embed
#     instead of rebuilding. Stage 2 (the web build) sets it to stage 1's
#     artifact; it is forwarded as OMC_WASM_RUNTIME to the cargo build, which the
#     build.rs honours (skipping the rebuild). Empty = build it normally.
# ---------------------------------------------------------------------------

# Independent of RUST_OMC_WASM_OPT (which only gates omc.wasm -Oz): an -O0 OMEdit
# link does not run in the browser, so keep it ON even for PR builds.
option(OMEDIT_WASM_OPTIMIZE "Optimize OMEdit-qt.wasm at link (-O0 does not run in-browser; OFF only for dev)" ON)

# Split the slow Qt web pages (OMShell/OMNotebook/OMEdit-qt) into their own stage:
# OFF drops them from the web build, STANDALONE builds them off a prebuilt omc.
option(RUST_OMC_WEB_QT "Include the Qt web pages in the web build" ON)
option(RUST_OMC_WEB_QT_STANDALONE "Build the Qt web pages alone, reusing a prebuilt omc" OFF)
if(RUST_OMC_WEB_QT_STANDALONE)
  set(_qt_web_all "")  # built via --target in the standalone stage, not ALL
else()
  set(_qt_web_all ALL)
endif()
set(RUST_OMC_WASM_RUNTIME "" CACHE FILEPATH
    "Prebuilt wasm-jit runtime.wasm to embed (empty = build it). In CI stage 2, point at the rust_wasm_runtime artifact from stage 1.")
set(RUST_OMC_WASM_RUNTIME_OUT ${RUST_OMC_TARGET_DIR}/runtime.wasm CACHE PATH
    "Output path of the rust_wasm_runtime target (the built + wasm-opt'd wasm-jit runtime).")

set(_wasm_jit_runtime_dir ${RUST_OMC_DIR}/openmodelica_codegen_wasm_jit_runtime)
set(_wasm_jit_runtime_target_dir ${RUST_OMC_TARGET_DIR}/wasm-jit-runtime)
set(_wasm_jit_runtime_wasm
    ${_wasm_jit_runtime_target_dir}/wasm32-unknown-unknown/release/openmodelica_codegen_wasm_jit_runtime.wasm)
if(WASM_OPT_EXECUTABLE)
  set(_wasm_jit_runtime_opt COMMAND ${WASM_OPT_EXECUTABLE} -Oz ${WASM_OPT_FEATURES}
      ${RUST_OMC_WASM_RUNTIME_OUT} -o ${RUST_OMC_WASM_RUNTIME_OUT})
else()
  set(_wasm_jit_runtime_opt "")
endif()
# Standalone [workspace] crate, so build it directly (no codegen dependency); its
# own target-dir keeps it from contending with the main build's lock.
add_custom_target(rust_wasm_runtime
  WORKING_DIRECTORY ${_wasm_jit_runtime_dir}
  ${OMC_JOB_SERVER_AWARE}
  COMMAND ${CARGO_ENV} ${CARGO_EXECUTABLE} build --release
          --target wasm32-unknown-unknown --target-dir ${_wasm_jit_runtime_target_dir}
  COMMAND ${CMAKE_COMMAND} -E copy ${_wasm_jit_runtime_wasm} ${RUST_OMC_WASM_RUNTIME_OUT}
  ${_wasm_jit_runtime_opt}
  COMMENT "Rust: building + optimising the wasm-jit runtime -> ${RUST_OMC_WASM_RUNTIME_OUT}"
  VERBATIM)
add_dependencies(rust_wasm_runtime rust_src_sync)

# ---------------------------------------------------------------------------
# Autoconf.mo is a generated compiler source (configure_file from
# Autoconf.mo.in; the actual generation is in Compiler/CMakeLists.txt, which has
# the substitution vars). It is written to the BUILD tree, not Compiler/Util —
# an in-source Compiler/Util/Autoconf.mo collides with a parallel autotools build
# of the same checkout. The two mmtorust source lists (the full
# rust_compilerSources.txt built in omc_rust_setup_codegen, and the susan subset
# below) reference the in-source Util/Autoconf.mo, so each redirects that one
# entry to RUST_AUTOCONF_MO. mmtorust routes classes to crates by their
# `__OpenModelica_Interface` annotation, not the file path, so the build-tree
# location is transparent.
# ---------------------------------------------------------------------------
set(RUST_AUTOCONF_MO ${CMAKE_CURRENT_BINARY_DIR}/generated-mo/Autoconf.mo
    CACHE INTERNAL "Build-tree Autoconf.mo (generated out of the source tree).")

# Build-tree copy of susanSources.txt: redirect the Autoconf.mo entry to
# RUST_AUTOCONF_MO and resolve the other ../-relative entries to absolute source
# paths (mmtorust now runs in the per-build copy, so ../ no longer reaches them).
# file(READ)+string(REPLACE), not file(STRINGS): the latter splits lines on the
# header's em-dash. copy_if_different keeps the mtime stable across reconfigures.
set(RUST_SUSAN_SOURCES ${CMAKE_CURRENT_BINARY_DIR}/rust_susanSources.txt)
file(READ ${RUST_OMC_SRC_DIR}/susanSources.txt _susan_content)
string(REPLACE "../Util/Autoconf.mo" "${RUST_AUTOCONF_MO}" _susan_content "${_susan_content}")
string(REPLACE "../" "${CMAKE_CURRENT_SOURCE_DIR}/" _susan_content "${_susan_content}")
file(WRITE ${RUST_SUSAN_SOURCES}.tmp "${_susan_content}")
execute_process(COMMAND ${CMAKE_COMMAND} -E copy_if_different
                ${RUST_SUSAN_SOURCES}.tmp ${RUST_SUSAN_SOURCES})

# ---------------------------------------------------------------------------
# Step 1+2: build mmtorust (release), transpile the Susan subset, build susan.
# A stamp file marks completion; cargo itself handles incremental rebuilds, so
# the command is a fast no-op when only some of its inputs changed.
#
# The stamp has to name those inputs: a stamp rule with no DEPENDS is up to date
# the moment the file exists, so the rule never runs a second time and every
# later build compiles the templates with the `susan` of the first one.
# ---------------------------------------------------------------------------
file(GLOB_RECURSE SUSAN_TOOL_SOURCES CONFIGURE_DEPENDS ${RUST_OMC_DIR}/mmtorust/src/*.rs)
file(GLOB SUSAN_INDEX_SOURCES CONFIGURE_DEPENDS ${RUST_OMC_DIR}/openmodelica_susan_index/src/*.rs)
list(APPEND SUSAN_TOOL_SOURCES
     ${RUST_OMC_DIR}/mmtorust/Cargo.toml
     ${RUST_OMC_DIR}/openmodelica_susan/Cargo.toml
     ${RUST_OMC_DIR}/openmodelica_susan/src/main.rs
     ${RUST_OMC_DIR}/openmodelica_susan/src/rust_backend.rs
     ${RUST_OMC_DIR}/openmodelica_susan_index/Cargo.toml
     ${SUSAN_INDEX_SOURCES})
# The subset's *.mo: the rest of openmodelica_susan/src is transpiled from them.
file(STRINGS ${RUST_SUSAN_SOURCES} SUSAN_SUBSET_MO REGEX "\\.mo$")
set(SUSAN_STAMP ${CMAKE_CURRENT_BINARY_DIR}/rust_susan.stamp)
add_custom_command(
  OUTPUT ${SUSAN_STAMP}
  WORKING_DIRECTORY ${RUST_OMC_DIR}
  # Hand make's -jN jobserver tokens to cargo (needs CMake >= 3.28).
  ${OMC_JOB_SERVER_AWARE}
  # Build tools always in release.
  COMMAND ${CARGO_BUILD} --release -p mmtorust
  # `--sources <susan subset>` is exactly what the `susan` subcommand does (it
  # only picks that default list); pass the build-tree list so Autoconf.mo
  # resolves to its build-tree copy rather than the in-source path.
  COMMAND ${MMTORUST_BIN} --sources ${RUST_SUSAN_SOURCES}
  COMMAND ${CARGO_BUILD} --release -p openmodelica_susan -p openmodelica_susan_index --bin susan --bin susan-index
  COMMAND ${CMAKE_COMMAND} -E touch ${SUSAN_STAMP}
  DEPENDS ${SUSAN_TOOL_SOURCES} ${SUSAN_SUBSET_MO} ${RUST_SUSAN_SOURCES}
  COMMENT "Rust: building mmtorust + Susan template compiler (release)"
  VERBATIM)
add_custom_target(rust_susan DEPENDS ${SUSAN_STAMP})
add_dependencies(rust_susan rust_src_sync)

# The template rules (omc_add_template_target) invoke ${OMC_EXE} on each *.tpl;
# point it at susan and make each *.mo rule depend on rust_susan via
# TPL_EXTRA_DEPENDS (consumed by the macro).
set(OMC_EXE ${SUSAN_BIN})
set(TPL_EXTRA_DEPENDS ${SUSAN_STAMP})

# ---------------------------------------------------------------------------
# Step 4: full transpile. Depends on every template-generated *.mo
# (TPL_OUTPUT_MO_FILES, populated by template_compilation.cmake) plus the
# scripting-API .mo (generated below by the standalone scripting_api_gen tool).
# ---------------------------------------------------------------------------
function(omc_rust_setup_codegen)
  # The source list of meta_modelica_source_list.cmake, written to a file for
  # `mmtorust --sources`. Absolute paths are fine; mmtorust writes its output
  # relative to its working directory (the crate tree).
  set(RUST_SOURCES_FILE ${CMAKE_CURRENT_BINARY_DIR}/rust_compilerSources.txt)
  set(_rust_src_content "# Generated by rust_omc.cmake from meta_modelica_source_list.cmake.\n# Do not edit by hand — the canonical list is the CMake one.\n")
  # Also collect the .mo files as codegen dependencies (RUST_MO_SOURCES): the
  # transpile must re-run when any hand-written source changes, not only when the
  # list file / templates change (else editing e.g. CevalScriptBackend.mo is a
  # silent no-op — cargo sees unchanged .rs and does nothing).
  set(RUST_MO_SOURCES "")
  foreach(_f ${OMC_MM_ALWAYS_SOURCES} ${OMC_MM_BACKEND_SOURCES})
    # Redirect the in-source Util/Autoconf.mo to the build-tree copy (see
    # RUST_AUTOCONF_MO above); it isn't generated into Compiler/Util.
    if(_f MATCHES "Util/Autoconf\\.mo$")
      string(APPEND _rust_src_content "${RUST_AUTOCONF_MO}\n")
      list(APPEND RUST_MO_SOURCES ${RUST_AUTOCONF_MO})
    else()
      string(APPEND _rust_src_content "${_f}\n")
      list(APPEND RUST_MO_SOURCES ${_f})
    endif()
  endforeach()
  # copy_if_different so the mtime (which rust_codegen DEPENDS on) only moves on
  # a real change — a plain file(WRITE) would rewrite it every reconfigure.
  file(WRITE ${RUST_SOURCES_FILE}.tmp "${_rust_src_content}")
  execute_process(COMMAND ${CMAKE_COMMAND} -E copy_if_different
                  ${RUST_SOURCES_FILE}.tmp ${RUST_SOURCES_FILE})

  # -------------------------------------------------------------------------
  # Generate Script/OpenModelicaScriptingAPI.mo (the typed thin wrappers around
  # the interactive API) WITHOUT a built omc: omc links
  # libOpenModelicaCompiler.so, whose openmodelica_scripting_qt crate is
  # mmtorust-generated *from this .mo*. The standalone `scripting_api_gen` tool
  # depends only on the hand-written parser crate (openmodelica_ast, not
  # generated), so it builds and runs with no prior codegen. It parses the
  # OpenModelica.Scripting package out of NFFrontEnd/NFModelicaBuiltin.mo and emits
  # the .mo directly (no Tpl, no Lookup). The Qt .cpp/.h are emitted later by
  # mmtorust (emit_scripting_api_qt).
  #
  # DEPENDS on NFModelicaBuiltin.mo so the API is regenerated whenever the builtin
  # OpenModelica.Scripting package changes, and on the generator's own source.
  set(SCRIPTING_API_MO ${CMAKE_CURRENT_SOURCE_DIR}/Script/OpenModelicaScriptingAPI.mo)
  set(MODELICA_BUILTIN_MO ${CMAKE_CURRENT_SOURCE_DIR}/NFFrontEnd/NFModelicaBuiltin.mo)
  add_custom_command(
    OUTPUT ${SCRIPTING_API_MO}
    WORKING_DIRECTORY ${RUST_OMC_DIR}
    ${OMC_JOB_SERVER_AWARE}
    COMMAND ${CARGO_BUILD} --release -p openmodelica_scripting_api_gen
    COMMAND ${RUST_TARGET_DIR}/release/scripting_api_gen${RUST_HOST_EXE_SUFFIX} ${MODELICA_BUILTIN_MO} ${SCRIPTING_API_MO}
    DEPENDS ${MODELICA_BUILTIN_MO}
            ${RUST_OMC_DIR}/openmodelica_scripting_api_gen/src/main.rs
    COMMENT "Rust: generating OpenModelicaScriptingAPI.mo from NFModelicaBuiltin.mo (no omc)"
    VERBATIM)
  add_custom_target(rust_scripting_api DEPENDS ${SCRIPTING_API_MO})
  add_dependencies(rust_scripting_api rust_src_sync)

  # mmtorust emits OMEdit's C++ Qt scripting-API here (build tree); OMEditLIB reads it.
  set(OMC_SCRIPTING_API_QT_DIR ${CMAKE_CURRENT_BINARY_DIR}/scripting-api-qt
      CACHE INTERNAL "Generated OpenModelicaScriptingAPIQt C++ sources (build tree)")

  set(CODEGEN_STAMP ${CMAKE_CURRENT_BINARY_DIR}/rust_codegen.stamp)
  # The generated *.rs depend on how mmtorust lowers, not only on the *.mo it
  # lowers; without these a transpiler change leaves stale *.rs in place.
  file(GLOB_RECURSE MMTORUST_SOURCES CONFIGURE_DEPENDS
       ${RUST_OMC_DIR}/mmtorust/src/*.rs)
  list(APPEND MMTORUST_SOURCES ${RUST_OMC_DIR}/mmtorust/Cargo.toml)
  # A `<Package>.handwritten.rs` decides which of its package's items are generated.
  file(GLOB MMTORUST_HANDWRITTEN CONFIGURE_DEPENDS ${RUST_OMC_SRC_DIR}/*/src/*.handwritten.rs)
  list(APPEND MMTORUST_SOURCES ${MMTORUST_HANDWRITTEN})
  if(RUST_OMC_PREBUILT_GENERATED_SRC)
    # Stamp completion with no dependency on the transpile chain, so mmtorust /
    # susan / the templates are never built; the .rs are already in the tree.
    # Everything below still applies: a CI stage handed the generated sources
    # builds the very same artifacts from them, it just does not transpile.
    add_custom_command(
      OUTPUT ${CODEGEN_STAMP}
      COMMAND ${CMAKE_COMMAND} -E touch ${CODEGEN_STAMP}
      COMMENT "Rust: reusing prebuilt generated sources (RUST_OMC_PREBUILT_GENERATED_SRC)"
      VERBATIM)
  else()
  # Susan writes the templates' *.rs against what susan-index extracts from the
  # Rust mmtorust just wrote; mmtorust only compiles their callers (it still
  # reads the templates' *.mo for their signatures).
  file(GLOB SUSAN_INTERFACES CONFIGURE_DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/Template/*TV.mo)
  set(SUSAN_IFACE_DIR ${CMAKE_CURRENT_BINARY_DIR}/susan-interfaces)
  set(SUSAN_RUST_PACKAGES)
  set(SUSAN_RUST_COMMANDS)
  foreach(_mo ${TPL_OUTPUT_MO_FILES})
    get_filename_component(_dir ${_mo} DIRECTORY)
    get_filename_component(_sub ${_dir} NAME)
    if(_sub STREQUAL "Template")
      get_filename_component(_pkg ${_mo} NAME_WE)
      list(APPEND SUSAN_RUST_PACKAGES ${_pkg})
      list(APPEND SUSAN_RUST_COMMANDS COMMAND ${CMAKE_COMMAND} -E chdir ${CMAKE_CURRENT_SOURCE_DIR}/Template
           ${SUSAN_BIN} --tplOutputDir=${RUST_OMC_DIR} --tplInterfaceDir=${SUSAN_IFACE_DIR}
           --tplRustIndex=${SUSAN_IFACE_DIR}/susan-index.json ${_pkg}.tpl)
    endif()
  endforeach()
  string(REPLACE ";" "," SUSAN_RUST_LIST "${SUSAN_RUST_PACKAGES}")
  # Strip unused `import X;` from the Susan-generated *.mo before transpiling:
  # mmtorust lowers every import to a `use crate::X`, so an unused import
  # becomes a `use` of a crate the target does not depend on. CI runs
  # the same script over the hand-written sources. It exits non-zero when it
  # removes something, so `|| true` keeps the build going. Skipped on Windows,
  # where `bash` is at best the WSL launcher.
  if(CMAKE_HOST_WIN32)
    set(_find_unused_import "")
  else()
    set(_find_unused_import COMMAND bash -c "\"$0\" \"$@\" || true"
        ${CMAKE_CURRENT_SOURCE_DIR}/.cmake/find-unused-import.sh ${TPL_OUTPUT_MO_FILES})
  endif()
  add_custom_command(
    OUTPUT ${CODEGEN_STAMP}
    WORKING_DIRECTORY ${RUST_OMC_DIR}
    ${OMC_JOB_SERVER_AWARE}
    COMMAND ${CARGO_BUILD} --release -p mmtorust
    ${_find_unused_import}
    COMMAND ${CMAKE_COMMAND} -E env OMC_SCRIPTING_API_QT_OUT=${OMC_SCRIPTING_API_QT_DIR}
            MMTORUST_SUSAN_RUST=${SUSAN_RUST_LIST}
            ${MMTORUST_BIN} --sources ${RUST_SOURCES_FILE}
    COMMAND ${RUST_TARGET_DIR}/release/susan-index${RUST_HOST_EXE_SUFFIX} --rust-src ${RUST_OMC_DIR} --out-dir ${SUSAN_IFACE_DIR}
            --report ${SUSAN_IFACE_DIR}/report.txt ${SUSAN_INTERFACES}
    ${SUSAN_RUST_COMMANDS}
    COMMAND ${CMAKE_COMMAND} -E touch ${CODEGEN_STAMP}
    DEPENDS ${TPL_OUTPUT_MO_FILES} ${SUSAN_STAMP} ${RUST_SOURCES_FILE} ${SUSAN_INTERFACES}
            ${CMAKE_CURRENT_SOURCE_DIR}/Script/OpenModelicaScriptingAPI.mo
            ${RUST_MO_SOURCES} ${MMTORUST_SOURCES}
    # mmtorust also emits OMEdit's C++ scripting-API here (see
    # OMC_SCRIPTING_API_QT_OUT above); OMEditLIB compiles it. Without listing
    # them, Ninja sees the sources with no producing rule and fails the plan
    # phase ("missing and no known rule to make it") in a single-shot build.
    BYPRODUCTS ${OMC_SCRIPTING_API_QT_DIR}/OpenModelicaScriptingAPIQt.cpp
               ${OMC_SCRIPTING_API_QT_DIR}/OpenModelicaScriptingAPIQt.h
    COMMENT "Rust: transpiling all MetaModelica sources (mmtorust --sources <cmake list>)"
    VERBATIM)
  endif()
  add_custom_target(rust_codegen DEPENDS ${CODEGEN_STAMP})
  add_dependencies(rust_codegen rust_src_sync)

  # -------------------------------------------------------------------------
  # rust_wasm_artifacts: produce everything a RUST_OMC_PREBUILT_WASM_DIR build
  # expects, so one CI stage can build the wasm half once for all the others.
  # Building openmodelica_wasm_jit alone runs the build script that produces the
  # blobs and the FMU loaders, and it depends only on the hand-written crates --
  # not on the transpiled compiler, which is what every target stage compiles
  # for itself.
  # -------------------------------------------------------------------------
  if(RUST_OMC_WASM_ARTIFACTS_OUT)
    set(_wasm_out ${RUST_OMC_WASM_ARTIFACTS_OUT})
    set(_wasm_collect
        # The wasm-opt'd runtime over the unoptimised one the build script wrote.
        COMMAND ${CMAKE_COMMAND} -E make_directory ${_wasm_out}/blobs
        COMMAND ${CMAKE_COMMAND} -E copy ${RUST_OMC_WASM_RUNTIME_OUT} ${_wasm_out}/blobs/runtime.wasm
        COMMAND ${CMAKE_COMMAND} -E copy ${_wasi_p1_adapter} ${_wasm_out}/wasi_snapshot_preview1.reactor.wasm
        COMMAND ${CMAKE_COMMAND} -E copy_directory ${RUST_WASI_PIC_SYSROOT} ${_wasm_out}/wasi-pic-sysroot)
    set(_wasm_collect_deps rust_codegen rust_wasm_runtime rust_wasi_pic_sysroot)
    # openmodelica_wasm_jit is a host build: its solver crates link these.
    foreach(_native_collect rust_sundials_native_collect rust_ipopt_native_collect)
      if(TARGET ${_native_collect})
        list(APPEND _wasm_collect_deps ${_native_collect})
      endif()
    endforeach()
    if(RUST_OMC_ENABLE_SUNDIALS)
      list(APPEND _wasm_collect COMMAND ${CMAKE_COMMAND} -E copy_directory
           ${RUST_SUNDIALS_WASM_DIR} ${_wasm_out}/sundials-wasm)
      list(APPEND _wasm_collect_deps rust_sundials_collect)
    endif()
    add_custom_target(rust_wasm_artifacts
      WORKING_DIRECTORY ${RUST_OMC_DIR}
      ${OMC_JOB_SERVER_AWARE}
      COMMAND ${CARGO_BUILD} --release -p openmodelica_wasm_jit
      ${_wasm_collect}
      COMMENT "Rust: building the wasm artifacts -> ${_wasm_out}/"
      VERBATIM)
    add_dependencies(rust_wasm_artifacts ${_wasm_collect_deps})
  endif()

  # The native omc artifacts (and their install rules) are pointless for the
  # wasm/web target — it ships a single .wasm bundle, not the cdylib + launcher —
  # so in wasm mode they are not defined at all, leaving `make all` to build only
  # the wasm bundle (omc_rust_setup_wasm). The codegen above is still needed: the
  # wasm crate is built from the same generated .rs.
  if(NOT OM_OMC_WASM)
  # -------------------------------------------------------------------------
  # Code-generation target features for the cdylib (forwarded to
  # openmodelica_backend_main). mmtorust gates every reference to a disabled
  # target crate (the dispatch bails/panics), so a dropped target is neither
  # compiled nor linked. The native default set is C, C++ and FMU:
  #   * `cpp` is dropped when the C++ simulation runtime is not built
  #     (OM_OMC_ENABLE_CPP_RUNTIME=OFF) — there is nothing for the generated
  #     C++ sources to compile against.
  #   * `scripting_api` (the generated OMEdit C-ABI) is added when
  #     RUST_OMC_SCRIPTING_API is set (defaults to OM_ENABLE_GUI_CLIENTS), since
  #     OMEdit links those #[no_mangle] symbols out of this cdylib. A split CI can
  #     force it ON to ship those symbols even with the GUI subdirs OFF.
  # `--no-default-features` lets the list below be authoritative (the wasm-jit
  # target is always present and is not a feature). codegen_fmu_c is the FMU C
  # export; it implies codegen_fmu (the modelDescription.xml templates) and
  # codegen_c in the crate's feature table.
  set(_rust_omc_features codegen_c codegen_fmu_c)
  if(OM_OMC_ENABLE_CPP_RUNTIME)
    list(APPEND _rust_omc_features cpp)
  endif()
  if(RUST_OMC_SCRIPTING_API)
    list(APPEND _rust_omc_features scripting_api)
  endif()
  if(TARGET rust_encryption_native_collect)
    list(APPEND _rust_omc_features encryption)
  endif()
  # Run the wasm-jit simulations on wasmer rather than wasmtime: the web target's
  # own host code (`sim_runtime_wasmer.rs`, the ModelicaExternalC side module),
  # which is otherwise reachable only from a browser.
  option(RUST_OMC_ENGINE_WASMER "Build the native omc with the wasmer wasm-jit host (the web target's) instead of wasmtime." OFF)
  if(RUST_OMC_ENGINE_WASMER)
    list(APPEND _rust_omc_features engine-wasmer)
  endif()
  # Link the web's in-wasm driver and solvers into the native runtime as well, so
  # OMC_WASM_INWASM_DRIVER=1 and OMC_WASM_HOST_LIN_SOLVE=0 can run the web's path.
  option(RUST_OMC_WASM_INWASM_DRIVER "Build the native wasm-jit runtime with the web's in-wasm driver and solvers." OFF)
  if(RUST_OMC_WASM_INWASM_DRIVER)
    list(APPEND _rust_omc_features openmodelica_wasm_jit/inwasm_driver)
  endif()
  # --no-default-features makes sundials off by default; enable it only when
  # the wasm cross-compile is enabled.
  if(RUST_OMC_ENABLE_SUNDIALS)
    list(APPEND _rust_omc_features openmodelica_codegen_wasm_jit/sundials)
  endif()
  # Cross builds keep the system allocator: mimalloc compiles C sources.
  if(RUST_OMC_TARGET STREQUAL "")
    set(_rust_omc_allocator_default "mimalloc")
  else()
    set(_rust_omc_allocator_default "system")
  endif()
  set(RUST_OMC_ALLOCATOR "${_rust_omc_allocator_default}"
      CACHE STRING "Global allocator for the Rust omc: system, mimalloc or jemalloc.")
  set_property(CACHE RUST_OMC_ALLOCATOR PROPERTY STRINGS system mimalloc jemalloc)
  if(NOT RUST_OMC_ALLOCATOR STREQUAL "system")
    list(APPEND _rust_omc_features ${RUST_OMC_ALLOCATOR})
  endif()
  list(JOIN _rust_omc_features "," _rust_omc_features_csv)
  set(RUST_OMC_CDYLIB_FEATURES --no-default-features --features ${_rust_omc_features_csv})

  # -------------------------------------------------------------------------
  # Step 5: build the omc artifacts with the selected profile. Both are part of
  # `all` (ALL) so a plain `make` produces them and `make install` can stage
  # them. rust_libopenmodelica builds the
  # target/<profile>/libOpenModelicaCompiler.so that gets installed; rust_omc
  # builds the thin launcher, which links that same .so as an external prebuilt
  # library (its build.rs finds it in the profile dir), so it must be built
  # after — hence rust_omc's DEPENDS on rust_libopenmodelica.
  # -------------------------------------------------------------------------
  set(_rust_omc_cdylib ${RUST_TARGET_DIR}/${RUST_OMC_ARTIFACT_SUBDIR}/${RUST_OMC_CDYLIB_NAME})
  if(RUST_OMC_TARGET_WINDOWS)
    list(APPEND _rust_omc_cdylib ${_rust_omc_cdylib}.lib)
  endif()
  add_custom_target(rust_libopenmodelica ALL
    WORKING_DIRECTORY ${RUST_OMC_DIR}
    ${OMC_JOB_SERVER_AWARE}
    COMMAND ${CARGO_BUILD_ARTIFACT} ${RUST_OMC_PROFILE_FLAG} ${RUST_OMC_TIMINGS_FLAG} ${RUST_OMC_CDYLIB_FEATURES} -p libopenmodelica_compiler
    # Declares THIS target as the producer of the cdylib and, on Windows, its
    # import library (consumed via the IMPORTED OpenModelicaCompiler target).
    # Enough for Ninja, which tracks byproducts globally; the cross-directory
    # build order for the Unix Makefiles generator is the add_dependencies in
    # omc_rust_setup_omedit.
    BYPRODUCTS ${_rust_omc_cdylib}
    DEPENDS rust_codegen rust_wasi_pic_sysroot
    COMMENT "Rust: building ${RUST_OMC_CDYLIB_NAME} (${RUST_OMC_PROFILE})"
    VERBATIM)
  if(RUST_OMC_ENABLE_SUNDIALS)
    add_dependencies(rust_libopenmodelica rust_sundials_collect)
    if(TARGET rust_sundials_native_collect)
      add_dependencies(rust_libopenmodelica rust_sundials_native_collect)
    endif()
  endif()
  if(TARGET rust_ipopt_native_collect)
    add_dependencies(rust_libopenmodelica rust_ipopt_native_collect)
  endif()
  if(TARGET rust_encryption_native_collect)
    add_dependencies(rust_libopenmodelica rust_encryption_native_collect)
  endif()

  if(RUST_OMC_TARGET_LINUX)
    set(_omc_launcher_features --features gendoc)
  else()
    set(_omc_launcher_features "")
  endif()
  add_custom_target(rust_omc ALL
    WORKING_DIRECTORY ${RUST_OMC_DIR}
    ${OMC_JOB_SERVER_AWARE}
    COMMAND ${CARGO_BUILD_ARTIFACT} ${RUST_OMC_PROFILE_FLAG} ${RUST_OMC_TIMINGS_FLAG} -p openmodelica ${_omc_launcher_features}
    DEPENDS rust_codegen rust_libopenmodelica
    COMMENT "Rust: building omc (cargo build -p openmodelica, ${RUST_OMC_PROFILE})"
    VERBATIM)

  # libOMCDLL (omcCAPI/include/OMC.h), linked against the cdylib like the
  # launcher. After rust_omc: concurrent cargo-xwin runs race on the clang-cl wrapper.
  add_custom_target(rust_omcdll ALL
    WORKING_DIRECTORY ${RUST_OMC_DIR}
    ${OMC_JOB_SERVER_AWARE}
    COMMAND ${CARGO_BUILD_ARTIFACT} ${RUST_OMC_PROFILE_FLAG} -p omc_capi
    DEPENDS rust_omc
    COMMENT "Rust: building libOMCDLL (${RUST_OMC_PROFILE})"
    VERBATIM)

  # -------------------------------------------------------------------------
  # Install into the standard layout: the omc launcher → bin/, the cdylib →
  # ${CMAKE_INSTALL_LIBDIR} (lib/<triple>/omc, next to the simulation-runtime
  # libs installed by OMCompiler/SimulationRuntime under the same `omc`
  # component), and the *Builtin.mo files → lib/omc/. The launcher's rpath
  # ($ORIGIN/../lib/<triple>/omc) then resolves both the cdylib and the dlopened
  # runtime libs. Build the targets first: `make && make install`.
  # -------------------------------------------------------------------------
  set(RUST_OMC_ARTIFACT_DIR ${RUST_TARGET_DIR}/${RUST_OMC_ARTIFACT_SUBDIR})
  if(CMAKE_VERSION VERSION_GREATER_EQUAL "4.5")
    install(PROGRAMS ${RUST_OMC_ARTIFACT_DIR}/openmodelica${RUST_OMC_EXE_SUFFIX}
            DESTINATION ${CMAKE_INSTALL_BINDIR} RENAME omc${RUST_OMC_EXE_SUFFIX} COMPONENT omc
            BUILD_DEPENDS rust_omc)
  else()
    install(PROGRAMS ${RUST_OMC_ARTIFACT_DIR}/openmodelica${RUST_OMC_EXE_SUFFIX}
            DESTINATION ${CMAKE_INSTALL_BINDIR} RENAME omc${RUST_OMC_EXE_SUFFIX} COMPONENT omc)
  endif()
  if(RUST_OMC_TARGET_LINUX)
    if(CMAKE_VERSION VERSION_GREATER_EQUAL "4.5")
      install(PROGRAMS ${RUST_OMC_ARTIFACT_DIR}/openmodelica-gendoc
              DESTINATION ${CMAKE_INSTALL_BINDIR} RENAME omgendoc COMPONENT omc
              BUILD_DEPENDS rust_omc)
    else()
      install(PROGRAMS ${RUST_OMC_ARTIFACT_DIR}/openmodelica-gendoc
              DESTINATION ${CMAKE_INSTALL_BINDIR} RENAME omgendoc COMPONENT omc)
    endif()
  endif()
  # Windows resolves a DLL from the executable's directory, so the cdylib is
  # installed next to omc.exe in bin/; unix puts the .so under lib/<triple>/omc
  # (next to the simulation-runtime libs) where the launcher's rpath finds it.
  if(RUST_OMC_TARGET_WINDOWS)
    set(_rust_omc_dll_dir ${CMAKE_INSTALL_BINDIR})
  else()
    set(_rust_omc_dll_dir ${CMAKE_INSTALL_LIBDIR})
  endif()
  if(CMAKE_VERSION VERSION_GREATER_EQUAL "4.5")
    install(PROGRAMS ${RUST_OMC_ARTIFACT_DIR}/${RUST_OMC_CDYLIB_NAME}
            DESTINATION ${_rust_omc_dll_dir} COMPONENT omc
            BUILD_DEPENDS rust_libopenmodelica)
  else()
    install(PROGRAMS ${RUST_OMC_ARTIFACT_DIR}/${RUST_OMC_CDYLIB_NAME}
            DESTINATION ${_rust_omc_dll_dir} COMPONENT omc)
  endif()

  # cargo names the omc_capi cdylib like the compiler's: libOMCDLL.dll, and
  # liblibOMCDLL.so/.dylib, which installs without the extra lib.
  string(REPLACE OpenModelicaCompiler libOMCDLL _omcdll ${RUST_OMC_CDYLIB_NAME})
  if(RUST_OMC_TARGET_WINDOWS)
    set(_omcdll_installed ${_omcdll})
    if(CMAKE_VERSION VERSION_GREATER_EQUAL "4.5")
      install(PROGRAMS ${RUST_OMC_ARTIFACT_DIR}/${_omcdll}
              DESTINATION ${CMAKE_INSTALL_BINDIR} COMPONENT omc
              BUILD_DEPENDS rust_omcdll)
      install(FILES ${RUST_OMC_ARTIFACT_DIR}/${_omcdll}.lib
              DESTINATION ${CMAKE_INSTALL_LIBDIR} RENAME libOMCDLL.lib COMPONENT omc
              BUILD_DEPENDS rust_omcdll)
    else()
      install(PROGRAMS ${RUST_OMC_ARTIFACT_DIR}/${_omcdll}
              DESTINATION ${CMAKE_INSTALL_BINDIR} COMPONENT omc)
      install(FILES ${RUST_OMC_ARTIFACT_DIR}/${_omcdll}.lib
              DESTINATION ${CMAKE_INSTALL_LIBDIR} RENAME libOMCDLL.lib COMPONENT omc)
    endif()
  else()
    string(REPLACE liblib lib _omcdll_installed ${_omcdll})
    if(CMAKE_VERSION VERSION_GREATER_EQUAL "4.5")
      install(PROGRAMS ${RUST_OMC_ARTIFACT_DIR}/${_omcdll}
              DESTINATION ${CMAKE_INSTALL_LIBDIR} RENAME ${_omcdll_installed} COMPONENT omc
              BUILD_DEPENDS rust_omcdll)
    else()
      install(PROGRAMS ${RUST_OMC_ARTIFACT_DIR}/${_omcdll}
              DESTINATION ${CMAKE_INSTALL_LIBDIR} RENAME ${_omcdll_installed} COMPONENT omc)
    endif()
  endif()
  install(FILES ${CMAKE_CURRENT_SOURCE_DIR}/omcCAPI/include/OMC.h
                ${CMAKE_CURRENT_SOURCE_DIR}/omcCAPI/include/OMCAPI.h
          DESTINATION ${CMAKE_INSTALL_INCLUDEDIR} COMPONENT omc)
  # Runs against the install tree, where omc finds its installation.
  if(BUILD_TESTING AND RUST_OMC_TARGET STREQUAL "")
    add_executable(verify_libOMCDLL ${CMAKE_CURRENT_SOURCE_DIR}/omcCAPI/test/verify_libOMCDLL.c)
    target_link_libraries(verify_libOMCDLL PRIVATE ${CMAKE_DL_LIBS})
    cmake_path(ABSOLUTE_PATH _rust_omc_dll_dir BASE_DIRECTORY ${CMAKE_INSTALL_PREFIX}
               OUTPUT_VARIABLE _omcdll_dir)
    add_test(NAME omcCAPI-libOMCDLL-usable
             COMMAND verify_libOMCDLL ${_omcdll_dir}/${_omcdll_installed})
    set_tests_properties(omcCAPI-libOMCDLL-usable PROPERTIES LABELS omcCAPI)
  endif()

  # The FMI 3.0 loader libraries an exported wasm FMU is given for a native
  # platform. Read at export time, not linked into omc.
  # Staged as `<libdir>/omc/fmu-loader<ext>`, so each lands on the shelf of the
  # platform it serves. index.json is for the browser, which cannot list a directory.
  install(DIRECTORY ${RUST_FMU_LOADERS_DIR}/
          DESTINATION lib COMPONENT omc
          PATTERN "index.json" EXCLUDE)

  # The wasm-jit runtime, the FMI adapter and the external "C" side libraries,
  # compiled here rather than by whoever runs omc first: the per-user cache is
  # filled lazily, so parallel omc processes each compile them before any writes
  # one. `aot_module` reads this directory before `$HOME/.openmodelica/cache`.
  # No OUTPUT to go stale on: the artifacts are keyed by a hash of the blobs, so
  # one left behind by an earlier omc is never looked up again and the run it was
  # meant to spare compiles instead. omc skips a blob whose artifact is current,
  # so a build that changed none of them costs the process start.
  #
  # Filled in the build tree only; an installer fills the installed one by
  # running omc with OMC_WASM_PRECOMPILE_CACHE.
  set(RUST_WASMJIT_CACHE_DIR ${CMAKE_CURRENT_BINARY_DIR}/wasmjit-cache)
    option(RUST_OMC_PRECOMPILE_WASMJIT_CACHE
      "Precompile the wasm-jit artifacts during the build." ON)
    if(RUST_OMC_PRECOMPILE_WASMJIT_CACHE AND RUST_OMC_TARGET STREQUAL "")
    set(_rust_wasmjit_precompile COMMAND ${CMAKE_COMMAND} -E env
        OMC_WASM_PRECOMPILE_CACHE=${RUST_WASMJIT_CACHE_DIR}
        ${RUST_OMC_ARTIFACT_DIR}/openmodelica${RUST_OMC_EXE_SUFFIX})
  else()
    set(_rust_wasmjit_precompile "")
  endif()
  if(RUST_OMC_PRECOMPILE_WASMJIT_CACHE)
    add_custom_target(rust_wasmjit_cache ALL
      COMMAND ${CMAKE_COMMAND} -E make_directory ${RUST_WASMJIT_CACHE_DIR}
      ${_rust_wasmjit_precompile}
      DEPENDS rust_libopenmodelica
      COMMENT "Precompiling the wasm-jit artifacts"
      VERBATIM)
    add_dependencies(rust_wasmjit_cache rust_omc)
  endif()
  # The empty directory keeps the shipped layout.
  option(RUST_OMC_INSTALL_WASMJIT_CACHE
         "Ship the precompiled wasm-jit .cwasm artifacts in the install tree." OFF)
  if(RUST_OMC_INSTALL_WASMJIT_CACHE)
    install(DIRECTORY ${RUST_WASMJIT_CACHE_DIR}/
            DESTINATION ${CMAKE_INSTALL_LIBDIR}/cache COMPONENT omc
            FILES_MATCHING PATTERN "*.cwasm")
  else()
    install(DIRECTORY DESTINATION ${CMAKE_INSTALL_LIBDIR}/cache COMPONENT omc)
  endif()

  # The sysroot an external "C" library for wasm-jit is compiled against comes
  # with the package manager's index (installWasmToolchain), with the libc the
  # libraries' prebuilt modules were built against.
  install(DIRECTORY ${RUST_OMC_WASM_BLOB_DIR}/
          DESTINATION lib/wasm32-wasip1/omc COMPONENT omc
          FILES_MATCHING PATTERN "*.wasm" PATTERN "index.json")

  # The toolchain omc hands a library's CMake build project when it has to build
  # that library's external "C" for wasm. Names only, so the install relocates.
  get_filename_component(RUST_OMC_WASI_CLANG "${_omc_wasi_clang}" NAME)
  get_filename_component(RUST_OMC_LLVM_AR "${LLVM_AR_EXECUTABLE}" NAME)
  get_filename_component(RUST_OMC_LLVM_RANLIB "${LLVM_RANLIB_EXECUTABLE}" NAME)
  configure_file(${CMAKE_CURRENT_SOURCE_DIR}/.cmake/wasm32-wasip1-toolchain.cmake.in
                 ${CMAKE_CURRENT_BINARY_DIR}/wasm32-wasip1.cmake @ONLY)
  install(FILES ${CMAKE_CURRENT_BINARY_DIR}/wasm32-wasip1.cmake
          DESTINATION ${CMAKE_INSTALL_DATAROOTDIR}/omc/cmake COMPONENT omc)
  install(FILES ${CMAKE_CURRENT_SOURCE_DIR}/.cmake/wasm32-wasip1-rules.cmake
          DESTINATION ${CMAKE_INSTALL_DATAROOTDIR}/omc/cmake COMPONENT omc)

  # The desktop egui OMShell client (omshell_egui). It links the compiler
  # in-process as an ordinary cargo dependency (omshell_omc ->
  # openmodelica_backend_main), so building it compiles the compiler crates too;
  # hence the DEPENDS on rust_codegen (the generated sources must exist first).
  # The browser build of OMShell is handled by the wasm target.
  if(OM_ENABLE_GUI_CLIENTS AND RUST_OMC_OMSHELL_CLIENTS)
    # Serialised after rust_omc: concurrent cargo-xwin runs race on the shared clang-cl wrapper.
    add_custom_target(rust_omshell_egui ALL
      WORKING_DIRECTORY ${RUST_OMC_DIR}
      ${OMC_JOB_SERVER_AWARE}
      COMMAND ${CARGO_BUILD_ARTIFACT} ${RUST_OMC_PROFILE_FLAG} ${RUST_OMC_TIMINGS_FLAG} -p omshell_egui --bin OMShell-egui
      DEPENDS rust_codegen rust_omc
      COMMENT "Rust: building OMShell-egui (${RUST_OMC_PROFILE})"
      VERBATIM)
    if(CMAKE_VERSION VERSION_GREATER_EQUAL "4.5")
      install(PROGRAMS ${RUST_OMC_ARTIFACT_DIR}/OMShell-egui${RUST_OMC_EXE_SUFFIX}
              DESTINATION ${CMAKE_INSTALL_BINDIR} COMPONENT omc
              BUILD_DEPENDS rust_omshell_egui)
    else()
      install(PROGRAMS ${RUST_OMC_ARTIFACT_DIR}/OMShell-egui${RUST_OMC_EXE_SUFFIX}
              DESTINATION ${CMAKE_INSTALL_BINDIR} COMPONENT omc)
    endif()
  endif()
  # The library-documentation generator. Frontend-only, so it does not link the
  # cdylib and only DEPENDS on the transpile.
  #
  # MAKEFLAGS is cleared because tikv-jemalloc-sys prepends its own flags to it
  # before running autotools make, which leaves make's dash-less leading option
  # word where the nested make reads it as a goal.
  if(RUST_OMC_OMGENDOC)
    set(_omgendoc_all ALL)
  else()
    set(_omgendoc_all "")
  endif()
  add_custom_target(rust_omgendoc ${_omgendoc_all}
    WORKING_DIRECTORY ${RUST_OMC_DIR}
    COMMAND ${CMAKE_COMMAND} -E env --unset=MAKEFLAGS
            ${CARGO_BUILD_ARTIFACT} ${RUST_OMC_PROFILE_FLAG} ${RUST_OMC_TIMINGS_FLAG} -p openmodelica_gendoc
    DEPENDS rust_codegen
    COMMENT "Rust: building omgendoc (${RUST_OMC_PROFILE})"
    VERBATIM)

  set(_omc_builtin_mo
        ${CMAKE_CURRENT_SOURCE_DIR}/FrontEnd/AnnotationsBuiltin_1_x.mo
        ${CMAKE_CURRENT_SOURCE_DIR}/FrontEnd/AnnotationsBuiltin_2_x.mo
        ${CMAKE_CURRENT_SOURCE_DIR}/FrontEnd/AnnotationsBuiltin_3_x.mo
        ${CMAKE_CURRENT_SOURCE_DIR}/NFFrontEnd/NFModelicaBuiltin.mo
        ${CMAKE_CURRENT_SOURCE_DIR}/FrontEnd/PDEModelicaBuiltin.mo)
  install(FILES ${_omc_builtin_mo} DESTINATION lib/omc COMPONENT omc)

  if(RUST_OMC_OMGENDOC)
    # omgendoc deduces OPENMODELICAHOME from its own path, so its component
    # carries the builtins too and needs no omc built beside it.
    if(CMAKE_VERSION VERSION_GREATER_EQUAL "4.5")
      install(PROGRAMS ${RUST_OMC_ARTIFACT_DIR}/omgendoc${RUST_OMC_EXE_SUFFIX}
              DESTINATION ${CMAKE_INSTALL_BINDIR} COMPONENT omgendoc EXCLUDE_FROM_ALL
              BUILD_DEPENDS rust_omgendoc)
    else()
      install(PROGRAMS ${RUST_OMC_ARTIFACT_DIR}/omgendoc${RUST_OMC_EXE_SUFFIX}
              DESTINATION ${CMAKE_INSTALL_BINDIR} COMPONENT omgendoc EXCLUDE_FROM_ALL)
    endif()
    install(FILES ${_omc_builtin_mo} DESTINATION lib/omc COMPONENT omgendoc EXCLUDE_FROM_ALL)
  endif()
  install(DIRECTORY ${CMAKE_CURRENT_SOURCE_DIR}/scripts
          DESTINATION ${CMAKE_INSTALL_DATAROOTDIR}/omc/ COMPONENT omc)
  endif() # NOT OM_OMC_WASM
endfunction()

# Provides, for the native CMake build of the Qt GUI clients, the
# OpenModelicaCompiler target they link. The OpenModelicaScriptingAPIQt sources
# OMEdit compiles are generated into OMC_SCRIPTING_API_QT_DIR by rust_codegen.
# Called whenever OM_ENABLE_GUI_CLIENTS is ON.
#
# Two modes:
#   * normal: link the cargo-built cdylib and depend on rust_libopenmodelica so it
#     is built first (the Qt sources come from rust_codegen, in this build).
#   * prebuilt (RUST_OMC_PREBUILT_CDYLIB set): link an already-built cdylib and
#     read the Qt sources from RUST_OMC_PREBUILT_SCRIPTING_API_QT_DIR, with NO
#     cargo target/dependency. Compiler/CMakeLists.txt skips the whole codegen
#     setup in this mode, so the GUI is the only thing built here. This is how a
#     split CI builds the GUI in parallel with the tests off a stage-1 cdylib.
function(omc_rust_setup_omedit)
  if(RUST_OMC_PREBUILT_CDYLIB)
    get_filename_component(_cdylib ${RUST_OMC_PREBUILT_CDYLIB} ABSOLUTE)
    # OMEditLIB reads the generated Qt API sources from OMC_SCRIPTING_API_QT_DIR;
    # in prebuilt mode rust_codegen never ran here, so point it at the stage-1 copy.
    set(OMC_SCRIPTING_API_QT_DIR ${RUST_OMC_PREBUILT_SCRIPTING_API_QT_DIR}
        CACHE INTERNAL "Generated OpenModelicaScriptingAPIQt C++ sources (prebuilt)")
  else()
    set(RUST_OMC_ARTIFACT_DIR ${RUST_TARGET_DIR}/${RUST_OMC_ARTIFACT_SUBDIR})
    set(_cdylib ${RUST_OMC_ARTIFACT_DIR}/${RUST_OMC_CDYLIB_NAME})
  endif()

  # The OpenModelicaCompiler target the Qt GUI clients link: the cargo cdylib,
  # IMPORTED GLOBAL. IMPORTED_NO_SONAME (the cdylib has none) records the basename
  # in DT_NEEDED, resolved via the client's $ORIGIN/../lib rpath. The include
  # dirs provide omc_rust_embedding.h and the util/ header it pulls in
  # (SimulationRuntime/c).
  get_filename_component(_simrt_c_inc ${CMAKE_CURRENT_SOURCE_DIR}/../SimulationRuntime/c ABSOLUTE)
  add_library(OpenModelicaCompiler SHARED IMPORTED GLOBAL)
  set_target_properties(OpenModelicaCompiler PROPERTIES
    IMPORTED_LOCATION ${_cdylib}
    IMPORTED_NO_SONAME TRUE
    INTERFACE_INCLUDE_DIRECTORIES "${RUST_OMC_DIR}/libopenmodelica_compiler/include;${_simrt_c_inc}")
  # Windows links a DLL through its import library (cargo emits <dll>.lib).
  if(RUST_OMC_TARGET_WINDOWS)
    set_target_properties(OpenModelicaCompiler PROPERTIES IMPORTED_IMPLIB "${_cdylib}.lib")
    set_property(TARGET OpenModelicaCompiler APPEND PROPERTY INTERFACE_COMPILE_DEFINITIONS IMPORT_INTO=1)
  endif()
  # Deps the clients need that the cdylib does not carry:
  #   * fmilib, libzmq — 3rd-party libs.
  #   * omc::config — the omc_config.h / omc_config.unix.h include dirs; the GUI
  #     clients angle-/quote-include omc_config.h, so without it they fail with
  #     "'omc_config.h' file not found".
  foreach(_dep fmilib omc::3rd::libzmq omc::config)
    if(TARGET ${_dep})
      set_property(TARGET OpenModelicaCompiler APPEND PROPERTY INTERFACE_LINK_LIBRARIES ${_dep})
    endif()
  endforeach()

  # Build the cdylib before any client links it. Added to the IMPORTED target,
  # it is followed transitively, so all clients inherit it without per-client
  # edits. rust_libopenmodelica is defined by omc_rust_setup_codegen, called
  # before this function.
  if(TARGET rust_libopenmodelica)
    add_dependencies(OpenModelicaCompiler rust_libopenmodelica)
  endif()
endfunction()

# ---------------------------------------------------------------------------
# Web / wasm target. The omc compiler built for wasm32-unknown-unknown plus the
# wasm-bindgen JS bindings — the browser/Node deliverable. CMake drives cargo +
# wasm-bindgen + wasm-opt directly (a first-class target with a proper dependency
# on the codegen); it does NOT shell out to wasm/build.sh.
#
# The bundle is assembled in the build tree (${CMAKE_CURRENT_BINARY_DIR}/web):
# pkg-<host>/ from wasm-bindgen plus the host's launcher (index.html for the
# browser, omc-cli.js for Node). `make install` stages that directory under
# <prefix>/<datarootdir>/omc/web (component `web`), so it can be served from a
# clean location, e.g. `python3 -m http.server -d <prefix>/share/omc/web`.
#
# Selected with -DOM_OMC_WASM=ON (top-level), which also prunes every native
# client/library the wasm bundle does not use, so `make all` builds only this.
# Called from Compiler/CMakeLists.txt in place of the native artifacts/omedit.
# ---------------------------------------------------------------------------

# Assemble one OMShell web page from an already-compiled GUI wasm, into the shared
# ${_web_dir} tree: wasm-bindgen the `_binname`.wasm into web/<crate>/ and add the
# static launcher `_srcindex` as web/<crate>.html. There is no per-page copy of
# the omc module — every page imports the single web/omc/ produced by rust_wasm
# (the launcher publishes its API on globalThis.__omc, which omc_bridge.js, bundled
# into the GUI, forwards to). So the page drives omc in-browser with no duplicated
# .wasm.
#
# The GUI crate itself is NOT compiled here: rust_wasm's single cargo invocation
# already built it alongside the compiler (see _wasm_common). This step only runs
# wasm-bindgen + assembly, so it just waits for rust_wasm, not a second cargo build.
#
# `_label` is a clean token for the cmake target name (egui); `_binname`
# is the GUI's bin/artifact name (OMShell-egui), which is also the
# web dir and <name>.html so the page paths are self-consistent.
#
# Called from inside omc_rust_setup_wasm, so it reads that function's locals
# (_wasm_target, _profile, _web_dir) plus the file-scope WASM_* / RUST_* variables.
function(omc_rust_omshell_web_page _label _binname _srcindex)
  set(_gui_artifact ${RUST_TARGET_DIR}/${_wasm_target}/${_profile}/${_binname}.wasm)
  set(_gui_pkgdir ${_web_dir}/${_binname})
  set(_opt "")
  if(_profile STREQUAL "release" AND WASM_OPT_EXECUTABLE)
    set(_opt COMMAND ${WASM_OPT_EXECUTABLE} -Oz ${WASM_OPT_FEATURES}
        ${_gui_pkgdir}/${_binname}_bg.wasm -o ${_gui_pkgdir}/${_binname}_bg.wasm)
  endif()
  # rm only this page's own pkg dir (NOT ${_web_dir} — that holds the shared
  # web/omc/ and the other page). rust_wasm has already cleaned+rebuilt the tree.
  add_custom_target(rust_omshell_${_label}_web ALL
    WORKING_DIRECTORY ${RUST_OMC_DIR}
    COMMAND ${CMAKE_COMMAND} -E rm -rf ${_gui_pkgdir}
    COMMAND ${WASM_BINDGEN_EXECUTABLE} ${_gui_artifact} --out-dir ${_gui_pkgdir} --target web
    ${_opt}
    COMMAND ${CMAKE_COMMAND} -E copy ${_srcindex} ${_web_dir}/${_binname}.html
    # The omc Web Worker the GUI spawns. Shared by every page (it imports the one
    # web/omc/ module), so it lands at the web root; copying it per page is an
    # idempotent no-op for the second page.
    COMMAND ${CMAKE_COMMAND} -E copy ${RUST_OMC_DIR}/omshell_omc/omc_worker.js ${_web_dir}/omc_worker.js
    COMMENT "Rust: assembling ${_binname} web page -> ${_web_dir}/${_binname}.html"
    VERBATIM)
  # Target-level dependency on the omc module (rust_wasm), NOT its WASM_STAMP
  # file: make then builds the omc/codegen chain exactly once and orders the
  # pages after it. rust_wasm compiles this GUI (single cargo), lays down
  # web/omc/, and (re)creates ${_web_dir}; this page then adds its files. The
  # single install(DIRECTORY ${_web_dir}) in omc_rust_setup_wasm stages it all.
  add_dependencies(rust_omshell_${_label}_web rust_wasm)
endfunction()

# The FMU native-platform compiler for the browser: `openmodelica_fmi_ls_wasm_aot`
# built for wasm32-wasip1 (a compiler-only wasmtime), staged as web/fmu-aot.wasm
# and loaded on demand by wasm/fmu-aot-worker.js. Not embedded in the omc module:
# it is ~13 MB and only an export that asks for a native platform needs it.
#
# wasip1, not wasm32-unknown-unknown, because cranelift's pass timing calls
# `Instant::now()`, which panics there. Always release — a debug cranelift is far
# too slow to compile a model with.
#
# Its own `[workspace]` and target dir, so the compiler-only wasmtime never meets
# the host workspace's resolution. Reads omc_rust_setup_wasm's _web_dir.
function(omc_rust_fmu_aot_module)
  set(_aot_src ${RUST_OMC_DIR}/openmodelica_fmi_ls_wasm_aot)
  set(_aot_target_dir ${CMAKE_CURRENT_BINARY_DIR}/fmu-aot-target)
  set(_aot_artifact ${_aot_target_dir}/wasm32-wasip1/release/openmodelica_fmi_ls_wasm_aot.wasm)
  add_custom_target(rust_fmu_aot ALL
    WORKING_DIRECTORY ${_aot_src}
    ${OMC_JOB_SERVER_AWARE}
    COMMAND ${CARGO_ENV} ${CARGO_EXECUTABLE} build --release
            --manifest-path ${_aot_src}/Cargo.toml
            --target wasm32-wasip1 --target-dir ${_aot_target_dir}
    COMMAND ${CMAKE_COMMAND} -E copy ${_aot_artifact} ${_web_dir}/fmu-aot.wasm
    COMMENT "Rust: FMU native-platform compiler (wasm32-wasip1) -> ${_web_dir}/fmu-aot.wasm"
    VERBATIM)
  # rust_wasm recreates ${_web_dir}, so the copy has to follow it.
  add_dependencies(rust_fmu_aot rust_wasm)
endfunction()

# `omplot` (openmodelica_result_cli) for wasm32-wasip1, staged as
# web/omplot/omplot.wasm next to its Node runner omplot-cli.js: the OMPlot
# module's readers, comparison and writers, runnable from a shell.
function(omc_rust_omplot_cli_module)
  set(_omplot_artifact ${RUST_TARGET_DIR}/wasm32-wasip1/release/omplot.wasm)
  add_custom_target(rust_omplot_cli ALL
    WORKING_DIRECTORY ${RUST_OMC_DIR}
    ${OMC_JOB_SERVER_AWARE}
    COMMAND ${CARGO_ENV} ${CARGO_EXECUTABLE} build --release --target-dir ${RUST_TARGET_DIR}
            --target wasm32-wasip1 -p openmodelica_result_cli
    COMMAND ${CMAKE_COMMAND} -E make_directory ${_web_dir}/omplot
    COMMAND ${CMAKE_COMMAND} -E copy ${_omplot_artifact} ${_web_dir}/omplot/omplot.wasm
    COMMAND ${CMAKE_COMMAND} -E copy ${RUST_OMC_DIR}/wasm/omplot/omplot-cli.js ${_web_dir}/omplot/
    COMMENT "Rust: omplot (wasm32-wasip1) -> ${_web_dir}/omplot/omplot.wasm"
    VERBATIM)
  add_dependencies(rust_omplot_cli rust_wasm)
endfunction()

# The FMI masters for the browser: `openmodelica_fmi_web` built for
# wasm32-wasip1 and staged as web/fmi-simulator/openmodelica_fmi_web.wasm, where
# the page's worker loads it. wasip1 so the result file is written through WASI
# like every other simulation's; always release, since this *is* the solver.
#
# Its own `[workspace]` and target dir, so a wasm-only cdylib never enters the
# host workspace's resolution. Reads omc_rust_setup_wasm's _web_dir.
function(omc_rust_fmi_driver_module)
  set(_fmi_src ${RUST_OMC_DIR}/openmodelica_fmi_web)
  set(_fmi_target_dir ${CMAKE_CURRENT_BINARY_DIR}/fmi-driver-target)
  set(_fmi_artifact ${_fmi_target_dir}/wasm32-wasip1/release/openmodelica_fmi_web.wasm)
  add_custom_target(rust_fmi_driver ALL
    WORKING_DIRECTORY ${_fmi_src}
    ${OMC_JOB_SERVER_AWARE}
    COMMAND ${CARGO_ENV} ${CARGO_EXECUTABLE} build --release
            --manifest-path ${_fmi_src}/Cargo.toml
            --target wasm32-wasip1 --target-dir ${_fmi_target_dir}
    COMMAND ${CMAKE_COMMAND} -E copy ${_fmi_artifact}
            ${_web_dir}/fmi-simulator/openmodelica_fmi_web.wasm
    COMMENT "Rust: FMI masters (wasm32-wasip1) -> ${_web_dir}/fmi-simulator/openmodelica_fmi_web.wasm"
    VERBATIM)
  # rust_wasm recreates ${_web_dir}, so the copy has to follow it.
  add_dependencies(rust_fmi_driver rust_wasm)
  # `openmodelica_fmi_web/build.rs` links the wasm SUNDIALS itself, for cvode/ida.
  if(TARGET rust_sundials_collect)
    add_dependencies(rust_fmi_driver rust_sundials_collect)
  endif()
endfunction()

# Assemble the Qt OMShell web page. Unlike the egui page (a Rust crate the
# rust_wasm cargo invocation already built), this is the C++ Qt OMShell compiled
# with Qt for WebAssembly — a separate toolchain, so it is a nested cmake build
# (OMShellGUI/wasm) driven here. The result is staged in web/OMShell-qt/ next to
# the shared omc module + worker, which the page drives in-browser exactly like
# the other two. Skipped (with a status message) when no Qt-wasm toolchain is
# found, so builds without it are unaffected. Reads omc_rust_setup_wasm's locals
# (_web_dir) and the file-scope RUST_OMC_DIR.

# em++'s emsdk-bundled default cache is read-only on CI; give the nested Qt-wasm
# builds a writable one, shared across all three pages. An inherited EM_CACHE
# wins (CI points it at a persistent volume so the sysroot survives across runs).
if(DEFINED ENV{EM_CACHE})
  set(_em_cache_env "")
else()
  set(_em_cache_env ${CMAKE_COMMAND} -E env EM_CACHE=${CMAKE_CURRENT_BINARY_DIR}/emscripten-cache)
endif()

function(omc_rust_omshell_qt_web_page)
  set(OMSHELL_QT_WASM_PREFIX "/opt/Qt/6.12.1/wasm_singlethread"
      CACHE PATH "Qt-for-WebAssembly install prefix used to build the Qt OMShell web page.")
  set(_tc ${OMSHELL_QT_WASM_PREFIX}/lib/cmake/Qt6/qt.toolchain.cmake)
  if(NOT EXISTS ${_tc})
    message(STATUS "OMShell Qt web page skipped: no Qt-for-WebAssembly toolchain at "
                   "${_tc} (set -DOMSHELL_QT_WASM_PREFIX=<prefix> to enable).")
    return()
  endif()

  set(_qt_src ${CMAKE_SOURCE_DIR}/OMShell/OMShell/OMShellGUI/wasm)
  set(_qt_bld ${CMAKE_CURRENT_BINARY_DIR}/omshell-qt-wasm)
  set(_qt_pkgdir ${_web_dir}/OMShell-qt)

  # Let the wasm Qt find its matching host tools (moc/rcc/uic): honour an explicit
  # QT_HOST_PATH cache/env value, otherwise the toolchain falls back on its own.
  set(_host_arg "")
  if(QT_HOST_PATH)
    set(_host_arg -DQT_HOST_PATH=${QT_HOST_PATH})
  elseif(DEFINED ENV{QT_HOST_PATH})
    set(_host_arg -DQT_HOST_PATH=$ENV{QT_HOST_PATH})
  endif()

  add_custom_target(rust_omshell_qt_web ${_qt_web_all}
    COMMAND ${CMAKE_COMMAND} -E make_directory ${_qt_bld}
    COMMAND ${_em_cache_env} ${CMAKE_COMMAND} -G "Unix Makefiles" -S ${_qt_src} -B ${_qt_bld}
            -DCMAKE_TOOLCHAIN_FILE=${_tc} ${_host_arg} -DCMAKE_BUILD_TYPE=Release
    COMMAND ${_em_cache_env} ${CMAKE_COMMAND} --build ${_qt_bld} --parallel
    COMMAND ${CMAKE_COMMAND} -E make_directory ${_qt_pkgdir}
    COMMAND ${CMAKE_COMMAND} -E copy
            ${_qt_bld}/OMShell-qt.html ${_qt_bld}/OMShell-qt.js
            ${_qt_bld}/OMShell-qt.wasm ${_qt_bld}/qtloader.js
            ${_qt_bld}/qtlogo.svg ${_qt_pkgdir}/
    COMMAND ${CMAKE_COMMAND} -E copy ${RUST_OMC_DIR}/omshell_omc/omc_worker.js ${_web_dir}/omc_worker.js
    COMMENT "Qt: building OMShell-qt web page -> ${_qt_pkgdir}"
    VERBATIM)
  if(NOT RUST_OMC_WEB_QT_STANDALONE)
    add_dependencies(rust_omshell_qt_web rust_wasm)
  endif()
endfunction()

# Assemble the Qt OMNotebook web page. Same shape as omc_rust_omshell_qt_web_page
# (nested Qt-for-WebAssembly cmake build, staged beside the shared omc module +
# worker), differing only in source dir, build dir, artifact base and package
# dir. Plotting is library-only for now (no data path from the worker VFS), so
# the page is a notebook editor that round-trips input cells through omc. Gated
# on the same OMSHELL_QT_WASM_PREFIX toolchain check and skipped with a status
# message when absent. Reads omc_rust_setup_wasm's _web_dir and file-scope
# RUST_OMC_DIR.
function(omc_rust_omnotebook_qt_web_page)
  set(OMSHELL_QT_WASM_PREFIX "/opt/Qt/6.12.1/wasm_singlethread"
      CACHE PATH "Qt-for-WebAssembly install prefix used to build the Qt OMShell web page.")
  set(_tc ${OMSHELL_QT_WASM_PREFIX}/lib/cmake/Qt6/qt.toolchain.cmake)
  if(NOT EXISTS ${_tc})
    message(STATUS "OMNotebook Qt web page skipped: no Qt-for-WebAssembly toolchain at "
                   "${_tc} (set -DOMSHELL_QT_WASM_PREFIX=<prefix> to enable).")
    return()
  endif()

  set(_qt_src ${CMAKE_SOURCE_DIR}/OMNotebook/OMNotebook/OMNotebookGUI/wasm)
  set(_qt_bld ${CMAKE_CURRENT_BINARY_DIR}/omnotebook-qt-wasm)
  set(_qt_pkgdir ${_web_dir}/OMNotebook-qt)

  set(_host_arg "")
  if(QT_HOST_PATH)
    set(_host_arg -DQT_HOST_PATH=${QT_HOST_PATH})
  elseif(DEFINED ENV{QT_HOST_PATH})
    set(_host_arg -DQT_HOST_PATH=$ENV{QT_HOST_PATH})
  endif()

  add_custom_target(rust_omnotebook_qt_web ${_qt_web_all}
    COMMAND ${CMAKE_COMMAND} -E make_directory ${_qt_bld}
    COMMAND ${_em_cache_env} ${CMAKE_COMMAND} -G "Unix Makefiles" -S ${_qt_src} -B ${_qt_bld}
            -DCMAKE_TOOLCHAIN_FILE=${_tc} ${_host_arg} -DCMAKE_BUILD_TYPE=Release
    COMMAND ${_em_cache_env} ${CMAKE_COMMAND} --build ${_qt_bld} --parallel
    COMMAND ${CMAKE_COMMAND} -E make_directory ${_qt_pkgdir}
    COMMAND ${CMAKE_COMMAND} -E copy
            ${_qt_bld}/OMNotebook-qt.html ${_qt_bld}/OMNotebook-qt.js
            ${_qt_bld}/OMNotebook-qt.wasm ${_qt_bld}/qtloader.js
            ${_qt_bld}/qtlogo.svg ${_qt_pkgdir}/
    COMMAND ${CMAKE_COMMAND} -E copy ${RUST_OMC_DIR}/omshell_omc/omc_worker.js ${_web_dir}/omc_worker.js
    # Example notebooks: gzip-tar the DrModelica/DrControl trees next to the page;
    # the page fetches and extracts them into MEMFS at startup so File menus and
    # inter-notebook links resolve. All paths are < 100 chars, so the headers are
    # plain enough for the small JS tar extractor.
    COMMAND ${CMAKE_COMMAND} -E chdir ${CMAKE_SOURCE_DIR}/OMNotebook
            ${CMAKE_COMMAND} -E tar czf ${_qt_pkgdir}/notebooks.tar.gz
            DrModelica DrControl OMNotebookHelp.onb
    COMMENT "Qt: building OMNotebook-qt web page -> ${_qt_pkgdir}"
    VERBATIM)
  if(NOT RUST_OMC_WEB_QT_STANDALONE)
    add_dependencies(rust_omnotebook_qt_web rust_wasm)
  endif()
  # Both Qt pages copy the shared omc_worker.js into ${_web_dir}; serialize them
  # so the two copies never write that file concurrently. The dependency target
  # exists whenever this one does (same toolchain gate, same build).
  add_dependencies(rust_omnotebook_qt_web rust_omshell_qt_web)
endfunction()

# Qt OMEdit web page: same shape as the OMShell/OMNotebook pages, pointed at the
# build-tree OpenModelicaScriptingAPIQt sources (OMC_SCRIPTING_API_QT_DIR).
function(omc_rust_omedit_qt_web_page)
  set(OMSHELL_QT_WASM_PREFIX "/opt/Qt/6.12.1/wasm_singlethread"
      CACHE PATH "Qt-for-WebAssembly install prefix used to build the Qt OMShell web page.")
  set(_tc ${OMSHELL_QT_WASM_PREFIX}/lib/cmake/Qt6/qt.toolchain.cmake)
  if(NOT EXISTS ${_tc})
    message(STATUS "OMEdit Qt web page skipped: no Qt-for-WebAssembly toolchain at "
                   "${_tc} (set -DOMSHELL_QT_WASM_PREFIX=<prefix> to enable).")
    return()
  endif()

  # Without the typed C ABI every OMEdit call fails and it spins until it traps,
  # with nothing in the log. The option is cached, so a build dir first configured
  # without the GUI clients keeps OFF.
  if(NOT RUST_OMC_SCRIPTING_API)
    message(FATAL_ERROR
            "The OMEdit web page needs the omc scripting API: configure with "
            "-DRUST_OMC_SCRIPTING_API=ON (it defaults to OM_ENABLE_GUI_CLIENTS, "
            "so a build dir first configured without the GUI clients keeps OFF).")
  endif()

  set(_qt_src ${CMAKE_SOURCE_DIR}/OMEdit/OMEditGUI/wasm)
  set(_qt_bld ${CMAKE_CURRENT_BINARY_DIR}/omedit-qt-wasm)
  set(_qt_pkgdir ${_web_dir}/OMEdit-qt)

  # QT_HOST_PATH for the cross Qt toolchain; fall back to the wasm prefix's
  # sibling gcc_64 so a first-time configure needs no cache/env value.
  set(_host_arg "")
  if(QT_HOST_PATH)
    set(_host_arg -DQT_HOST_PATH=${QT_HOST_PATH})
  elseif(DEFINED ENV{QT_HOST_PATH})
    set(_host_arg -DQT_HOST_PATH=$ENV{QT_HOST_PATH})
  else()
    get_filename_component(_qt_base ${OMSHELL_QT_WASM_PREFIX} DIRECTORY)
    if(EXISTS ${_qt_base}/gcc_64/lib/cmake/Qt6)
      set(_host_arg -DQT_HOST_PATH=${_qt_base}/gcc_64)
    endif()
  endif()

  # CRML translation in the page (there is no Java on the web): crml.js, the CRML
  # translator compiled to JavaScript, from the release OMEDIT_CRML_WEB_RELEASE of
  # OpenModelica/CRML (its submodules/web), checked against its SHA-256 sum and
  # staged next to the page, which imports it. crml.js is reproducible, so a
  # release can be pinned by its sum. Without it the page builds anyway and
  # reports that the CRML translator could not be loaded.
  set(OMEDIT_CRML_WEB_RELEASE "web-1.0.0")
  set(OMEDIT_CRML_WEB_SHA256 "108cab1ebd958e3f37fe61daf5181cc5973fab4dcbfb563f24ae7ecdf10265e1")
  set(OMEDIT_CRML_WEB_BASE_URL "https://github.com/OpenModelica/CRML/releases/download" CACHE STRING
      "Where the OMEdit web page gets <release>/crml.js, the CRML translator, from; empty to leave it out.")
  set(_crml_web_copy "")
  if(OMEDIT_CRML_WEB_BASE_URL)
    set(_crml_js ${OM_DOWNLOADS_DIR}/crml-web/${OMEDIT_CRML_WEB_RELEASE}/crml.js)
    omc_download(${OMEDIT_CRML_WEB_BASE_URL}/${OMEDIT_CRML_WEB_RELEASE}/crml.js ${_crml_js}
                 ${OMEDIT_CRML_WEB_SHA256} _crml_status)
    if(NOT _crml_status)
      set(_crml_web_copy COMMAND ${CMAKE_COMMAND} -E copy ${_crml_js} ${_qt_pkgdir}/)
    else()
      message(WARNING "Could not get crml.js from ${OMEDIT_CRML_WEB_BASE_URL}/${OMEDIT_CRML_WEB_RELEASE}: "
                      "${_crml_status}. The OMEdit web page will not translate CRML files.")
    endif()
  endif()

  # Markdown and math in the assistant panel: markdown-it and KaTeX (both MIT),
  # from their pinned npm tarballs. Without them the panel shows plain text.
  set(_assistant_vendor_copy "")
  set(_assistant_vendor_dirs "")
  foreach(_pkg IN ITEMS
          "markdown-it|15.0.3|98a7453983ab0e268c17dbd5260bf7190ba46b4cca912327fc1c1a2578e4b56d"
          "katex|0.19.1|24da5a599eb2fcede2e270b99a6ff48bca816beecc95feeb84e8cccbd1bb34fd")
    string(REPLACE "|" ";" _p ${_pkg})
    list(GET _p 0 _p_name)
    list(GET _p 1 _p_ver)
    list(GET _p 2 _p_hash)
    set(_p_dir ${CMAKE_CURRENT_BINARY_DIR}/omedit-vendor/${_p_name}-${_p_ver})
    if(NOT EXISTS ${_p_dir}/package/LICENSE)
      set(_p_tgz ${OM_DOWNLOADS_DIR}/${_p_name}-${_p_ver}.tgz)
      omc_download(https://registry.npmjs.org/${_p_name}/-/${_p_name}-${_p_ver}.tgz ${_p_tgz} ${_p_hash} _p_dl)
      if(NOT _p_dl)
        file(MAKE_DIRECTORY ${_p_dir})
        execute_process(COMMAND ${CMAKE_COMMAND} -E tar xzf ${_p_tgz}
                        WORKING_DIRECTORY ${_p_dir} RESULT_VARIABLE _p_dl)
        if(_p_dl EQUAL 0)
          set(_p_dl "")
        else()
          file(REMOVE_RECURSE ${_p_dir})
        endif()
      endif()
      if(_p_dl)
        message(WARNING "Could not get ${_p_name} ${_p_ver}: ${_p_dl}. "
                        "The assistant in the OMEdit web page will show plain text.")
        continue()
      endif()
    endif()
    list(APPEND _assistant_vendor_dirs ${_p_dir}/package)
  endforeach()
  list(LENGTH _assistant_vendor_dirs _assistant_vendor_count)
  if(_assistant_vendor_count EQUAL 2)
    list(GET _assistant_vendor_dirs 0 _mdit)
    list(GET _assistant_vendor_dirs 1 _katex)
    file(GLOB _katex_fonts ${_katex}/dist/fonts/*.woff2)
    set(_assistant_vendor_copy
      COMMAND ${CMAKE_COMMAND} -E make_directory ${_qt_pkgdir}/vendor/markdown-it ${_qt_pkgdir}/vendor/katex/fonts
      COMMAND ${CMAKE_COMMAND} -E copy ${_mdit}/dist/browser/markdown-it.umd.min.js
              ${_qt_pkgdir}/vendor/markdown-it/markdown-it.min.js
      COMMAND ${CMAKE_COMMAND} -E copy ${_mdit}/LICENSE ${_qt_pkgdir}/vendor/markdown-it/
      COMMAND ${CMAKE_COMMAND} -E copy ${_katex}/dist/katex.min.js ${_katex}/dist/katex.min.css ${_katex}/LICENSE
              ${_qt_pkgdir}/vendor/katex/
      COMMAND ${CMAKE_COMMAND} -E copy ${_katex_fonts} ${_qt_pkgdir}/vendor/katex/fonts/)
  endif()

  add_custom_target(rust_omedit_qt_web ${_qt_web_all}
    COMMAND ${CMAKE_COMMAND} -E make_directory ${_qt_bld}
    COMMAND ${_em_cache_env} ${CMAKE_COMMAND} -G "Unix Makefiles" -S ${_qt_src} -B ${_qt_bld}
            -DCMAKE_TOOLCHAIN_FILE=${_tc} ${_host_arg} -DCMAKE_BUILD_TYPE=Release
            -DOMEDIT_WASM_OPTIMIZE=${OMEDIT_WASM_OPTIMIZE}
            -DSCRIPTING_API_QT_DIR=${OMC_SCRIPTING_API_QT_DIR}
    COMMAND ${_em_cache_env} ${CMAKE_COMMAND} --build ${_qt_bld} --parallel
    COMMAND ${CMAKE_COMMAND} -E make_directory ${_qt_pkgdir}
    # The page is our own (OMEditGUI/wasm/OMEdit-qt.html), not Qt's shell: it
    # has the assistant panel next to the application.
    COMMAND ${CMAKE_COMMAND} -E copy
            ${_qt_bld}/OMEdit-qt.js ${_qt_bld}/OMEdit-qt.wasm ${_qt_bld}/qtloader.js
            ${_qt_src}/OMEdit-qt.html ${_qt_src}/assistant.js ${_qt_src}/assistant.css
            ${_qt_pkgdir}/
    COMMAND ${CMAKE_COMMAND} -E copy_directory ${_qt_bld}/share ${_qt_pkgdir}/share
    COMMAND ${CMAKE_COMMAND} -E copy ${RUST_OMC_DIR}/omshell_omc/omc_worker.js ${_web_dir}/omc_worker.js
    # The OAuth callback goes at the web ROOT, not in the versioned page directory:
    # neither Google nor Microsoft allows a wildcard redirect URI, so one page at
    # the origin root is a single registered URI that every deployed version
    # shares. It works because the code comes back over a BroadcastChannel, which
    # is scoped to the origin rather than the path.
    COMMAND ${CMAKE_COMMAND} -E copy
            ${_qt_src}/oauth-callback.html ${_web_dir}/oauth-callback.html
    COMMAND ${CMAKE_COMMAND} -E copy
            ${CMAKE_SOURCE_DIR}/OMEdit/OMEditLIB/Resources/icons/omedit_splashscreen.png ${_qt_pkgdir}/
    ${_crml_web_copy}
    ${_assistant_vendor_copy}
    COMMENT "Qt: building OMEdit-qt web page -> ${_qt_pkgdir}"
    VERBATIM)
  # Cloud storage OAuth client registrations. Kept out of the source tree so that one
  # deployment's applications do not become every build's default - the consent
  # screen shows the registering organisation's name. Point this at the deployment's
  # own file; without it the web build simply reports that cloud storage has not
  # been set up. See OMEdit/OMEditGUI/wasm/cloud_config.json.example.
  set(OMEDIT_CLOUD_CONFIG "" CACHE FILEPATH
      "cloud_config.json to stage at the web root (Google/OneDrive OAuth client IDs).")
  if(OMEDIT_CLOUD_CONFIG)
    if(EXISTS ${OMEDIT_CLOUD_CONFIG})
      add_custom_command(TARGET rust_omedit_qt_web POST_BUILD
        COMMAND ${CMAKE_COMMAND} -E copy ${OMEDIT_CLOUD_CONFIG} ${_qt_pkgdir}/cloud_config.json
        COMMENT "Staging cloud_config.json -> ${_qt_pkgdir}")
    else()
      message(WARNING "OMEDIT_CLOUD_CONFIG is set but ${OMEDIT_CLOUD_CONFIG} does not exist; "
                      "the web build will report cloud storage as not set up.")
    endif()
  endif()

  if(NOT RUST_OMC_WEB_QT_STANDALONE)
    add_dependencies(rust_omedit_qt_web rust_wasm)
  endif()
  # Serialise the shared omc_worker.js copy with the other Qt pages.
  if(TARGET rust_omshell_qt_web)
    add_dependencies(rust_omedit_qt_web rust_omshell_qt_web)
  endif()
endfunction()

function(omc_rust_setup_wasm)
  # RUST_OMC_WASM_MODE = <host>-<profile>: host selects the wasm-bindgen target
  # (nodejs / web), profile the cargo profile.
  set(RUST_OMC_WASM_MODE "web-release"
      CACHE STRING "wasm build mode: node-debug, node-release, web-debug or web-release.")
  set_property(CACHE RUST_OMC_WASM_MODE PROPERTY STRINGS
               node-debug node-release web-debug web-release)
  if(RUST_OMC_WASM_MODE STREQUAL "node-debug")
    set(_host nodejs)
    set(_profile debug)
  elseif(RUST_OMC_WASM_MODE STREQUAL "node-release")
    set(_host nodejs)
    set(_profile release)
  elseif(RUST_OMC_WASM_MODE STREQUAL "web-debug")
    set(_host web)
    set(_profile debug)
  elseif(RUST_OMC_WASM_MODE STREQUAL "web-release")
    set(_host web)
    set(_profile release)
  else()
    message(FATAL_ERROR "RUST_OMC_WASM_MODE must be one of "
                        "node-debug|node-release|web-debug|web-release, got "
                        "'${RUST_OMC_WASM_MODE}'.")
  endif()

  # The fonts the icon PNG is drawn with in the browser, which has no system
  # fonts for omc (openmodelica_omgraphics): Liberation Sans, Serif and Mono have
  # the widths of Arial, Times New Roman and Courier New, and DejaVu Sans has the
  # symbols they lack. Not kept in git: two release archives, unpacked to fonts/.
  set(RUST_OMC_FONTS_DIR ${CMAKE_CURRENT_BINARY_DIR}/fonts)
  if(NOT EXISTS ${RUST_OMC_FONTS_DIR}/DejaVuSans.ttf)
    set(_liberation liberation-fonts-ttf-2.1.5)
    set(_dejavu dejavu-sans-ttf-2.37)
    omc_download(https://github.com/liberationfonts/liberation-fonts/files/7261482/${_liberation}.tar.gz
                 ${OM_DOWNLOADS_DIR}/${_liberation}.tar.gz
                 7191c669bf38899f73a2094ed00f7b800553364f90e2637010a69c0e268f25d0 _fonts_dl)
    if(NOT _fonts_dl)
      omc_download(https://github.com/dejavu-fonts/dejavu-fonts/releases/download/version_2_37/${_dejavu}.zip
                   ${OM_DOWNLOADS_DIR}/${_dejavu}.zip
                   5c6e497a2f36552cb5ffb112c413a6af39c0f3c47653662b90b4fa6499822fd7 _fonts_dl)
    endif()
    if(_fonts_dl)
      message(FATAL_ERROR "Failed to download the fonts of the web build (${_fonts_dl})")
    endif()
    set(_fonts_tmp ${CMAKE_CURRENT_BINARY_DIR}/fonts-unpack)
    file(REMOVE_RECURSE ${_fonts_tmp} ${RUST_OMC_FONTS_DIR})
    file(MAKE_DIRECTORY ${_fonts_tmp} ${RUST_OMC_FONTS_DIR})
    set(_members ${_liberation}/LICENSE)
    foreach(_family Sans Serif Mono)
      foreach(_style Regular Bold Italic BoldItalic)
        list(APPEND _members ${_liberation}/Liberation${_family}-${_style}.ttf)
      endforeach()
    endforeach()
    execute_process(COMMAND ${CMAKE_COMMAND} -E tar xf ${OM_DOWNLOADS_DIR}/${_liberation}.tar.gz -- ${_members}
                    WORKING_DIRECTORY ${_fonts_tmp} RESULT_VARIABLE _fonts_untar)
    if(_fonts_untar EQUAL 0)
      execute_process(COMMAND ${CMAKE_COMMAND} -E tar xf ${OM_DOWNLOADS_DIR}/${_dejavu}.zip --
                              ${_dejavu}/ttf/DejaVuSans.ttf ${_dejavu}/LICENSE
                      WORKING_DIRECTORY ${_fonts_tmp} RESULT_VARIABLE _fonts_untar)
    endif()
    if(NOT _fonts_untar EQUAL 0)
      message(FATAL_ERROR "Failed to unpack the fonts of the web build: ${_fonts_untar}")
    endif()
    file(GLOB _ttf ${_fonts_tmp}/${_liberation}/*.ttf)
    file(COPY ${_ttf} DESTINATION ${RUST_OMC_FONTS_DIR})
    configure_file(${_fonts_tmp}/${_liberation}/LICENSE ${RUST_OMC_FONTS_DIR}/Liberation-LICENSE.txt COPYONLY)
    configure_file(${_fonts_tmp}/${_dejavu}/LICENSE ${RUST_OMC_FONTS_DIR}/DejaVu-LICENSE.txt COPYONLY)
    configure_file(${_fonts_tmp}/${_dejavu}/ttf/DejaVuSans.ttf ${RUST_OMC_FONTS_DIR}/DejaVuSans.ttf COPYONLY)
    file(REMOVE_RECURSE ${_fonts_tmp})
  endif()

  # wasm-bindgen, built from the pinned wasm-bindgen-cli-support rather than
  # found on PATH: cargo then resolves the same schema version the bindgen'd
  # crates depend on, so no `cargo install wasm-bindgen-cli --version ...` is
  # needed and an out-of-date one cannot break the build. Built out of the
  # canonical tree, not the per-build mirror — it is a standalone workspace with
  # no generated sources, so sharing it costs nothing and sccache keys on the
  # manifest directory. (WASM_OPT_EXECUTABLE is found at file scope and reused
  # here; it is optional, only shrinking the release bundle.)
  #
  # The wasm32 rustup target must still be installed.
  set(_wb_src ${RUST_OMC_SRC_DIR}/openmodelica_wasm_bindgen)
  set(_wb_dir ${CMAKE_CURRENT_BINARY_DIR}/wasm-bindgen)
  set(WASM_BINDGEN_EXECUTABLE ${_wb_dir}/release/omc-wasm-bindgen${CMAKE_EXECUTABLE_SUFFIX})
  add_custom_command(
    OUTPUT ${WASM_BINDGEN_EXECUTABLE}
    WORKING_DIRECTORY ${_wb_src}
    ${OMC_JOB_SERVER_AWARE}
    COMMAND ${CARGO_ENV} ${CARGO_EXECUTABLE} build --release --locked
            --manifest-path ${_wb_src}/Cargo.toml --target-dir ${_wb_dir}
    DEPENDS ${_wb_src}/src/main.rs ${_wb_src}/Cargo.toml ${_wb_src}/Cargo.lock
    COMMENT "Rust: building wasm-bindgen from wasm-bindgen-cli-support"
    VERBATIM)
  add_custom_target(rust_wasm_bindgen DEPENDS ${WASM_BINDGEN_EXECUTABLE})

  set(_wasm_target wasm32-unknown-unknown)
  set(_wasm_name OpenModelicaCompiler)
  # wasmtime has no wasm backend, so the wasm-jit engine must be wasmer (`js`);
  # the cdylib is built with no default features (drops the native-only deps).
  # `codegen_fmu` is on for the wasm FMU export's modelDescription.xml: the
  # description templates only, not `codegen_fmu_c`/`codegen_c` -- the wasm-jit
  # target emits the model itself.
  #
  # When the OMShell web page is wanted (GUI clients on, browser host) its
  # crate is added to this *same* cargo invocation, so eframe and its deps
  # compile in parallel with the compiler rather than serially after it.
  # --no-default-features then applies to all selected packages, so the features
  # are package-qualified.
  set(_build_omshell_web FALSE)
  if(OM_ENABLE_GUI_CLIENTS AND _host STREQUAL "web")
    set(_build_omshell_web TRUE)
  endif()
  # scripting_api gives the worker omc_abi (the OMEdit typed ABI dispatcher).
  # RUST_OMC_SCRIPTING_API defaults to OM_ENABLE_GUI_CLIENTS, which also selects
  # the OMEdit page, so the two stay in sync.
  set(_wasm_scripting_feature "")
  if(RUST_OMC_SCRIPTING_API)
    set(_wasm_scripting_feature ",libopenmodelica_compiler/scripting_api")
  endif()
  # Forward the sundials feature for the wasm-jit runtime (KLU sparse solver).
  set(_wasm_sundials_feature "")
  if(RUST_OMC_ENABLE_SUNDIALS)
    set(_wasm_sundials_feature ",openmodelica_codegen_wasm_jit/sundials")
  endif()
  # Standalone wasm modules for the browser pages, built in the same cargo pass
  # (features package-qualified so the extra -p stays unambiguous).
  set(_anim_pkg "")
  if(_host STREQUAL "web")
    set(_anim_pkg -p openmodelica_animation_wasm -p openmodelica_result_web)
  endif()
  if(_build_omshell_web)
    set(_wasm_common --target ${_wasm_target}
                     -p libopenmodelica_compiler -p omshell_egui ${_anim_pkg}
                     --no-default-features
                     --features libopenmodelica_compiler/engine-wasmer,libopenmodelica_compiler/codegen_fmu${_wasm_scripting_feature}${_wasm_sundials_feature})
  else()
    set(_wasm_common --target ${_wasm_target} -p libopenmodelica_compiler ${_anim_pkg}
                     --no-default-features
                     --features libopenmodelica_compiler/engine-wasmer,libopenmodelica_compiler/codegen_fmu${_wasm_scripting_feature}${_wasm_sundials_feature})
  endif()

  if(_profile STREQUAL "release")
    set(_cargo_profile_flag --release)
    set(_cargo_backend "")
  else()
    set(_cargo_profile_flag "")
    # The workspace dev profile uses the cranelift *rustc* backend (fast native
    # builds); it cannot target wasm32, so force the LLVM backend for codegen.
    set(_cargo_backend --config profile.dev.codegen-backend=\"llvm\")
  endif()

  set(_wasm_artifact ${RUST_TARGET_DIR}/${_wasm_target}/${_profile}/${_wasm_name}.wasm)
  # Assemble the runnable bundle in the build tree (never the source tree). The
  # whole ${_web_dir} is installed as one tree, so this *is* the served layout:
  #   web/index.html            + web/omc/*           (the client launcher + shared omc module)
  #   web/home/index.html                             (default client: getVersion() splash)
  #   web/omc-terminal/index.html                     (the omc REPL, one OMShell variant)
  #   web/omshell_egui.html      + web/omshell_egui/*   (added by the page helper)
  # index.html is an SPA that loads each client in an iframe (hash-routed for
  # shareable links). The browser launcher imports ./omc/; Node keeps
  # pkg-nodejs/ + omc-cli.js.
  set(_web_dir ${CMAKE_CURRENT_BINARY_DIR}/web)
  set(_web_launcher_extra "")
  if(_host STREQUAL "web")
    set(_wasm_pkgdir ${_web_dir}/omc)
    set(_web_launcher ${RUST_OMC_DIR}/wasm/index.html)

    # three.js is large minified vendor code, not kept in git. Download it at
    # configure time, pinned to r169 (matching the vendored OrbitControls.js).
    set(_three_js ${OM_DOWNLOADS_DIR}/three.module.min.js)
    omc_download(https://unpkg.com/three@0.169.0/build/three.module.min.js ${_three_js}
                 f7cee3c7533449a1505cc12cb5128b89e3d4fd3d7ea62b05f9f5464a217472ee _three_dl)
    if(_three_dl)
      message(FATAL_ERROR "Failed to download three.module.min.js: ${_three_dl}")
    endif()

    # The FMI simulator transpiles a Wasm component to JS in the browser using
    # jco's js-component-bindgen, which runs on the WASI preview2 shim. Both are
    # vendor code, not kept in git: download the pinned npm tarballs at configure
    # time and unpack them into the build tree.
    set(_jco_vendor ${CMAKE_CURRENT_BINARY_DIR}/jco-transpile/package/vendor)
    set(_p2_shim ${CMAKE_CURRENT_BINARY_DIR}/preview2-shim/package/dist/browser)
    foreach(_pkg IN ITEMS
            "jco-transpile|0.4.2|6f65610ecef99501084de896e299885fc6f645ee77413a820c20aa3d53f21bc7"
            "preview2-shim|0.19.0|625d787a571bb1dd4b4e1d0fe51e2ef2f0b24e689d7cfcaff6c47ee866dc3526")
      string(REPLACE "|" ";" _p ${_pkg})
      list(GET _p 0 _p_name)
      list(GET _p 1 _p_ver)
      list(GET _p 2 _p_hash)
      set(_p_dir ${CMAKE_CURRENT_BINARY_DIR}/${_p_name})
      if(NOT EXISTS ${_p_dir}/package/package.json)
        set(_p_tgz ${OM_DOWNLOADS_DIR}/${_p_name}-${_p_ver}.tgz)
        omc_download(https://registry.npmjs.org/@bytecodealliance/${_p_name}/-/${_p_name}-${_p_ver}.tgz
                     ${_p_tgz} ${_p_hash} _p_dl)
        if(_p_dl)
          message(FATAL_ERROR "Failed to download @bytecodealliance/${_p_name}: ${_p_dl}")
        endif()
        # cmake -E tar, not file(ARCHIVE_EXTRACT): that needs 3.18, and the web
        # target should not raise the repo's CMake floor.
        file(MAKE_DIRECTORY ${_p_dir})
        execute_process(COMMAND ${CMAKE_COMMAND} -E tar xzf ${_p_tgz}
                        WORKING_DIRECTORY ${_p_dir} RESULT_VARIABLE _p_untar)
        if(NOT _p_untar EQUAL 0)
          file(REMOVE_RECURSE ${_p_dir})
          message(FATAL_ERROR "Failed to unpack ${_p_tgz}: ${_p_untar}")
        endif()
      endif()
    endforeach()

    # Static page sources copied into the bundle. Listed as DEPENDS below so an
    # edit to any of them re-assembles the bundle (the wasm itself need not change).
    set(_web_launcher_deps
        ${RUST_OMC_DIR}/wasm/omc-terminal/index.html
        ${RUST_OMC_DIR}/wasm/home/index.html
        ${RUST_OMC_DIR}/wasm/simulator/index.html
        ${RUST_OMC_DIR}/wasm/simulator/omc-worker.js
        ${RUST_OMC_DIR}/wasm/simulator/config.json
        ${RUST_OMC_DIR}/wasm/simulator/examples/BouncingBall.mo
        ${RUST_OMC_DIR}/wasm/simulator/examples/DistrictHeating.mo
        ${RUST_OMC_DIR}/wasm/fmi-guide/dialog.js
        ${RUST_OMC_DIR}/wasm/plot.js
        ${RUST_OMC_DIR}/wasm/units.js
        ${RUST_OMC_DIR}/wasm/theme.css
        ${RUST_OMC_DIR}/wasm/theme.js
        ${RUST_OMC_DIR}/wasm/ui.js
        ${RUST_OMC_DIR}/wasm/fmu-aot.js
        ${RUST_OMC_DIR}/wasm/fmu-aot-worker.js
        ${RUST_OMC_DIR}/wasm/wasm-blobs.js
        ${RUST_OMC_DIR}/wasm/wasm-stack.js
        ${RUST_OMC_DIR}/wasm/omc-store.js
        ${RUST_OMC_DIR}/wasm/storage/index.html
        ${RUST_OMC_DIR}/wasm/storage/worker.js
        ${RUST_OMC_DIR}/wasm/storage/upload.js
        ${RUST_OMC_DIR}/wasm/files/index.html
        ${RUST_OMC_DIR}/wasm/files/worker.js
        ${RUST_OMC_DIR}/wasm/files/zip.js
        ${RUST_OMC_DIR}/wasm/symbolize.html
        ${RUST_OMC_DIR}/wasm/README.md
        ${RUST_OMC_DIR}/wasm/coi_server.py
        # Shared 3D animation view (anim/), used by both simulator pages.
        ${RUST_OMC_DIR}/wasm/anim/animation.js
        ${RUST_OMC_DIR}/wasm/anim/OrbitControls.js
        ${RUST_OMC_DIR}/wasm/anim/anim-view.js
        ${RUST_OMC_DIR}/wasm/anim/anim-core.js
        ${RUST_OMC_DIR}/openmodelica_animation_wasm/src/lib.rs
        ${RUST_OMC_DIR}/openmodelica_animation_wasm/Cargo.toml
        ${RUST_OMC_DIR}/wasm/omplot/index.html
        ${RUST_SIMRT_DIR}/openmodelica_result_web/src/lib.rs
        ${RUST_SIMRT_DIR}/openmodelica_result_web/Cargo.toml
        ${RUST_OMC_DIR}/wasm/fmi-simulator/index.html
        ${RUST_OMC_DIR}/wasm/fmi-simulator/fmu.js
        ${RUST_OMC_DIR}/wasm/fmi-simulator/fmu-core.js
        ${RUST_OMC_DIR}/wasm/fmi-simulator/driver.js
        ${RUST_OMC_DIR}/wasm/fmi-simulator/session.js
        ${RUST_OMC_DIR}/wasm/fmi-simulator/fmi-worker.js
        ${RUST_OMC_DIR}/wasm/fmi-simulator/wasi.js
        ${RUST_OMC_DIR}/wasm/fmi-simulator/selftest.html
        ${_three_js})
    # The standalone page modules (anim, omplot) are wasm-bindgen'd like
    # omc.wasm and want the same -Oz: openmodelica_result_web alone drops
    # 3.9 MB to 2.4 MB, paid by every visitor to the OMPlot page and by every
    # report that ships it. Set before _web_launcher_extra, whose COMMAND
    # fragments are expanded where they are written.
    set(_anim_opt_cmd "")
    set(_omplot_opt_cmd "")
    if(_profile STREQUAL "release" AND WASM_OPT_EXECUTABLE)
      set(_anim_opt_cmd COMMAND ${WASM_OPT_EXECUTABLE} -Oz ${WASM_OPT_FEATURES}
          ${_web_dir}/anim/openmodelica_animation_wasm_bg.wasm
          -o ${_web_dir}/anim/openmodelica_animation_wasm_bg.wasm)
      set(_omplot_opt_cmd COMMAND ${WASM_OPT_EXECUTABLE} -Oz ${WASM_OPT_FEATURES}
          ${_web_dir}/omplot/openmodelica_result_web_bg.wasm
          -o ${_web_dir}/omplot/openmodelica_result_web_bg.wasm)
    endif()

    set(_web_launcher_extra
        # The chart engine and the shared look, imported by both simulator pages.
        COMMAND ${CMAKE_COMMAND} -E make_directory ${_web_dir}
        COMMAND ${CMAKE_COMMAND} -E copy
                ${RUST_OMC_DIR}/wasm/plot.js
                ${RUST_OMC_DIR}/wasm/units.js
                ${RUST_OMC_DIR}/wasm/theme.css
                ${RUST_OMC_DIR}/wasm/theme.js
                ${RUST_OMC_DIR}/wasm/ui.js
                ${RUST_OMC_DIR}/wasm/fmu-aot.js
                ${RUST_OMC_DIR}/wasm/fmu-aot-worker.js
                ${RUST_OMC_DIR}/wasm/wasm-blobs.js
                ${RUST_OMC_DIR}/wasm/wasm-stack.js
                ${RUST_OMC_DIR}/wasm/omc-store.js
                ${RUST_OMC_DIR}/wasm/symbolize.html
                ${RUST_OMC_DIR}/wasm/README.md
                ${RUST_OMC_DIR}/wasm/coi_server.py
                ${_web_dir}/
        COMMAND ${CMAKE_COMMAND} -E make_directory ${_web_dir}/storage
        COMMAND ${CMAKE_COMMAND} -E copy
                ${RUST_OMC_DIR}/wasm/storage/index.html
                ${RUST_OMC_DIR}/wasm/storage/worker.js
                ${RUST_OMC_DIR}/wasm/storage/upload.js
                ${_web_dir}/storage/
        COMMAND ${CMAKE_COMMAND} -E make_directory ${_web_dir}/files
        COMMAND ${CMAKE_COMMAND} -E copy
                ${RUST_OMC_DIR}/wasm/files/index.html
                ${RUST_OMC_DIR}/wasm/files/worker.js
                ${RUST_OMC_DIR}/wasm/files/zip.js
                ${_web_dir}/files/
        COMMAND ${CMAKE_COMMAND} -E make_directory ${_web_dir}/omc-terminal
        COMMAND ${CMAKE_COMMAND} -E copy
                ${RUST_OMC_DIR}/wasm/omc-terminal/index.html ${_web_dir}/omc-terminal/
        COMMAND ${CMAKE_COMMAND} -E make_directory ${_web_dir}/home
        COMMAND ${CMAKE_COMMAND} -E copy
                ${RUST_OMC_DIR}/wasm/home/index.html ${_web_dir}/home/
        COMMAND ${CMAKE_COMMAND} -E make_directory ${_web_dir}/simulator
        COMMAND ${CMAKE_COMMAND} -E copy
                ${RUST_OMC_DIR}/wasm/simulator/index.html
                ${RUST_OMC_DIR}/wasm/simulator/omc-worker.js
                ${RUST_OMC_DIR}/wasm/simulator/config.json
                ${_web_dir}/simulator/
        COMMAND ${CMAKE_COMMAND} -E copy_directory
                ${RUST_OMC_DIR}/wasm/simulator/examples ${_web_dir}/simulator/examples
        # The dialog of the FMI settings guide, which the simulator opens.
        COMMAND ${CMAKE_COMMAND} -E make_directory ${_web_dir}/fmi-guide
        COMMAND ${CMAKE_COMMAND} -E copy
                ${RUST_OMC_DIR}/wasm/fmi-guide/dialog.js ${_web_dir}/fmi-guide/
        # Shared anim/ module: the wasm-bindgen'd anim wasm plus the renderer/panel
        # JS and three.js, imported by both simulator pages as ../anim/*.
        COMMAND ${CMAKE_COMMAND} -E make_directory ${_web_dir}/anim
        COMMAND ${WASM_BINDGEN_EXECUTABLE}
                ${RUST_TARGET_DIR}/${_wasm_target}/${_profile}/openmodelica_animation_wasm.wasm
                --out-dir ${_web_dir}/anim --target web
        ${_anim_opt_cmd}
        COMMAND ${CMAKE_COMMAND} -E copy
                ${RUST_OMC_DIR}/wasm/anim/animation.js
                ${RUST_OMC_DIR}/wasm/anim/OrbitControls.js
                ${RUST_OMC_DIR}/wasm/anim/anim-view.js
                ${RUST_OMC_DIR}/wasm/anim/anim-core.js
                ${_three_js} ${_web_dir}/anim/
        # OMPlot: the page plus its wasm-bindgen'd result-file module.
        COMMAND ${CMAKE_COMMAND} -E make_directory ${_web_dir}/omplot
        COMMAND ${WASM_BINDGEN_EXECUTABLE}
                ${RUST_TARGET_DIR}/${_wasm_target}/${_profile}/openmodelica_result_web.wasm
                --out-dir ${_web_dir}/omplot --target web
        ${_omplot_opt_cmd}
        COMMAND ${CMAKE_COMMAND} -E copy ${RUST_OMC_DIR}/wasm/omplot/index.html ${_web_dir}/omplot/
        COMMAND ${CMAKE_COMMAND} -E make_directory ${_web_dir}/fmi-simulator/vendor
        COMMAND ${CMAKE_COMMAND} -E copy
                ${RUST_OMC_DIR}/wasm/fmi-simulator/index.html
                ${RUST_OMC_DIR}/wasm/fmi-simulator/fmu.js
                ${RUST_OMC_DIR}/wasm/fmi-simulator/fmu-core.js
                ${RUST_OMC_DIR}/wasm/fmi-simulator/driver.js
                ${RUST_OMC_DIR}/wasm/fmi-simulator/session.js
                ${RUST_OMC_DIR}/wasm/fmi-simulator/fmi-worker.js
                ${RUST_OMC_DIR}/wasm/fmi-simulator/wasi.js
                ${RUST_OMC_DIR}/wasm/fmi-simulator/selftest.html
                ${_web_dir}/fmi-simulator/
        COMMAND ${CMAKE_COMMAND} -E copy
                ${_jco_vendor}/js-component-bindgen-component.js
                ${_jco_vendor}/js-component-bindgen-component.core.wasm
                ${_jco_vendor}/js-component-bindgen-component.core2.wasm
                ${_web_dir}/fmi-simulator/vendor/
        COMMAND ${CMAKE_COMMAND} -E copy_directory
                ${_p2_shim} ${_web_dir}/fmi-simulator/vendor/preview2-shim
        COMMAND ${CMAKE_COMMAND} -E copy_directory
                ${RUST_OMC_DIR}/wasm/icons ${_web_dir}/icons)
  else()
    set(_wasm_pkgdir ${_web_dir}/pkg-nodejs)
    set(_web_launcher ${RUST_OMC_DIR}/wasm/omc-cli.js)
    set(_web_launcher_deps "")
  endif()

  # Release size optimisation, only if binaryen is available.
  set(_wasm_opt_cmd "")
  if(_profile STREQUAL "release" AND WASM_OPT_EXECUTABLE)
    # -Oz drops the name section; symbolize.html maps the error frames with this.
    set(_wasm_opt_cmd COMMAND ${WASM_OPT_EXECUTABLE} -Oz ${WASM_OPT_FEATURES}
        ${_wasm_pkgdir}/${_wasm_name}_bg.wasm -o ${_wasm_pkgdir}/${_wasm_name}_bg.wasm
        --symbolmap=${_wasm_pkgdir}/${_wasm_name}_bg.symbols)
  endif()

  # Cargo invocation. If a prebuilt runtime.wasm was supplied (CI stage 2),
  # forward it as OMC_WASM_RUNTIME so the wasm-jit build.rs embeds it instead of
  # rebuilding it. Built from CARGO_ENV (incremental setting) like CARGO_BUILD.
  set(_wasm_cargo ${CARGO_ENV})
  if(RUST_OMC_WASM_RUNTIME)
    list(APPEND _wasm_cargo OMC_WASM_RUNTIME=${RUST_OMC_WASM_RUNTIME})
  endif()
  list(APPEND _wasm_cargo ${CARGO_EXECUTABLE} build --target-dir ${RUST_TARGET_DIR})

  # Always run cargo (incremental, so a no-op when nothing changed) to pick up
  # hand-written crate edits. The expensive wasm-bindgen + wasm-opt only re-run
  # when the cargo .wasm actually changed: the bundle command's output depends on
  # ${_wasm_artifact}, which cargo leaves untouched on a no-op build.
  add_custom_target(rust_wasm_cargo ALL
    WORKING_DIRECTORY ${RUST_OMC_DIR}
    ${OMC_JOB_SERVER_AWARE}
    COMMAND ${_wasm_cargo} ${_cargo_profile_flag} ${RUST_OMC_TIMINGS_FLAG} ${_wasm_common} ${_cargo_backend}
    BYPRODUCTS ${_wasm_artifact}
    DEPENDS rust_codegen rust_wasi_pic_sysroot
    COMMENT "Rust: cargo build wasm/web (${RUST_OMC_WASM_MODE})"
    VERBATIM)
  add_dependencies(rust_wasm_cargo rust_src_sync)
  if(RUST_OMC_ENABLE_SUNDIALS)
    add_dependencies(rust_wasm_cargo rust_sundials_collect)
  endif()
  add_custom_command(
    OUTPUT ${_wasm_pkgdir}/${_wasm_name}_bg.wasm
    COMMAND ${CMAKE_COMMAND} -E rm -rf ${_web_dir}
    COMMAND ${WASM_BINDGEN_EXECUTABLE} ${_wasm_artifact}
            --out-dir ${_wasm_pkgdir} --target ${_host}
    ${_wasm_opt_cmd}
    COMMAND ${CMAKE_COMMAND} -E copy ${_web_launcher} ${_web_dir}/
    COMMAND ${CMAKE_COMMAND} -E copy_directory ${RUST_FMU_LOADERS_DIR} ${_web_dir}/fmu-loaders
    # The fonts omc reads through wasm-blobs.js, also for the pages (fonts.css).
    COMMAND ${CMAKE_COMMAND} -E copy_directory ${RUST_OMC_FONTS_DIR} ${_web_dir}/fonts
    COMMAND ${CMAKE_COMMAND} -E copy ${RUST_OMC_DIR}/wasm/fonts.css ${_web_dir}/fonts/
    # The side modules the wasm omc does not embed, with the index naming what each
    # exports; fetched from here on the first call that needs one (wasm-blobs.js).
    COMMAND ${CMAKE_COMMAND} -E make_directory ${_web_dir}/wasm-blobs
    COMMAND ${CMAKE_COMMAND} -E copy ${RUST_OMC_WASM_BLOB_DIR}/liblapack.wasm
            ${RUST_OMC_WASM_BLOB_DIR}/libc_pic.wasm
            ${RUST_OMC_WASM_BLOB_DIR}/ModelicaUtilities.wasm
            ${RUST_OMC_WASM_BLOB_DIR}/OpenModelicaDataTypes.wasm
            ${RUST_OMC_WASM_BLOB_DIR}/index.json
            ${_web_dir}/wasm-blobs/
    ${_web_launcher_extra}
    DEPENDS ${_wasm_artifact} rust_wasm_cargo ${WASM_BINDGEN_EXECUTABLE}
            ${_web_launcher} ${_web_launcher_deps} ${RUST_OMC_DIR}/wasm/fonts.css
    COMMENT "Rust: wasm-bindgen + wasm-opt -> ${_web_dir}"
    VERBATIM)
  add_custom_target(rust_wasm ALL DEPENDS ${_wasm_pkgdir}/${_wasm_name}_bg.wasm)

  # make install: stage the whole assembled tree (omc module + launcher, plus any
  # OMShell pages added below) in one runnable location. The trailing slash
  # installs the directory's *contents*. The omc module is installed once (web/omc)
  # and shared by every page, so the .wasm is not duplicated.
  install(DIRECTORY ${_web_dir}/
          DESTINATION ${CMAKE_INSTALL_DATAROOTDIR}/omc/web
          COMPONENT web)

  # Node runs the browser bundle too; emsdk comes with one.
  if(BUILD_TESTING AND _host STREQUAL "web")
    file(GLOB _emsdk_node_bins "$ENV{EMSDK}/node/*/bin")
    find_program(NODE_EXECUTABLE node PATHS ${_emsdk_node_bins})
    if(NODE_EXECUTABLE)
      add_test(NAME omcWeb-simulate
               COMMAND ${NODE_EXECUTABLE} --max-old-space-size=8192
                       ${RUST_OMC_DIR}/wasm/web-simulate-test.mjs ${_web_dir})
      set_tests_properties(omcWeb-simulate PROPERTIES LABELS omcWeb TIMEOUT 900)
    endif()
  endif()

  # OMShell web GUI (egui): in the wasm build the GUI-clients flag
  # (OM_ENABLE_GUI_CLIENTS, the Qt clients being unavailable here) selects the
  # OMShell web pages instead. Each is assembled next to a copy of the omc module
  # above so the page drives omc in-browser, and installed to
  # <datarootdir>/omc/web-omshell-<gui>/. A Node host has no DOM, so the pages are
  # built only for the browser host.
  if(_host STREQUAL "web")
    omc_rust_fmu_aot_module()
    omc_rust_fmi_driver_module()
    omc_rust_omplot_cli_module()
  endif()

  if(OM_ENABLE_GUI_CLIENTS)
    if(_host STREQUAL "web")
      omc_rust_omshell_web_page(egui OMShell-egui ${RUST_OMC_DIR}/omshell_egui/web/index.html)
      if(RUST_OMC_WEB_QT OR RUST_OMC_WEB_QT_STANDALONE)
        omc_rust_omshell_qt_web_page()
        omc_rust_omnotebook_qt_web_page()
        omc_rust_omedit_qt_web_page()
      endif()
    else()
      message(STATUS "OMShell web pages skipped: RUST_OMC_WASM_MODE is a Node host "
                     "(set web-release/web-debug to build them).")
    endif()
  endif()
endfunction()
