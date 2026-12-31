# Code coverage for the C/C++ simulation runtimes, enabled with
# -DOM_ENABLE_COVERAGE=ON.
#
# Instrumentation is applied where the sources are, so that everything defined
# in or below those directories is covered:
#   OMCompiler/SimulationRuntime/c/CMakeLists.txt
#   OMCompiler/SimulationRuntime/cpp/CMakeLists.txt
#
# This module has to be included before the instrumented subdirectories are.

omc_option(OM_ENABLE_COVERAGE "Instrument the C/C++ simulation runtimes for gcov code coverage. Needs GCC or Clang and gcovr." OFF)

if(NOT OM_ENABLE_COVERAGE)
  return()
endif()

if(NOT CMAKE_C_COMPILER_ID MATCHES "GNU|Clang" OR NOT CMAKE_CXX_COMPILER_ID MATCHES "GNU|Clang")
  message(FATAL_ERROR "OM_ENABLE_COVERAGE needs GCC or Clang for both C and C++, but got "
                       "C=${CMAKE_C_COMPILER_ID} CXX=${CMAKE_CXX_COMPILER_ID}.")
endif()

find_program(GCOVR_EXECUTABLE gcovr)
if(NOT GCOVR_EXECUTABLE)
  message(FATAL_ERROR "OM_ENABLE_COVERAGE needs gcovr, which was not found. "
                       "Install it with 'pip install gcovr' or your package manager.")
endif()

# Atomic counters because parts of the simulation runtimes are multithreaded, and threads share a translation unit's counters: without atomic
# updates, concurrent increments are lost. Separate processes need no such care -
# each keeps its own counters, and libgcov merges them into the .gcda file at
# exit - so neither ctest -j nor the number of CI stages is a reason for this.
#
# The build type's optimization level is deliberately left alone. -O0 gives
# more precise line attribution (no inlining), but the simulation runtime is on
# the hot path of every single test, so an unoptimized coverage
# build makes a testsuite run far slower. Add -O0 here if you are chasing exact
# per-line numbers and can afford it.
set(OM_COVERAGE_COMPILE_OPTIONS "--coverage;-fprofile-update=atomic" CACHE STRING
    "Compile options used to instrument the covered sources")

# The objects and .gcno files contain absolute paths, but sccache leaves the
# directories in SCCACHE_BASEDIRS out of its key and would return the objects of
# another checkout. OM_COVERAGE_TREE puts the directories back into the key.
string(SHA1 _om_coverage_tree "${CMAKE_SOURCE_DIR}:${CMAKE_BINARY_DIR}")

# OMC_GCOV_COVERAGE switches openmodelica.h's EXIT() macro to dump the gcov
# counters before it calls _exit(), which otherwise skips the atexit handler that
# writes them. Deliberately not part of OM_COVERAGE_COMPILE_OPTIONS above: that is
# a tunable cache variable, and overriding it must not silently turn this off.
set(OM_COVERAGE_COMPILE_DEFINITIONS OMC_GCOV_COVERAGE OM_COVERAGE_TREE=${_om_coverage_tree})

# The archives that --coverage links, for the linkers that do not take
# --coverage, such as the lld of --simCodeTarget=cranelift: the counter runtime,
# and on glibc libc_nonshared.a, which has the atexit the counter runtime calls.
if(CMAKE_C_COMPILER_ID MATCHES "Clang")
  execute_process(COMMAND ${CMAKE_C_COMPILER} --coverage "-###" -x c "${CMAKE_CURRENT_LIST_FILE}"
                  ERROR_VARIABLE _om_coverage_driver
                  OUTPUT_QUIET)
  string(REGEX MATCH "\"([^\"]*libclang_rt\\.profile[^\"]*)\"" _ "${_om_coverage_driver}")
  set(OM_COVERAGE_RUNTIME "${CMAKE_MATCH_1}")
else()
  execute_process(COMMAND ${CMAKE_C_COMPILER} -print-file-name=libgcov.a
                  OUTPUT_VARIABLE OM_COVERAGE_RUNTIME
                  OUTPUT_STRIP_TRAILING_WHITESPACE)
endif()
if(NOT IS_ABSOLUTE "${OM_COVERAGE_RUNTIME}" OR NOT EXISTS "${OM_COVERAGE_RUNTIME}")
  message(FATAL_ERROR "OM_ENABLE_COVERAGE: ${CMAKE_C_COMPILER} has no coverage runtime archive.")
endif()
execute_process(COMMAND ${CMAKE_C_COMPILER} -print-file-name=libc_nonshared.a
                OUTPUT_VARIABLE _om_libc_nonshared
                OUTPUT_STRIP_TRAILING_WHITESPACE)
set(OM_COVERAGE_LINK_LIBRARIES "${OM_COVERAGE_RUNTIME}")
if(IS_ABSOLUTE "${_om_libc_nonshared}" AND EXISTS "${_om_libc_nonshared}")
  string(APPEND OM_COVERAGE_LINK_LIBRARIES " ${_om_libc_nonshared}")
endif()
message(STATUS "Coverage runtime: ${OM_COVERAGE_LINK_LIBRARIES}")

# Clang writes gcov data, but only its own llvm-cov can read it back.
if(CMAKE_C_COMPILER_ID MATCHES "Clang")
  set(_default_gcov "llvm-cov gcov")
else()
  set(_default_gcov "gcov")
endif()
set(OM_COVERAGE_GCOV "${_default_gcov}" CACHE STRING
    "The gcov tool gcovr uses; has to match the compiler that built the sources")

set(OM_COVERAGE_DIR "${CMAKE_BINARY_DIR}/coverage")
# Each directory holds the *.gcno tree of this build and the counters of one
# run, possibly on another machine. gcovr adds up the counters of all of them.
set(OM_COVERAGE_SEARCH_PATHS "${CMAKE_BINARY_DIR}" CACHE STRING
    "The directories gcovr reads the coverage counters (*.gcda) from")
set(OM_COVERAGE_TITLE
    "${CMAKE_SYSTEM_NAME} ${CMAKE_C_COMPILER_ID} ${CMAKE_C_COMPILER_VERSION} Code Coverage Report"
    CACHE STRING "Title of the generated HTML coverage report")

set(_om_coverage_filter_args)
foreach(_filter "OMCompiler/SimulationRuntime/c/"
                "OMCompiler/SimulationRuntime/cpp/")
  list(APPEND _om_coverage_filter_args --filter "${CMAKE_SOURCE_DIR}/${_filter}")
endforeach()

# Needed by coverage-serve below.
find_package(Python3 COMPONENTS Interpreter REQUIRED)

file(RELATIVE_PATH _report_path "${CMAKE_BINARY_DIR}" "${OM_COVERAGE_DIR}/index.html")

add_custom_target(coverage-reset
                  COMMAND ${CMAKE_COMMAND} -DOM_COVERAGE_BINARY_DIR=${CMAKE_BINARY_DIR}
                          -P "${CMAKE_CURRENT_LIST_DIR}/OpenModelicaCoverageReset.cmake"
                  COMMENT "Discarding previously collected coverage data"
                  VERBATIM)

# gcovr 8 rejects a line hit more often than a threshold as "suspicious": GCC
# bug 68080 turns racing counter updates into garbage counts, and gcovr aborts
# the whole report on the first one. Here the counters are atomic
# (-fprofile-update=atomic), so large counts are real - the array indexing in
# base_array.c alone runs well past ten billion times over the testsuite. Raise
# the threshold far above anything a real run reaches rather than turning the
# check off, so the near-2^64 values that bug actually produces still get caught.
# Older gcovr (7.x) has neither the check nor the option, and rejects options it
# does not know, so only pass it where gcovr offers it.
execute_process(COMMAND ${GCOVR_EXECUTABLE} --help
                OUTPUT_VARIABLE _om_gcovr_help
                ERROR_QUIET)
set(_om_coverage_gcovr_threshold_args)
if(_om_gcovr_help MATCHES "--gcov-suspicious-hits-threshold")
  list(APPEND _om_coverage_gcovr_threshold_args
       --gcov-suspicious-hits-threshold 281474976710656) # 2^48
endif()

add_custom_target(coverage-report
                  COMMAND ${CMAKE_COMMAND} -E make_directory "${OM_COVERAGE_DIR}"
                  COMMAND ${GCOVR_EXECUTABLE}
                          --root "${CMAKE_SOURCE_DIR}"
                          ${_om_coverage_filter_args}
                          --gcov-executable "${OM_COVERAGE_GCOV}"
                          # A source the .gcno names can be missing where the
                          # report is produced (as in CI). Without these gcov
                          # gives up on the whole .gcda.
                          --gcov-ignore-errors=source_not_found
                          --gcov-ignore-errors=no_working_dir_found
                          # An inline function in a header is reported at
                          # different lines by the translation units that
                          # included it (initializeNLScsvData, ...).
                          # gcovr's default 'strict' treats that as an error,
                          # gives up on the file, and retries in every
                          # candidate working directory - littering each one
                          # with leftover .gcov files on the way.
                          --merge-mode-functions=merge-use-line-min
                          # Large but real counts; see above.
                          ${_om_coverage_gcovr_threshold_args}
                          --exclude-unreachable-branches
                          --exclude-throw-branches
                          --print-summary
                          --html-title "${OM_COVERAGE_TITLE}"
                          --html-details "${OM_COVERAGE_DIR}/index.html"
                          --cobertura "${OM_COVERAGE_DIR}/coverage.xml"
                          --cobertura-pretty
                          ${OM_COVERAGE_SEARCH_PATHS}
                  COMMENT "Writing the coverage report to ${_report_path}"
                  VERBATIM)

# Serve the report so it can be opened in a browser, including from a remote
# or container build (python3 is already a build dependency).
if(Python3_Interpreter_FOUND)
  set(OM_COVERAGE_PORT 8000 CACHE STRING "Port 'coverage-serve' listens on")
  add_custom_target(coverage-serve
                    COMMAND ${CMAKE_COMMAND} -E echo
                            "Serving the coverage report on http://localhost:${OM_COVERAGE_PORT}/ (Ctrl-C to stop)"
                    COMMAND ${Python3_EXECUTABLE} -m http.server ${OM_COVERAGE_PORT}
                            --directory "${OM_COVERAGE_DIR}"
                    USES_TERMINAL
                    VERBATIM)
endif()
