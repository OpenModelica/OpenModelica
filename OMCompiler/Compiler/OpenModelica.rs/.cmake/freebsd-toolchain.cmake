# Cross-compile OpenModelica's C/C++ to x86-64 FreeBSD from Linux with clang,
# lld and the headers and libraries of a FreeBSD release.
#
#   cmake -S . -B build-freebsd \
#     -DCMAKE_TOOLCHAIN_FILE=OMCompiler/Compiler/OpenModelica.rs/.cmake/freebsd-toolchain.cmake \
#     [-DFREEBSD_SYSROOT=/path/to/sysroot]
#
# The sysroot is usr/include, usr/lib and lib of
# https://download.freebsd.org/releases/amd64/amd64/<version>-RELEASE/base.txz.
# See OpenModelica.rs/README.md for a build of omc.

if(NOT FREEBSD_SYSROOT)
  if(DEFINED ENV{FREEBSD_SYSROOT})
    set(FREEBSD_SYSROOT "$ENV{FREEBSD_SYSROOT}")
  else()
    set(FREEBSD_SYSROOT /opt/freebsd-sysroot)
  endif()
endif()
if(NOT EXISTS "${FREEBSD_SYSROOT}/usr/include/sys/param.h")
  message(FATAL_ERROR "No FreeBSD sysroot at '${FREEBSD_SYSROOT}'. Pass -DFREEBSD_SYSROOT=<unpacked base.txz>.")
endif()
# The try_compile projects and the OpenBLAS build read this file again.
set(ENV{FREEBSD_SYSROOT} "${FREEBSD_SYSROOT}")

file(STRINGS "${FREEBSD_SYSROOT}/usr/include/sys/param.h" _freebsd_version
     REGEX "^#define[ \t]+__FreeBSD_version[ \t]+[0-9]+")
string(REGEX MATCH "([0-9]+)([0-9][0-9])[0-9][0-9][0-9]" _freebsd_version "${_freebsd_version}")
set(_freebsd_major ${CMAKE_MATCH_1})
math(EXPR _freebsd_minor "${CMAKE_MATCH_2}")

set(CMAKE_SYSTEM_NAME FreeBSD)
set(CMAKE_SYSTEM_VERSION ${_freebsd_major}.${_freebsd_minor})
set(CMAKE_SYSTEM_PROCESSOR x86_64)
set(CMAKE_SYSROOT "${FREEBSD_SYSROOT}")

set(CMAKE_C_COMPILER clang)
set(CMAKE_CXX_COMPILER clang++)
set(CMAKE_C_COMPILER_TARGET x86_64-unknown-freebsd${_freebsd_major})
set(CMAKE_CXX_COMPILER_TARGET ${CMAKE_C_COMPILER_TARGET})
# The loader expands $ORIGIN only in a file with the origin flag.
foreach(_kind EXE SHARED MODULE)
  set(CMAKE_${_kind}_LINKER_FLAGS_INIT "-fuse-ld=lld -Wl,-z,origin")
endforeach()
string(JOIN " " OMC_CARGO_TARGET_RUSTFLAGS
       -Clink-arg=--target=${CMAKE_C_COMPILER_TARGET} -Clink-arg=--sysroot=${CMAKE_SYSROOT}
       -Clink-arg=-fuse-ld=lld -Clink-arg=-Wl,-z,origin)

# The OpenBLAS of cmake/OMCOpenBLAS.cmake is outside the sysroot.
set(CMAKE_FIND_ROOT_PATH "${FREEBSD_SYSROOT}" "${CMAKE_BINARY_DIR}/openblas/install" ${OM_OPENBLAS_ROOT})
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE ONLY)
