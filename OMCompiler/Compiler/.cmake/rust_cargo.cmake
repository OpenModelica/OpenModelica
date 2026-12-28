option(RUST_OMC_FAST_RELEASE
  "Build the cargo release profile without LTO, with 16 codegen units and opt-level 1: faster to build, slower to run. For development, not for packages."
  OFF)
# For the environment of every cargo build.
set(OMC_RUST_PROFILE_ENV "")
if(RUST_OMC_FAST_RELEASE)
  set(OMC_RUST_PROFILE_ENV CARGO_PROFILE_RELEASE_OPT_LEVEL=1 CARGO_PROFILE_RELEASE_LTO=false
      CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16)
endif()

set(_omc_zmq_freebsd_dir ${CMAKE_CURRENT_LIST_DIR}/../OpenModelica.rs/.cmake/freebsd)

# omc_cargo_cross_env(<out-var>): the `cmake -E env` entries for a plain
# `cargo build --target`, for the targets that need no cargo wrapper: *-linux-gnu
# (linux-cross-toolchain.cmake) and *-freebsd (freebsd-toolchain.cmake). cargo
# would otherwise link with the host `cc`, and pkg-config would refuse to run or
# answer with the host's libraries.
function(omc_cargo_cross_env out)
  string(REPLACE "-" "_" triple "${RUST_OMC_TARGET}")
  string(TOUPPER "${triple}" var)
  set(env "CARGO_TARGET_${var}_LINKER=${CMAKE_C_COMPILER}" "PKG_CONFIG_ALLOW_CROSS=1")
  if(RUST_OMC_TARGET MATCHES "freebsd$")
    set(flags "--target=${CMAKE_C_COMPILER_TARGET} --sysroot=${CMAKE_SYSROOT}")
    list(APPEND env
         "PKG_CONFIG_LIBDIR=${CMAKE_SYSROOT}/usr/libdata/pkgconfig"
         "CC_${triple}=${CMAKE_C_COMPILER}"
         "CXX_${triple}=${CMAKE_CXX_COMPILER}"
         "AR_${triple}=${CMAKE_AR}"
         "CFLAGS_${triple}=${flags}"
         "CXXFLAGS_${triple}=${flags} -I${_omc_zmq_freebsd_dir}"
         "BINDGEN_EXTRA_CLANG_ARGS_${triple}=${flags}")
  else()
    list(APPEND env
         "PKG_CONFIG_LIBDIR=/usr/lib/${CMAKE_LIBRARY_ARCHITECTURE}/pkgconfig:/usr/share/pkgconfig")
  endif()
  set(${out} "${env}" PARENT_SCOPE)
endfunction()

# omc_rust_cargo_command(<target-dir>): sets _cargo_cmd, _target_flag, _out
# (the profile output directory) and _env for a release cargo build of a
# library the C/C++ side links.
macro(omc_rust_cargo_command _rcc_target_dir)
  # Cross-compiling (RUST_OMC_TARGET): the same drivers as
  # SimulationRuntime/rust/CMakeLists.txt uses for libSimulationRuntimeRust.
  set(_cargo_cmd build)
  set(_target_flag "")
  set(_out ${_rcc_target_dir}/release)
  set(_env ${CMAKE_COMMAND} -E env ${OMC_RUST_PROFILE_ENV})
  if(RUST_OMC_TARGET)
    set(_target_flag --target ${RUST_OMC_TARGET})
    set(_out ${_rcc_target_dir}/${RUST_OMC_TARGET}/release)
    if(RUST_OMC_TARGET MATCHES "windows-msvc$")
      set(_cargo_cmd xwin build)
    elseif(RUST_OMC_TARGET MATCHES "apple-darwin$")
      set(_cargo_cmd zigbuild)
      # zig ships no Apple frameworks, so the link needs the SDK (CoreFoundation,
      # via chrono's iana-time-zone).
      list(APPEND _env "SDKROOT=${CMAKE_OSX_SYSROOT}")
    elseif(RUST_OMC_TARGET MATCHES "(linux-gnu|freebsd)$")
      omc_cargo_cross_env(_rcc_cross_env)
      list(APPEND _env ${_rcc_cross_env})
    endif()
  endif()
  omc_cargo_target_cpu_env(_rcc_cpu_env)
  if(_rcc_cpu_env)
    list(APPEND _env "${_rcc_cpu_env}")
  endif()
endmacro()
