# A single-threaded OpenBLAS as the BLAS and LAPACK of the whole tree, installed
# with it. OM_OPENBLAS_ROOT is the prefix of an installed one; the build-deps
# images of the nightly have one in /opt/openblas/<Rust target triple>.
# OM_BUILD_OPENBLAS builds it from source during the configure step: its LAPACK
# is the C translation, so no Fortran compiler is needed, and USE_LOCKING
# because parmodauto calls LAPACK from several threads.

set(OM_OPENBLAS_ROOT "" CACHE PATH "Install the OpenBLAS of this prefix and use it for BLAS/LAPACK.")
option(OM_BUILD_OPENBLAS "Build a single-threaded OpenBLAS from source, install it and use it for BLAS/LAPACK." OFF)
if(NOT OM_OPENBLAS_ROOT AND NOT OM_BUILD_OPENBLAS)
  return()
endif()

if(CMAKE_VERSION VERSION_LESS 3.18)
  message(FATAL_ERROR "OM_OPENBLAS_ROOT and OM_BUILD_OPENBLAS need CMake >= 3.18; have ${CMAKE_VERSION}.")
endif()

function(_om_openblas_build prefix)
  set(version "0.3.34")
  set(sha256 "cd7e129868320cc2d033afa920e31202dfe0b8066a5b66661900ccc0f197dfed")
  set(dir "${CMAKE_BINARY_DIR}/openblas")

  set(args
    -G "${CMAKE_GENERATOR}"
    -DCMAKE_BUILD_TYPE=Release
    "-DCMAKE_INSTALL_PREFIX=${prefix}"
    -DCMAKE_INSTALL_LIBDIR=lib
    -DBUILD_SHARED_LIBS=ON
    -DBUILD_TESTING=OFF
    -DUSE_THREAD=0
    -DUSE_LOCKING=1
    -DNUM_THREADS=64
    -DNOFORTRAN=ON
    -DC_LAPACK=ON)
  # On x86-64 DYNAMIC_ARCH picks the AVX2 or AVX-512 kernels at run time, and
  # any other CPU gets those of TARGET. clang-cl fails OpenBLAS's AVX-512 check.
  # Most aarch64 kernel sets have the GEMM kernel of ARMV8.
  if(CMAKE_SYSTEM_PROCESSOR MATCHES "^(x86_64|AMD64|amd64)$")
    list(APPEND args -DDYNAMIC_ARCH=ON -DTARGET=PRESCOTT)
    if(MSVC)
      list(APPEND args -DDYNAMIC_LIST=HASWELL)
    else()
      list(APPEND args "-DDYNAMIC_LIST=HASWELL\;SKYLAKEX")
    endif()
  elseif(CMAKE_SYSTEM_PROCESSOR MATCHES "^(aarch64|arm64|ARM64)$")
    list(APPEND args -DTARGET=ARMV8)
  else()
    message(FATAL_ERROR "OM_BUILD_OPENBLAS: no OpenBLAS TARGET for ${CMAKE_SYSTEM_PROCESSOR}.")
  endif()
  if(CMAKE_GENERATOR_PLATFORM)
    list(APPEND args -A "${CMAKE_GENERATOR_PLATFORM}")
  endif()
  # The tree names it libopenblas.dll/.lib on Windows, as the prebuilt releases do.
  if(MSVC)
    list(APPEND args -DLIBNAMEPREFIX=lib)
  endif()
  if(CMAKE_TOOLCHAIN_FILE)
    list(APPEND args "-DCMAKE_TOOLCHAIN_FILE=${CMAKE_TOOLCHAIN_FILE}")
  else()
    list(APPEND args "-DCMAKE_C_COMPILER=${CMAKE_C_COMPILER}")
  endif()
  foreach(v CMAKE_MAKE_PROGRAM CMAKE_C_COMPILER_LAUNCHER XWIN_CACHE_DIR LINUX_CROSS_ARCH
            DARWIN_SDK DARWIN_ARCH)
    if(${v})
      list(APPEND args "-D${v}=${${v}}")
    endif()
  endforeach()

  # OM_TARGET_CPU_FLAG: cmake/omc_target_cpu.cmake. OpenBLAS adds -Wall, which
  # clang-cl reads as -Weverything: hundreds of MB of warnings.
  set(cflags "$ENV{CFLAGS} ${OM_TARGET_CPU_FLAG}")
  if(MSVC)
    string(APPEND cflags " -w")
  endif()

  set(stamp "${dir}/stamp")
  set(key "${version};${cflags};${args}")
  set(built "")
  if(EXISTS "${stamp}")
    file(READ "${stamp}" built)
  endif()
  if(built STREQUAL key)
    return()
  endif()

  set(tgz "${OM_DOWNLOADS_DIR}/OpenBLAS-${version}.tar.gz")
  omc_download(
    "https://github.com/OpenMathLib/OpenBLAS/releases/download/v${version}/OpenBLAS-${version}.tar.gz"
    "${tgz}" "${sha256}" dl)
  if(dl)
    message(FATAL_ERROR "Failed to download OpenBLAS (${dl})")
  endif()
  file(REMOVE_RECURSE "${dir}")
  file(ARCHIVE_EXTRACT INPUT "${tgz}" DESTINATION "${dir}")

  if(DEFINED ENV{CMAKE_BUILD_PARALLEL_LEVEL})
    set(jobs "$ENV{CMAKE_BUILD_PARALLEL_LEVEL}")
  else()
    include(ProcessorCount)
    ProcessorCount(jobs)
  endif()
  set(log "${dir}/build.log")
  message(STATUS "Building OpenBLAS ${version} (single-threaded), log in ${log}")
  execute_process(
    COMMAND ${CMAKE_COMMAND} -E env "CFLAGS=${cflags}"
            ${CMAKE_COMMAND} -S "${dir}/OpenBLAS-${version}" -B "${dir}/build" ${args}
    OUTPUT_FILE "${log}" ERROR_FILE "${log}"
    RESULT_VARIABLE rc)
  if(NOT rc)
    execute_process(
      COMMAND ${CMAKE_COMMAND} --build "${dir}/build" --config Release
              --target install --parallel ${jobs}
      OUTPUT_FILE "${log}" ERROR_FILE "${log}"
      RESULT_VARIABLE rc)
  endif()
  if(rc)
    file(READ "${log}" out)
    string(LENGTH "${out}" n)
    if(n GREATER 6000)
      math(EXPR n "${n} - 6000")
      string(SUBSTRING "${out}" ${n} -1 out)
    endif()
    message(FATAL_ERROR "OpenBLAS build failed (${rc}):\n${out}")
  endif()
  file(WRITE "${stamp}" "${key}")
endfunction()

if(OM_OPENBLAS_ROOT)
  set(OM_OPENBLAS_PREFIX "${OM_OPENBLAS_ROOT}")
else()
  set(OM_OPENBLAS_PREFIX "${CMAKE_BINARY_DIR}/openblas/install")
  _om_openblas_build("${OM_OPENBLAS_PREFIX}")
endif()

set(BLA_VENDOR OpenBLAS CACHE STRING "" FORCE)
list(PREPEND CMAKE_PREFIX_PATH "${OM_OPENBLAS_PREFIX}")

# Called once CMAKE_INSTALL_LIBDIR is final. On Windows windows-deps.cmake
# installs the DLL and the import library.
function(om_openblas_install)
  if(MSVC)
    return()
  endif()
  file(GLOB libs "${OM_OPENBLAS_PREFIX}/lib/libopenblas${CMAKE_SHARED_LIBRARY_SUFFIX}*")
  install(FILES ${libs} DESTINATION "${CMAKE_INSTALL_LIBDIR}" COMPONENT omc)
  # ELF loads by soname. liblapack.so.3 and libblas.so.3 are for what opens
  # LAPACK by its reference name (omc's Ipopt, prebuilt external libraries);
  # the loader maps the same file once. -llapack -lblas link libopenblas.so.0.
  if(UNIX AND NOT APPLE)
    set(links "${CMAKE_BINARY_DIR}/openblas-links")
    file(MAKE_DIRECTORY "${links}")
    foreach(name liblapack.so.3 libblas.so.3 liblapack.so libblas.so)
      file(CREATE_LINK libopenblas.so.0 "${links}/${name}" SYMBOLIC)
      install(FILES "${links}/${name}" DESTINATION "${CMAKE_INSTALL_LIBDIR}" COMPONENT omc)
    endforeach()
  endif()
endfunction()
