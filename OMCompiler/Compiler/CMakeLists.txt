# omc is built from Rust: mmtorust transpiles the MetaModelica sources and cargo
# builds them (see .cmake/rust_omc.cmake). It defines the build tools and susan,
# and sets OMC_EXE to susan for the template rules.
include(${CMAKE_CURRENT_SOURCE_DIR}/.cmake/rust_omc.cmake)
if(RUST_OMC_PREBUILT_CDYLIB)
  # GUI-only build against a prebuilt Rust omc (split CI stage 2): a stage-1
  # build already produced the cdylib + the generated Qt API sources, handed
  # over via RUST_OMC_PREBUILT_CDYLIB / RUST_OMC_PREBUILT_SCRIPTING_API_QT_DIR.
  # Skip susan, mmtorust and the whole codegen — no cargo runs here; only the
  # Qt GUI clients (and the C/C++ simulation runtime they link) are built. This
  # lets the GUI compile in parallel with the testsuite off the stage-1 cdylib.
  omc_rust_setup_omedit()
else()
  # Compiler/Template/*.mo from the templates; populates TPL_OUTPUT_MO_FILES.
  include(${CMAKE_CURRENT_SOURCE_DIR}/.cmake/template_compilation.cmake)
  # The MetaModelica sources mmtorust transpiles (OMC_MM_ALWAYS_SOURCES /
  # OMC_MM_BACKEND_SOURCES).
  include(${CMAKE_CURRENT_SOURCE_DIR}/.cmake/meta_modelica_source_list.cmake)
  # Full transpile (mmtorust) + the rust_scripting_api target, and — unless this
  # is the wasm/web build — the native rust_omc / rust_libopenmodelica artifacts.
  omc_rust_setup_codegen()
  if(OM_OMC_WASM)
    # Web target: build only the wasm bundle (cargo wasm + wasm-bindgen). The
    # native artifacts and GUI clients are skipped (OM_OMC_WASM forces the
    # clients off at top level), so `make all` produces just the wasm bundle.
    omc_rust_setup_wasm()
  elseif(OM_ENABLE_GUI_CLIENTS)
    # The OpenModelicaCompiler target the Qt GUI clients link.
    omc_rust_setup_omedit()
  endif()
endif()
# The simulation runtime angle-includes omc_config.unix.h.
include(${CMAKE_CURRENT_SOURCE_DIR}/.cmake/omc_config_unix.cmake)
# Util/Autoconf.mo, which mmtorust transpiles: without it the hand-written
# OMSimulatorExt.rs (`use crate::Autoconf;`) does not build. Only the package has
# to parse, Autoconf.rs is hand-maintained, so the values do not matter. The only
# @vars@ outside strings are OMC_TARGET_ARCH_IS_64 and WITH_HWLOC (set by
# omc_config_unix.cmake) and BSTATIC (set here). Written to the build tree
# (RUST_AUTOCONF_MO, from rust_omc.cmake); the two mmtorust source lists redirect
# their Util/Autoconf.mo entry to it. Only mmtorust reads it.
if(NOT RUST_OMC_PREBUILT_CDYLIB)
  set(BSTATIC "false")
  configure_file(${CMAKE_CURRENT_SOURCE_DIR}/Util/Autoconf.mo.in
                 ${RUST_AUTOCONF_MO} @ONLY)
endif()
