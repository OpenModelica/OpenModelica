# OM_TARGET_CPU: the CPU that the C, C++, Fortran (GNU) and Rust code of the
# build is compiled for. A CPU name that GCC, Clang and rustc share, such as
# x86-64-v2, x86-64-v3, neoverse-n1 or native. x86-64 is a -march, anything else
# a -mcpu, and zig spells the name with underscores. Empty keeps the compilers'
# defaults. The default x86-64-v2 (SSE4.2, POPCNT) is the baseline of the x86-64
# distributions.

if(APPLE AND CMAKE_OSX_ARCHITECTURES)
  set(_omc_target_arch "${CMAKE_OSX_ARCHITECTURES}")
else()
  set(_omc_target_arch "${CMAKE_SYSTEM_PROCESSOR}")
endif()
set(_omc_target_x86_64 FALSE)
if(_omc_target_arch MATCHES "^(x86_64|AMD64|amd64)$")
  set(_omc_target_x86_64 TRUE)
endif()
# MSVC's cl has no CPU names, and one flag cannot serve a universal binary.
set(_omc_target_cpu_ok TRUE)
if(CMAKE_C_COMPILER_ID STREQUAL "MSVC" OR _omc_target_arch MATCHES ";")
  set(_omc_target_cpu_ok FALSE)
endif()

set(_omc_target_cpu_default "")
if(_omc_target_x86_64 AND _omc_target_cpu_ok)
  set(_omc_target_cpu_default x86-64-v2)
endif()
set(OM_TARGET_CPU "${_omc_target_cpu_default}" CACHE STRING
    "The CPU to compile for, e.g. x86-64-v3 or native (empty: the compilers' default).")

set(OM_TARGET_CPU_FLAG "")
if(OM_TARGET_CPU)
  if(NOT _omc_target_cpu_ok)
    message(FATAL_ERROR "OM_TARGET_CPU=${OM_TARGET_CPU} needs GCC or Clang and one target architecture; set it empty.")
  endif()
  if(CMAKE_C_COMPILER MATCHES "/zig-cc$")
    string(REPLACE "-" "_" _omc_zig_cpu "${OM_TARGET_CPU}")
    set(OM_TARGET_CPU_FLAG "-mcpu=${_omc_zig_cpu}")
  elseif(_omc_target_x86_64)
    set(OM_TARGET_CPU_FLAG "-march=${OM_TARGET_CPU}")
  else()
    set(OM_TARGET_CPU_FLAG "-mcpu=${OM_TARGET_CPU}")
  endif()
  include(CheckCCompilerFlag)
  string(MAKE_C_IDENTIFIER "OMC_C_HAS${OM_TARGET_CPU_FLAG}" _omc_has_flag)
  check_c_compiler_flag("${OM_TARGET_CPU_FLAG}" ${_omc_has_flag})
  if(NOT ${_omc_has_flag})
    # GCC knows x86-64-v2 only from version 11 on.
    if(NOT OM_TARGET_CPU STREQUAL _omc_target_cpu_default)
      message(FATAL_ERROR "The C compiler does not take ${OM_TARGET_CPU_FLAG} (OM_TARGET_CPU).")
    endif()
    message(WARNING "The C compiler does not take ${OM_TARGET_CPU_FLAG}; compiling for its default CPU. Set OM_TARGET_CPU empty to silence this.")
    set(OM_TARGET_CPU "")
    set(OM_TARGET_CPU_FLAG "")
  else()
    add_compile_options(
      "$<$<COMPILE_LANGUAGE:C,CXX>:${OM_TARGET_CPU_FLAG}>"
      "$<$<AND:$<COMPILE_LANGUAGE:Fortran>,$<Fortran_COMPILER_ID:GNU>>:${OM_TARGET_CPU_FLAG}>")
  endif()
endif()
omc_add_to_report(OM_TARGET_CPU)

# omc_cargo_target_cpu_env(<out-var>): the `cmake -E env` entry that makes a
# cargo build for RUST_OMC_TARGET, or else for the host, compile for
# OM_TARGET_CPU, on top of the rustflags the environment has for that target.
# OMC_CARGO_TARGET_RUSTFLAGS (freebsd-toolchain.cmake) comes with it. Empty without
# either.
function(omc_cargo_target_cpu_env out)
  set(entry "")
  set(flags "")
  if(RUST_OMC_TARGET)
    set(flags "${OMC_CARGO_TARGET_RUSTFLAGS}")
  endif()
  if(OM_TARGET_CPU)
    string(APPEND flags " -Ctarget-cpu=${OM_TARGET_CPU}")
  endif()
  string(STRIP "${flags}" flags)
  if(flags)
    if(RUST_OMC_TARGET)
      set(triple "${RUST_OMC_TARGET}")
    else()
      if(NOT OMC_RUST_HOST_TRIPLE)
        find_program(CARGO_EXECUTABLE cargo REQUIRED)
        execute_process(COMMAND ${CARGO_EXECUTABLE} -vV OUTPUT_VARIABLE vv)
        if(NOT vv MATCHES "host: ([A-Za-z0-9_-]+)")
          message(FATAL_ERROR "`cargo -vV` names no host triple:\n${vv}")
        endif()
        set(OMC_RUST_HOST_TRIPLE "${CMAKE_MATCH_1}" CACHE INTERNAL "")
      endif()
      set(triple "${OMC_RUST_HOST_TRIPLE}")
    endif()
    string(TOUPPER "${triple}" var)
    string(REPLACE "-" "_" var "CARGO_TARGET_${var}_RUSTFLAGS")
    if(DEFINED ENV{${var}})
      string(PREPEND flags "$ENV{${var}} ")
    endif()
    set(entry "${var}=${flags}")
  endif()
  set(${out} "${entry}" PARENT_SCOPE)
endfunction()
