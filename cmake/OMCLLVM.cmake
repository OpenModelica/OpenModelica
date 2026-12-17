# LLVM for --simCodeTarget=llvm, and lld, which omc links lowered models with.
#
# OM_LLVM_ROOT: an LLVM 23 with a shared libLLVM (LLVM_BUILD_LLVM_DYLIB, and
# LLVM_BUILD_LLVM_DYLIB_VIS for MSVC), LLVM_LINK_LLVM_DYLIB and lld. Its
# libLLVM and lld are installed with omc, and both load the same libLLVM.
# OM_LLVM_KIT, which the nightly builds use, downloads one.
#
# Otherwise the LLVM of the system (find_package(LLVM); LLVM_DIR selects one)
# and its lld, which are not installed. omc builds without the LLVM backend
# when there is none.

set(OM_LLVM_ROOT "" CACHE PATH "Use and install the libLLVM and lld of this LLVM 23 prefix instead of the LLVM of the system.")
option(OM_ENABLE_LLVM "Build the LLVM backend of omc (--simCodeTarget=llvm)." ON)
option(OM_LLVM_KIT "Download the LLVM 23 kit of the target from build.openmodelica.org and use it as OM_LLVM_ROOT." OFF)
set(OM_LLVM_MIN_VERSION 18)
if(OM_OMC_WASM)
  return()
endif()

# The kits of apt-build's dep-kits.sh: only libLLVM and lld.
if(OM_LLVM_KIT AND NOT OM_LLVM_ROOT)
  omc_dep_kit(llvm 23.1.7 OM_LLVM_ROOT
    linux-x86_64 4b6a357455df081f285bcbbd6942ae2a7a28881062305243592f897bae58e096
    linux-aarch64 f96a090d79024146f0784a814c3170a75da2e72695fbb0b5aa9a205c1c0996ae
    universal-apple-darwin ca709eb3e5541c08ae948a8aa4256e0a138de92c593b6038f0cd89bfddbb21b1
    windows-x86_64 b1f55e6f0d55e59ca172645b173049bcbafbdcebe621ed16847459b72c56e196)
endif()

# The library that the LLVM backend links, as a directory and a name for -l.
set(OM_LLVM_LIBDIR "")
set(OM_LLVM_LIBNAME "")
# The runtime search path of libOpenModelicaCompiler for libLLVM.
set(OM_LLVM_RPATH "")
# The lld that bin/lld links to without OM_LLVM_ROOT.
set(OM_LLD "")

if(OM_LLVM_ROOT)
  if(WIN32)
    file(GLOB OM_LLVM_DYLIB "${OM_LLVM_ROOT}/bin/LLVM*.dll")
    file(GLOB _om_llvm_lib "${OM_LLVM_ROOT}/lib/LLVM-[0-9]*.lib")
    set(_om_lld "${OM_LLVM_ROOT}/bin/lld.exe")
  elseif(APPLE)
    file(GLOB OM_LLVM_DYLIB "${OM_LLVM_ROOT}/lib/libLLVM.[0-9]*.dylib")
    set(_om_llvm_lib ${OM_LLVM_DYLIB})
    set(_om_lld "${OM_LLVM_ROOT}/bin/lld")
    set(OM_LLVM_RPATH "@loader_path/../..")
  else()
    file(GLOB OM_LLVM_DYLIB "${OM_LLVM_ROOT}/lib/libLLVM.so.*")
    set(_om_llvm_lib "${OM_LLVM_ROOT}/lib/libLLVM.so")
    set(_om_lld "${OM_LLVM_ROOT}/bin/lld")
    set(OM_LLVM_RPATH "$ORIGIN")
  endif()
  list(LENGTH OM_LLVM_DYLIB n)
  if(NOT n EQUAL 1 OR NOT EXISTS "${_om_lld}" OR NOT EXISTS "${_om_llvm_lib}")
    message(FATAL_ERROR "OM_LLVM_ROOT=${OM_LLVM_ROOT} needs one shared libLLVM (LLVM_BUILD_LLVM_DYLIB) and lld.")
  endif()
elseif(NOT CMAKE_CROSSCOMPILING)
  if(OM_ENABLE_LLVM)
    # Ubuntu and Debian install LLVM in /usr/lib/llvm-<version>.
    find_program(OM_LLVM_CONFIG NAMES llvm-config llvm-config-23 llvm-config-22 llvm-config-21
                                      llvm-config-20 llvm-config-19 llvm-config-18)
    if(OM_LLVM_CONFIG)
      execute_process(COMMAND ${OM_LLVM_CONFIG} --cmakedir OUTPUT_VARIABLE _om_llvm_cmakedir
                      OUTPUT_STRIP_TRAILING_WHITESPACE ERROR_QUIET)
    endif()
    find_package(LLVM CONFIG QUIET HINTS ${_om_llvm_cmakedir})
    if(LLVM_FOUND AND LLVM_VERSION_MAJOR VERSION_GREATER_EQUAL OM_LLVM_MIN_VERSION)
      find_library(_om_llvm_lib NAMES LLVM LLVM-${LLVM_VERSION_MAJOR} PATHS ${LLVM_LIBRARY_DIR} NO_DEFAULT_PATH)
    endif()
    if(_om_llvm_lib)
      if(NOT WIN32)
        set(OM_LLVM_RPATH "${LLVM_LIBRARY_DIR}")
      endif()
      message(STATUS "LLVM backend: LLVM ${LLVM_PACKAGE_VERSION}, ${_om_llvm_lib}")
    else()
      message(STATUS "LLVM backend: off (no LLVM ${OM_LLVM_MIN_VERSION} or newer with a shared libLLVM; set LLVM_DIR or OM_LLVM_ROOT)")
    endif()
  endif()
  find_program(OM_LLD_EXECUTABLE NAMES ld.lld lld HINTS ${LLVM_TOOLS_BINARY_DIR})
  if(OM_LLD_EXECUTABLE)
    set(OM_LLD "${OM_LLD_EXECUTABLE}")
  endif()
endif()

if(_om_llvm_lib)
  get_filename_component(OM_LLVM_LIBDIR "${_om_llvm_lib}" DIRECTORY)
  get_filename_component(OM_LLVM_LIBNAME "${_om_llvm_lib}" NAME_WE)
  string(REGEX REPLACE "^lib" "" OM_LLVM_LIBNAME "${OM_LLVM_LIBNAME}")
endif()

# Called once CMAKE_INSTALL_LIBDIR is final. omc and OMEdit run bin/lld as
# `lld -flavor gnu|darwin|link`.
#  - Windows: both next to omc.exe, where DLLs are found.
#  - macOS: libLLVM in lib/, where lld's rpath @loader_path/../lib finds it;
#    libOpenModelicaCompiler.dylib in lib/<triple>/omc has the rpath
#    @loader_path/../.. for it.
#  - Linux: libLLVM next to libOpenModelicaCompiler.so (RUNPATH $ORIGIN); the
#    install changes lld's RUNPATH from LLVM's layout to OM's.
function(om_llvm_install)
  if(NOT OM_LLVM_ROOT)
    if(OM_LLD)
      # Skip the link when the found lld already is in the install bindir
      # (e.g. a /usr prefix): omc finds it there, and bin/lld is then owned
      # by the system lld package.
      cmake_path(GET OM_LLD PARENT_PATH _om_lld_dir)
      cmake_path(NORMAL_PATH _om_lld_dir)
      set(_om_bindir "${CMAKE_INSTALL_PREFIX}/${CMAKE_INSTALL_BINDIR}")
      cmake_path(NORMAL_PATH _om_bindir)
      if(NOT _om_lld_dir STREQUAL _om_bindir)
        set(bindir "\$ENV{DESTDIR}\${CMAKE_INSTALL_PREFIX}/${CMAKE_INSTALL_BINDIR}")
        install(CODE "file(MAKE_DIRECTORY \"${bindir}\")
                      file(CREATE_LINK \"${OM_LLD}\" \"${bindir}/lld${CMAKE_EXECUTABLE_SUFFIX}\" COPY_ON_ERROR SYMBOLIC)" COMPONENT omc)
      endif()
    endif()
    return()
  endif()
  install(PROGRAMS "${_om_lld}" DESTINATION "${CMAKE_INSTALL_BINDIR}" COMPONENT omc)
  if(WIN32)
    install(FILES "${OM_LLVM_DYLIB}" DESTINATION "${CMAKE_INSTALL_BINDIR}" COMPONENT omc)
  elseif(APPLE)
    install(FILES "${OM_LLVM_DYLIB}" DESTINATION lib COMPONENT omc)
  else()
    install(FILES "${OM_LLVM_DYLIB}" DESTINATION "${CMAKE_INSTALL_LIBDIR}" COMPONENT omc)
    file(RELATIVE_PATH rel "/${CMAKE_INSTALL_BINDIR}" "/${CMAKE_INSTALL_LIBDIR}")
    install(CODE "file(RPATH_SET FILE \"\$ENV{DESTDIR}\${CMAKE_INSTALL_PREFIX}/${CMAKE_INSTALL_BINDIR}/lld\"
                           NEW_RPATH \"\$ORIGIN/${rel}\")" COMPONENT omc)
  endif()
endfunction()
