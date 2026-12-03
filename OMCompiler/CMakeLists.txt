cmake_minimum_required(VERSION 3.14)
project(OMCompiler C CXX)

# For now, unless explicitly specified otherwise, we set install component simrt
# for everything installed from the OMCompiler directory. There are some places that
# modify this explicitly, e.g., the omc compiler ('COMPONENT omc') and the cpp runtime
# (COMPONENT simrtcpp). The FMU export sources and libraries are installed under this default:
# they are only ever used by omc-generated code, so they are not a component of their own.
set(CMAKE_INSTALL_DEFAULT_COMPONENT_NAME simrt)

## OPTIONS #################################################################################################

omc_option(OM_OMC_ENABLE_FORTRAN "Enable Fortran support. Fortran is required if you enable IPOPT support." ON)
# Fortran is only needed by the C simulation runtime (MOO / old optimization),
# which the wasm/web bundle does not build — so don't require a Fortran compiler
# in wasm mode even though the option stays nominally ON.
if(OM_OMC_ENABLE_FORTRAN AND NOT OM_OMC_WASM)
  enable_language(Fortran)
endif()


omc_option(OM_OMC_ENABLE_MOO "Should we enable dynamic optimization support with MOO." ON)
if(OM_OMC_ENABLE_MOO AND NOT OM_OMC_ENABLE_FORTRAN)
  message(FATAL_ERROR "Building MOO requires Fortran support (-DOM_OMC_ENABLE_FORTRAN) to be enabled. "
                      "You can disable MOO by adding -DOM_OMC_ENABLE_MOO=OFF to the CMake configure command.")
endif()

omc_option(OM_OMC_ENABLE_OPTIMIZATION "Should we enable dynamic optimization support with the old Optimization Runtime." ON)
if(OM_OMC_ENABLE_OPTIMIZATION AND NOT OM_OMC_ENABLE_FORTRAN AND NOT OM_OMC_ENABLE_MOO)
  message(FATAL_ERROR "The old Optimization Runtime requires Fortran support (-DOM_OMC_ENABLE_FORTRAN) to be enabled and depends on MOO. "
                      "You can disable the old Optimization Runtime by adding -DOM_OMC_ENABLE_OPTIMIZATION=OFF to the CMake configure command. "
                      "You can disable MOO by adding -DOM_OMC_ENABLE_MOO=OFF to the CMake configure command. ")
endif()

omc_option(OM_OMC_ENABLE_PRIMME "Should we enable sparse singular value support with PRIMME." ON)
# primme_eigs.h declares its complex entry points with C99 `double complex`, which
# MSVC has not got, so it does not parse under clang-cl. Only backs -lv=LOG_NLS_SVD.
if(MSVC AND OM_OMC_ENABLE_PRIMME)
  message(STATUS "PRIMME does not build with MSVC (C99 complex in its public header); disabling it.")
  set(OM_OMC_ENABLE_PRIMME OFF)
endif()

omc_option(OM_OMC_ENABLE_COLPACK "Should we enable graph coloring with ColPack." ON)

omc_option(OM_OMC_ENABLE_CPP_RUNTIME "Enable, build, and install the C++ simulation runtime libraries." ON)

omc_option(OM_OMC_ENABLE_C_RUNTIME "Build libSimulationRuntimeC, the C simulation runtime --simCodeTarget=C links." ON)

# Its own switch because it is the last thing in the C runtime tree needing
# oneTBB, which a cross build has no reason to acquire.
omc_option(OM_OMC_ENABLE_PARMODELICA "Enable, build, and install the ParModelica (--parmodauto) runtime." ON)

# OFF builds only the simulation runtime: what cross-compiling the target side
# wants, since the compiler runs on -- and is built for -- the build host. Also
# skips its host-only prerequisites (a JDK and ANTLR for the parser, libintl).
omc_option(OM_OMC_ENABLE_COMPILER "Build the omc compiler itself, not just the simulation runtime." ON)

omc_option(OM_OMC_USE_LAPACK "Should we use lapack." ON)

# Build the Rust (mmtorust) omc port instead of the bootstrapped C omc. When ON,
# the compiler is produced by transpiling the MetaModelica sources to Rust and
# `cargo build`ing them (see Compiler/.cmake/rust_omc.cmake); bomc/omc are never
# compiled from C. The simulation/function runtime C libraries are still built.
omc_option(OM_OMC_ENABLE_RUST "Build the Rust (mmtorust) omc port instead of the bootstrapped C omc." OFF)

# A native omc (C or Rust) that runs Susan and translates the MetaModelica sources
# in place of bomc, which a cross build of the C omc cannot run.
set(OM_OMC_HOST_EXECUTABLE "" CACHE FILEPATH "omc for the build host to translate the compiler sources with instead of bomc.")
omc_add_to_report(OM_OMC_HOST_EXECUTABLE)
# The compiler sources as translated to C for this target by a native build of
# the same revision (for MSVC: its generate-msvc-c-sources target). Nothing is
# then translated here.
set(OM_OMC_PREBUILT_C_SOURCES "" CACHE PATH "Directory holding the translated compiler sources (*.c, *.h) to build instead.")
omc_add_to_report(OM_OMC_PREBUILT_C_SOURCES)
if(CMAKE_CROSSCOMPILING AND OM_OMC_ENABLE_COMPILER AND NOT OM_OMC_ENABLE_RUST AND NOT OM_OMC_HOST_EXECUTABLE AND NOT OM_OMC_PREBUILT_C_SOURCES)
  message(FATAL_ERROR "Cross-compiling the C omc needs -DOM_OMC_PREBUILT_C_SOURCES=<dir> or -DOM_OMC_HOST_EXECUTABLE=<native omc>.")
endif()

# libOMCDLL: the omc C-API wrapper library (Compiler/omcCAPI). Lets external
# programs drive omc in-process (InitOMC/SendCommand/...). Windows releases used
# to ship it; keep that the default there, opt-in elsewhere. The Rust omc always
# builds it (the omc_capi crate). MSVC has never built the C wrapper -> default
# OFF there too.
if(WIN32 AND NOT MSVC)
  set(OM_OMC_BUILD_OMCDLL_DEFAULT ON)
else()
  set(OM_OMC_BUILD_OMCDLL_DEFAULT OFF)
endif()
omc_option(OM_OMC_BUILD_OMCDLL "Build libOMCDLL, the omc C-API wrapper library (InitOMC/SendCommand/...)." ${OM_OMC_BUILD_OMCDLL_DEFAULT})


# Remove -DNDEBUG from release build command lines. The reason is that -DNDEBUG completely
# removes assert(...) statements. We have some assert statements with side effects. Of course,
# these should be removed and the flag enabled so that we can benefit from removing asserts from
# libraries and standard headers.
string(REPLACE "-DNDEBUG" "" CMAKE_CXX_FLAGS_RELWITHDEBINFO "${CMAKE_CXX_FLAGS_RELWITHDEBINFO}")
string(REPLACE "-DNDEBUG" "" CMAKE_CXX_FLAGS_RELEASE "${CMAKE_CXX_FLAGS_RELEASE}")

string(REPLACE "-DNDEBUG" "" CMAKE_C_FLAGS_RELWITHDEBINFO "${CMAKE_C_FLAGS_RELWITHDEBINFO}")
string(REPLACE "-DNDEBUG" "" CMAKE_C_FLAGS_RELEASE "${CMAKE_C_FLAGS_RELEASE}")

## Add a config library for OMC. They will provide access to common config headres such as
## config.h, version.h ... These headers, right now for us, are in 'OMCompiler' directory. So
## by linking to this library you get the include directories.
add_library(omc_config INTERFACE)
add_library(omc::config ALIAS omc_config)
if(WIN32)
  if(DEFINED ENV{MSYSTEM_PREFIX})
    string(FIND $ENV{MSYSTEM_PREFIX} "ucrt64" IS_UCRT64)
    if(IS_UCRT64)
      target_compile_definitions(omc_config INTERFACE UCRT64)
      message(STATUS "omc_config.h: CONFIG_OPENMODELICA_SPEC_PLATFORM=ucrt64")
    endif()
  endif()
endif()
# Build dir first: it holds the CMake-generated omc_config.unix.h (a stale copy
# may linger in the source dir); source dir provides omc_config.h itself.
target_include_directories(omc_config INTERFACE ${OMCompiler_BINARY_DIR} ${CMAKE_CURRENT_SOURCE_DIR})

# omc_config.h quote-includes revision.h on the MinGW/MSVC branch, so everything
# linking omc::config needs it — including the simulation runtime, which is built
# in Rust mode too. Generated here rather than in Compiler/runtime/CMakeLists.txt,
# which Compiler/CMakeLists.txt's Rust early return() skips. SOURCE_REVISION comes
# from cmake/omc_git_revision.cmake. Written in-source next to omc_config.h, where
# the quoted include finds it ahead of any -I.
configure_file(${CMAKE_CURRENT_SOURCE_DIR}/revision.h.in ${CMAKE_CURRENT_SOURCE_DIR}/revision.h)


## Subdirectories ##########################################################################################
# SuiteSparse writes SuiteSparse_config.h into its shared source tree. Pin its
# Fortran name mangling so that the header does not depend on which platform
# configured last.
set(SUITESPARSE_C_TO_FORTRAN "(name,NAME) name##_" CACHE STRING "C to Fortran name mangling" FORCE)

# The FMI platform tuples, which name the binaries/<platform> subdirectory omc
# looks in when importing an FMU. FMIL's fmiplatform.cmake takes the OS from the
# *host* and the architecture from the target, so a cross build gets a tuple that
# describes neither (`x86_64-linux` in a darwin build). Seeded here from the
# target alone; a -DFMILIB_FMI<n>_PLATFORM= on the command line still wins, since
# these are not FORCEd and it reaches the cache first.
if(WIN32)
  set(_fmi12_os "win")
else()
  string(TOLOWER "${CMAKE_SYSTEM_NAME}" _fmi12_os)
endif()
string(TOLOWER "${CMAKE_SYSTEM_NAME}" _fmi3_os)
if(CMAKE_SIZEOF_VOID_P EQUAL 4)
  set(_fmi12_bits "32")
else()
  set(_fmi12_bits "64")
endif()
string(TOLOWER "${CMAKE_SYSTEM_PROCESSOR}" _fmi3_arch)
if(_fmi3_arch MATCHES "^(arm64|aarch64)$")
  set(_fmi3_arch "aarch64")
elseif(_fmi3_arch MATCHES "^(arm32|aarch32)$")
  set(_fmi3_arch "aarch32")
elseif(_fmi3_arch MATCHES "^(amd64|ia64|em64t|x86_64)$")
  set(_fmi3_arch "x86_64")
endif()
set(FMILIB_FMI1_PLATFORM "${_fmi12_os}${_fmi12_bits}" CACHE STRING "FMI 1.0 platform tuple")
set(FMILIB_FMI2_PLATFORM "${_fmi12_os}${_fmi12_bits}" CACHE STRING "FMI 2.0 platform tuple")
set(FMILIB_FMI3_PLATFORM "${_fmi3_arch}-${_fmi3_os}" CACHE STRING "FMI 3.0 platform tuple")

# The C/C++ 3rd-party libraries (fmilib, libzmq, lapack, …) are linked only by the
# native omc artifacts and the simulation runtime. The wasm/web bundle uses none
# of them (the cdylib is built --no-default-features), so skip them in wasm mode.
if(NOT OM_OMC_WASM)
  omc_add_subdirectory(3rdParty)
  # The libraries install the headers they configure for the target next to the
  # others. Move them to OM_INSTALL_ARCH_INCLUDEDIR, after the rules above ran.
  foreach(_om_header fmilib_config.h suitesparse/SuiteSparse_config.h sundials/sundials/sundials_config.h)
    install(CODE "
      set(_from \"\$ENV{DESTDIR}\${CMAKE_INSTALL_PREFIX}/${CMAKE_INSTALL_INCLUDEDIR}/${_om_header}\")
      set(_to \"\$ENV{DESTDIR}\${CMAKE_INSTALL_PREFIX}/${OM_INSTALL_ARCH_INCLUDEDIR}/${_om_header}\")
      if(EXISTS \"\${_from}\")
        get_filename_component(_to_dir \"\${_to}\" DIRECTORY)
        file(MAKE_DIRECTORY \"\${_to_dir}\")
        file(RENAME \"\${_from}\" \"\${_to}\")
      endif()")
  endforeach()
endif()

# The User's Guide that the messages of Compile.bat, msvc_env.bat and wsl-build.sh link to.
if(WIN32)
  file(WRITE ${CMAKE_CURRENT_BINARY_DIR}/usersguide-url.txt "${OM_USERSGUIDE_URL}\r\n")
  install(FILES ${CMAKE_CURRENT_BINARY_DIR}/usersguide-url.txt DESTINATION ${CMAKE_INSTALL_DATAROOTDIR}/omc/scripts)
endif()

# How omc builds against this runtime with another toolchain (SimCodeFunctionUtil.targetToolchain):
# --target=wsl reads it from the Linux runtime, --target=gcc of an MSVC omc from its own. The
# flags are the defaults of the Rust omc for Linux and Windows (System.rs).
if(UNIX AND NOT APPLE AND NOT OM_OMC_WASM)
  include(${CMAKE_CURRENT_SOURCE_DIR}/Compiler/runtime/rt_ldflags_generated_code.cmake)
  set(_om_x86_cflags "")
  if(CMAKE_SYSTEM_PROCESSOR MATCHES "^(x86_64|AMD64|amd64)$")
    set(_om_x86_cflags " -mfpmath=sse")
  endif()
  file(WRITE ${CMAKE_CURRENT_BINARY_DIR}/toolchain.txt
       "cflags=-DOM_HAVE_PTHREADS -fPIC -falign-functions -fwrapv${_om_x86_cflags} -fno-dollars-in-identifiers -Wno-parentheses-equality \${MODELICAUSERCFLAGS}\n"
       "ldflags=\n"
       "exeext=\n"
       "dllext=.so\n"
       "ldflags_runtime_sim=${RT_LDFLAGS_GENERATED_CODE_SIM}\n"
       "ldflags_runtime_sim_rust=${RT_LDFLAGS_GENERATED_CODE_SIM_RUST}\n")
  install(FILES ${CMAKE_CURRENT_BINARY_DIR}/toolchain.txt DESTINATION ${CMAKE_INSTALL_LIBDIR})
elseif(MSVC AND OM_OMC_ENABLE_C_RUNTIME)
  # A MinGW compiler for the UCRT links the import libraries of this build. They are named in
  # full: -lSimulationRuntimeRust would find the static libSimulationRuntimeRust.a first.
  include(${CMAKE_CURRENT_SOURCE_DIR}/Compiler/runtime/rt_ldflags_generated_code.cmake)
  set(_om_x86_cflags "")
  if(CMAKE_SYSTEM_PROCESSOR MATCHES "^(x86_64|AMD64|amd64)$")
    set(_om_x86_cflags " -mstackrealign -msse2 -mfpmath=sse")
  endif()
  string(REGEX REPLACE "([^ ]+\\.lib)" "-l:\\1" _om_mingw_sim "${RT_LDFLAGS_GENERATED_CODE_SIM}")
  string(REGEX REPLACE "([^ ]+\\.lib)" "-l:\\1" _om_mingw_sim_rust "${RT_LDFLAGS_GENERATED_CODE_SIM_RUST}")
  file(WRITE ${CMAKE_CURRENT_BINARY_DIR}/toolchain.txt
       "cflags=-DOM_HAVE_PTHREADS -DOMC_UCRT_RUNTIME -Wno-parentheses-equality -falign-functions -fwrapv${_om_x86_cflags} \${MODELICAUSERCFLAGS}\n"
       "ldflags=\n"
       "exeext=.exe\n"
       "dllext=.dll\n"
       "ldflags_runtime_sim=${_om_mingw_sim} -l:omcmingwcompat.lib\n"
       "ldflags_runtime_sim_rust=${_om_mingw_sim_rust} -l:omcmingwcompat.lib\n")
  install(FILES ${CMAKE_CURRENT_BINARY_DIR}/toolchain.txt DESTINATION ${CMAKE_INSTALL_LIBDIR})
endif()

# What a link line naming libfmilib.a needs besides it (Autoconf.fmilibLibs), i.e. the code of an
# imported FMU. FMIL merges only the expat and minizip it builds itself into the archive, so with
# OM_USE_SYSTEM_EXPAT/OM_USE_SYSTEM_MINIZIP their XML_* and unz* functions are left undefined.
# Full paths, as for HDF5, not -lexpat/-lminizip: those need the -dev packages' symlinks, which
# an installed omc does not otherwise require. The soname link (libexpat.so.1) rather than the file
# it points to, which a minor update of the library renames. A system minizip brings its zlib.
function(om_fmilib_soname_path lib out)
  file(REAL_PATH "${lib}" _real)
  string(REGEX REPLACE "(\\.so\\.[0-9]+)\\..*$" "\\1" _soname "${_real}")
  if(EXISTS "${_soname}")
    set(${out} "${_soname}" PARENT_SCOPE)
  else()
    set(${out} "${_real}" PARENT_SCOPE)
  endif()
endfunction()
set(_om_fmilib_libs "")
if(OM_USE_SYSTEM_EXPAT AND TARGET EXPAT::EXPAT)
  # FindEXPAT keeps the path in a per-configuration variable; the target has it either way.
  get_target_property(_om_fmilib_expat EXPAT::EXPAT IMPORTED_LOCATION_RELEASE)
  if(NOT _om_fmilib_expat)
    get_target_property(_om_fmilib_expat EXPAT::EXPAT IMPORTED_LOCATION)
  endif()
  if(_om_fmilib_expat)
    om_fmilib_soname_path("${_om_fmilib_expat}" _om_fmilib_expat)
    list(APPEND _om_fmilib_libs "${_om_fmilib_expat}")
  endif()
endif()
if(OM_USE_SYSTEM_MINIZIP AND OM_MINIZIP_LIBRARY)
  om_fmilib_soname_path("${OM_MINIZIP_LIBRARY}" _om_fmilib_minizip)
  list(APPEND _om_fmilib_libs "${_om_fmilib_minizip}")
endif()
string(REPLACE ";" " " _om_fmilib_libs "${_om_fmilib_libs}")
set(OMC_FMILIB_LDFLAGS "${_om_fmilib_libs}" CACHE INTERNAL
    "Libraries a link line naming fmilib needs besides it, space-separated.")


# These flags are set after 3rdParty is added so they do not affect 3rdParty libraries.
if (CMAKE_CXX_COMPILER_ID STREQUAL "GNU" OR CMAKE_CXX_COMPILER_ID STREQUAL "Clang" OR CMAKE_CXX_COMPILER_ID STREQUAL "AppleClang")
  # Disallow implicit function declarations: ensures include directories are handled properly.
  # Excluded from 3rdParty because FMILib uses implicit function declarations due to missing
  # #defines from bad configuration.
  add_compile_options($<$<COMPILE_LANGUAGE:C>:-Werror=implicit-function-declaration>)
  add_compile_options($<$<COMPILE_LANGUAGE:C>:-Werror=incompatible-pointer-types>)
  # VLAs are a C99/GCC extension not supported by MSVC; catching them prevents portability issues.
  add_compile_options($<$<COMPILE_LANGUAGE:C>:-Werror=vla>)
endif()

# The C simulation/function runtime libraries are dlopened by the native omc and
# installed alongside it; the wasm/web bundle does not use them, so skip them in
# wasm mode (leaving `make all` to build only the wasm target).
if(NOT OM_OMC_WASM)
  omc_add_subdirectory(SimulationRuntime)
endif()
# The static libraries that generated code links: lld, as MinGW linker (toolchain.txt), fails
# on the MSVC libraries their object files would name.
if(MSVC)
  foreach(_om_lib zlib ModelicaExternalC ModelicaIO ModelicaMatIO ModelicaStandardTables)
    if(TARGET ${_om_lib})
      target_compile_options(${_om_lib} PRIVATE /Zl)
    endif()
  endforeach()
endif()
# The ANTLR Modelica parser (omparse) is part of the C omc toolchain only — the
# Rust omc port has its own parser and does not link it. It also pulls in the C
# compiler runtime (omc::compiler::runtime), which the Rust build deliberately
# does not build. Skip it in Rust mode.
if(NOT OM_OMC_ENABLE_RUST AND OM_OMC_ENABLE_COMPILER)
  omc_add_subdirectory(Parser)
endif()
# Before Compiler: rust_omc.cmake puts these archives in the omc cdylib's cargo
# environment, and SimulationRuntime/rust in libSimulationRuntimeRust's.
if(NOT OM_OMC_WASM AND NOT RUST_OMC_PREBUILT_CDYLIB)
  include(${CMAKE_CURRENT_SOURCE_DIR}/SimulationRuntime/rust/native_solver_archives.cmake)
endif()
if(OM_OMC_ENABLE_COMPILER)
  omc_add_subdirectory(Compiler)
else()
  # The runtime angle-includes omc_config.unix.h, generated under Compiler/.
  include(${CMAKE_CURRENT_SOURCE_DIR}/Compiler/runtime/omc_config_unix.cmake)
endif()
# libSimulationRuntimeRust, what `--simCodeTarget=C+Rust` links. After Compiler,
# which is where the Rust working copy and cargo target directory are set up
# (rust_omc.cmake) when omc is the Rust port.
# Skipped where the rest of the simulation runtime is: the wasm bundle does not
# use it, and the GUI-only stage builds against a prebuilt cdylib.
if(NOT OM_OMC_WASM AND NOT RUST_OMC_PREBUILT_CDYLIB)
  omc_add_subdirectory(SimulationRuntime/rust)
endif()
# share/doc/omc/testmodels: files only, installed by every native omc.
if(NOT OM_OMC_WASM)
  omc_add_subdirectory(Examples)
endif()
