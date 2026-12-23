# Provision the Windows (x86_64-pc-windows-msvc) third-party lib the C/C++
# runtime links: OpenBLAS (LAPACK/BLAS), for a cross build from Linux with the
# xwin toolchain or a native MSVC build. A no-op unless building for MSVC
# without vcpkg. Only the downloaded artifacts are cached (OM_DOWNLOADS_DIR); the
# build/install trees stay under the build dir.

if(NOT MSVC OR OM_WITH_VCPKG)
  return()
endif()

option(OM_WINDOWS_FETCH_DEPS
  "Building for MSVC: fetch OpenBLAS during configure." ON)
if(NOT OM_WINDOWS_FETCH_DEPS)
  return()
endif()

# file(ARCHIVE_EXTRACT) needs 3.18, list(PREPEND) needs 3.15 — above the repo floor.
if(CMAKE_VERSION VERSION_LESS 3.18)
  message(FATAL_ERROR "Building for MSVC needs CMake >= 3.18 (windows-deps.cmake); have ${CMAKE_VERSION}.")
endif()

set(_om_win_build "${CMAKE_BINARY_DIR}/windows-deps")

# --- OpenBLAS (lib/libopenblas.lib is a usable MSVC import lib) ---
# The prebuilt release, unless OMCOpenBLAS.cmake has one.
set(OM_WINDOWS_OPENBLAS_VERSION "0.3.33" CACHE STRING "OpenBLAS prebuilt release to fetch.")
set(_om_openblas_sha256 "7ad797ef0c9a5c42e28903bf726eaaaade307dafe187ff0e923d90cd4002780c")
set(_om_openblas_zip "${OM_DOWNLOADS_DIR}/OpenBLAS-${OM_WINDOWS_OPENBLAS_VERSION}-x64.zip")
set(_om_openblas_prefix "${_om_win_build}/openblas")
if(OM_OPENBLAS_PREFIX)
  set(_om_openblas_prefix "${OM_OPENBLAS_PREFIX}")
elseif(NOT EXISTS "${_om_openblas_prefix}/lib/libopenblas.lib")
  omc_download(
    "https://github.com/OpenMathLib/OpenBLAS/releases/download/v${OM_WINDOWS_OPENBLAS_VERSION}/OpenBLAS-${OM_WINDOWS_OPENBLAS_VERSION}-x64.zip"
    "${_om_openblas_zip}" "${_om_openblas_sha256}" _om_openblas_dl SHOW_PROGRESS)
  if(_om_openblas_dl)
    message(FATAL_ERROR "Failed to download OpenBLAS (${_om_openblas_dl})")
  endif()
  file(ARCHIVE_EXTRACT INPUT "${_om_openblas_zip}" DESTINATION "${_om_openblas_prefix}")
endif()
set(BLA_VENDOR OpenBLAS CACHE STRING "" FORCE)
list(PREPEND CMAKE_PREFIX_PATH "${_om_openblas_prefix}")

# Bundle the fetched runtime DLL next to omc.exe (Windows resolves DLLs from the
# executable's directory).
if(EXISTS "${_om_openblas_prefix}/bin/libopenblas.dll")
  install(FILES "${_om_openblas_prefix}/bin/libopenblas.dll" TYPE BIN COMPONENT omc)
endif()

# A native build runs the configure checks it compiles (SuiteSparse's try_run of
# OpenBLAS), and they load this DLL.
if(NOT CMAKE_CROSSCOMPILING)
  file(TO_NATIVE_PATH "${_om_openblas_prefix}/bin" _om_win_dll_dir)
  set(ENV{PATH} "${_om_win_dll_dir};$ENV{PATH}")
endif()

# The install dirs are not final here, so om_windows_deps_install() emits the
# rule later.
set(OM_WINDOWS_OPENBLAS_IMPLIB "${_om_openblas_prefix}/lib/libopenblas.lib")

function(om_windows_deps_install)
  if(NOT MSVC)
    return()
  endif()
  if(EXISTS "${OM_WINDOWS_OPENBLAS_IMPLIB}")
    install(FILES "${OM_WINDOWS_OPENBLAS_IMPLIB}" DESTINATION "${CMAKE_INSTALL_LIBDIR}" COMPONENT omc)
  endif()
endfunction()
