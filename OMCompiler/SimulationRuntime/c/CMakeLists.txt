cmake_minimum_required(VERSION 3.21)

project(OpenModelicaSimulationRuntimeC LANGUAGES C CXX)

### Standards ###############################################################################################
## Set the C standard to use.
set(CMAKE_C_STANDARD 17)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_C_EXTENSIONS OFF)
## glibc and musl hide POSIX and XSI declarations, e.g. realpath, in strict ISO C mode.
if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
  add_compile_definitions(_XOPEN_SOURCE=700)
endif()

## Enforce standards as strictly as possible
if(NOT MSVC)
  add_compile_options(-Wpedantic -pedantic-errors)
  # An Integer overflow wraps around (two's complement).
  add_compile_options(-fwrapv)
  # Clang puts designated-initializer warnings under -Werror=c23-extensions and
  # -Wc++20-extensions / -Wc++23-extensions (warning-level, not
  # extension-level), so -pedantic-errors alone does not promote them to errors.
  if(CMAKE_C_COMPILER_ID MATCHES "Clang")
    add_compile_options("$<$<COMPILE_LANGUAGE:C>:-Werror=c23-extensions>")
  endif ()
  if(CMAKE_CXX_COMPILER_ID MATCHES "Clang")
    add_compile_options(
      "$<$<COMPILE_LANGUAGE:CXX>:-Werror=c++20-extensions>"
      "$<$<COMPILE_LANGUAGE:CXX>:-Werror=c++23-extensions>"
    )
  endif()
endif()

# Coverage instrumentation (-DOM_ENABLE_COVERAGE=ON), applied directory-wide so
# every target defined here and in every add_subdirectory() below is covered.
# See cmake/modules/OpenModelicaCoverage.cmake.
if(OM_ENABLE_COVERAGE)
  add_compile_options(${OM_COVERAGE_COMPILE_OPTIONS})
  add_compile_definitions(${OM_COVERAGE_COMPILE_DEFINITIONS})
  add_link_options(--coverage)
endif()

# ######################################################################################################################
# INTERFACE target
# Other targets can link to this interface to get the include path transitively.
add_library(OpenModelicaRuntimeCInterface INTERFACE)
add_library(omc::simrt::runtime::headers ALIAS OpenModelicaRuntimeCInterface)

set(OMC_SIMRT_PUBLIC_HEADERS
  "ModelicaUtilities.h"
  "omc_dll.h"
  "omc_inline.h"
  "omc_simulation_settings.h"
  "openmodelica_func.h"
  "openmodelica_types.h"
  "openmodelica.h"
  "simulation_data.h"
)

target_include_directories(OpenModelicaRuntimeCInterface
  INTERFACE
    ${CMAKE_CURRENT_SOURCE_DIR}
    ${CMAKE_CURRENT_SOURCE_DIR}/gc
)

# The macros of omc_gc.h keep threadData in a pthread key.
target_link_libraries(OpenModelicaRuntimeCInterface
  INTERFACE
    OMCPThreads::OMCPThreads
)

set_target_properties(OpenModelicaRuntimeCInterface PROPERTIES
  PUBLIC_HEADER "${OMC_SIMRT_PUBLIC_HEADERS}"
)

install(
  FILES ${OMC_SIMRT_PUBLIC_HEADERS}
  DESTINATION ${CMAKE_INSTALL_INCLUDEDIR}/c
)

# ######################################################################################################################
# Library: OpenModelicaRuntimeC

add_subdirectory(gc)
add_subdirectory(util)

# Static with MSVC: as its own DLL every global it shares with
# SimulationRuntimeC would cross a DLL boundary, and the consumers inside this
# project are not compiled with IMPORT_INTO.
if(MSVC)
  add_library(OpenModelicaRuntimeC STATIC)
else()
  add_library(OpenModelicaRuntimeC SHARED)
endif()

add_library(omc::simrt::runtime ALIAS OpenModelicaRuntimeC)

target_link_libraries(OpenModelicaRuntimeC
  PUBLIC
    omc::simrt::runtime::gc
    omc::simrt::runtime::util
)

# Add the define WIN32_LEAN_AND_MEAN to this lib and anything that links to it.
# The reason is that the define tells windows.h not to include winsock.h. We want
# to use winsock2.h in some 3rdParty libraries and the two can not be used simultaneously.
# winsock2.h is backwards compatible with winsock.h.
target_compile_definitions(OpenModelicaRuntimeC PUBLIC WIN32_LEAN_AND_MEAN)

target_link_libraries(OpenModelicaRuntimeC PUBLIC OMCPThreads::OMCPThreads)
target_link_libraries(OpenModelicaRuntimeC PUBLIC omc::simrt::runtime::headers)
if(CMAKE_SYSTEM_NAME STREQUAL "FreeBSD")
  # backtrace()
  target_link_libraries(OpenModelicaRuntimeC PUBLIC execinfo)
endif()

if(MINGW)
  target_link_libraries(OpenModelicaRuntimeC PUBLIC dbghelp)
  target_link_options(OpenModelicaRuntimeC PRIVATE  -Wl,--export-all-symbols)
elseif(MSVC)
  set_target_properties(OpenModelicaRuntimeC PROPERTIES WINDOWS_EXPORT_ALL_SYMBOLS true)
endif()

install(TARGETS OpenModelicaRuntimeC
  COMPONENT omc)

# The ffi/ DLLs the Rust omc loads import ModelicaUtilities from a DLL, so MSVC
# needs a shared copy as well. Its import library and PDB get their own names so
# that they do not replace the static library's.
if(MSVC)
  add_library(OpenModelicaRuntimeC_shared SHARED)
  target_link_libraries(OpenModelicaRuntimeC_shared
    PUBLIC
      omc::simrt::runtime::gc
      omc::simrt::runtime::util
      OMCPThreads::OMCPThreads
      omc::simrt::runtime::headers
  )
  target_compile_definitions(OpenModelicaRuntimeC_shared
    PUBLIC WIN32_LEAN_AND_MEAN
    INTERFACE IMPORT_INTO=1)
  set_target_properties(OpenModelicaRuntimeC_shared PROPERTIES
    OUTPUT_NAME OpenModelicaRuntimeC
    ARCHIVE_OUTPUT_NAME OpenModelicaRuntimeC_shared
    PDB_NAME OpenModelicaRuntimeC_shared
    WINDOWS_EXPORT_ALL_SYMBOLS true)
  install(TARGETS OpenModelicaRuntimeC_shared
    COMPONENT omc)
  add_library(omc::simrt::runtime::shared ALIAS OpenModelicaRuntimeC_shared)
else()
  add_library(omc::simrt::runtime::shared ALIAS OpenModelicaRuntimeC)
endif()


# ######################################################################################################################
# Library: SimulationRuntimeC (--simCodeTarget=C). The subdirectories install
# their headers either way; the code --simCodeTarget=C+Rust generates includes them too.

add_subdirectory(dataReconciliation)
add_subdirectory(linearization)
add_subdirectory(math-support)
if(OM_OMC_ENABLE_MOO)
  add_subdirectory(moo)
endif()
if(OM_OMC_ENABLE_OPTIMIZATION)
  add_subdirectory(optimization)
endif()
add_subdirectory(simulation)

if(OM_OMC_ENABLE_C_RUNTIME)
  add_library(SimulationRuntimeC SHARED)
  add_library(omc::simrt::simruntime ALIAS SimulationRuntimeC)

  target_link_libraries(SimulationRuntimeC
    PUBLIC
      omc::simrt::simruntime::dataReconciliation
      omc::simrt::simruntime::linearization
      omc::simrt::simruntime::math-support
      omc::simrt::simruntime::simulation
  )
  if(OM_OMC_ENABLE_MOO)
    target_link_libraries(SimulationRuntimeC
      PUBLIC
        omc::simrt::simruntime::moo
    )
  endif()
  if(OM_OMC_ENABLE_OPTIMIZATION)
    target_link_libraries(SimulationRuntimeC
      PUBLIC
        omc::simrt::simruntime::optimization
    )
  endif()

  if(WIN32)
    target_link_libraries(SimulationRuntimeC PUBLIC wsock32)
  endif()

  if(MINGW)
    target_link_options(SimulationRuntimeC PRIVATE  -Wl,--export-all-symbols)
  elseif(MSVC)
    set_target_properties(SimulationRuntimeC PROPERTIES WINDOWS_EXPORT_ALL_SYMBOLS true)
    # WINDOWS_EXPORT_ALL_SYMBOLS only scans the target's own objects, so the
    # static OpenModelicaRuntimeC's symbols would sit
    # in the DLL unexported. Put those objects in it directly.
    target_sources(SimulationRuntimeC PRIVATE
      $<TARGET_OBJECTS:OpenModelicaRuntimeCUtil>
      $<TARGET_OBJECTS:OpenModelicaRuntimeCGC>)
  endif(MINGW)

  if(OM_OMC_ENABLE_COLPACK)
    target_compile_definitions(SimulationRuntimeC PRIVATE OMC_HAVE_COLPACK)
    target_link_libraries(SimulationRuntimeC PUBLIC omc::3rd::colpack)
  endif()

  target_include_directories(SimulationRuntimeC
    PUBLIC ${CMAKE_CURRENT_SOURCE_DIR}
  )

  install(TARGETS SimulationRuntimeC)
endif()


# ######################################################################################################################
# Library: omcmingwcompat, for --target=clang of an MSVC build (see toolchain.txt in OMCompiler/CMakeLists.txt).
if(MSVC AND OM_OMC_ENABLE_C_RUNTIME)
  add_library(omcmingwcompat STATIC util/omc_mingw_compat.c)
  target_compile_options(omcmingwcompat PRIVATE /GS- /Zl)
  install(TARGETS omcmingwcompat)
endif()

# ######################################################################################################################
# omc_launcher: the executable of a model that omc links as a shared library
# with lld.
if(OM_OMC_ENABLE_C_RUNTIME)
  add_executable(omc_launcher linker/omc_launcher.c)
  target_link_libraries(omc_launcher PRIVATE ${CMAKE_DL_LIBS})
  if(MINGW)
    # The entry point is wmain.
    target_link_options(omc_launcher PRIVATE -municode)
  endif()
  install(TARGETS omc_launcher RUNTIME DESTINATION ${CMAKE_INSTALL_LIBDIR})
endif()

# The exports of the C runtime DLLs, from which omc makes the import libraries
# of an FMU for Windows (linker/windows/make-defs.py).
install(FILES linker/windows/ucrtbase.def linker/windows/vcruntime140.def linker/windows/kernel32.def linker/windows/oldnames.txt
        DESTINATION ${CMAKE_INSTALL_DATAROOTDIR}/omc/runtime/c/windows)


# ######################################################################################################################
# include the configuration for (source code) FMI runtime and generate RuntimeSources.mo
# This is separated into another file just for clarity. Once it is cleaned up and organized
# it can be brought back here.
include(cmake/source_code_fmu_config.cmake)
configure_file(${CMAKE_CURRENT_SOURCE_DIR}/RuntimeSources.mo.cmake ${CMAKE_CURRENT_SOURCE_DIR}/RuntimeSources.mo)

# ######################################################################################################################
# Add C Simulation Runtime unit tests
# Build with target "ctestsuite-depends"
# Run test with ctest
# They live in testsuite/, so they follow OM_ENABLE_TESTSUITE (see the top-level CMakeLists.txt).
if(OM_ENABLE_TESTSUITE AND OM_OMC_ENABLE_C_RUNTIME)
  add_subdirectory(
    ${CMAKE_SOURCE_DIR}/testsuite/CTest/SimulationRuntime/c
    ${CMAKE_BINARY_DIR}/testsuite/CTest/SimulationRuntime/c
    EXCLUDE_FROM_ALL
  )
endif()
