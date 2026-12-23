
omc_add_subdirectory(c)

# The GUI-only build against a prebuilt cdylib (RUST_OMC_PREBUILT_CDYLIB) links
# just the core C runtime (c/, via OMPlot -> OpenModelicaRuntimeC); skip the rest
# of the simulation runtime so it is not rebuilt in that stage.
if(NOT RUST_OMC_PREBUILT_CDYLIB)
  if(OM_OMC_ENABLE_CPP_RUNTIME)
    omc_add_subdirectory(cpp)
  endif()
  omc_add_subdirectory(fmi)

  omc_add_subdirectory(ModelicaExternalC)

  if(OM_OMC_ENABLE_C_RUNTIME)
    omc_add_subdirectory(opc)
  endif()

  # ParModelica
  # Not built with MSVC yet.
  if(NOT MSVC AND OM_OMC_ENABLE_PARMODELICA)
    omc_add_subdirectory(ParModelica)
  endif()

  # The static libraries that an FMU of this platform links, staged as in an
  # installation for .CI/scripts/fmu-libs.py.
  set(_fmu_libs SimulationRuntimeFMI
                sundials_kinsol_static sundials_cvode_static sundials_idas_static
                sundials_sunlinsolklu_static sundials_sunlinsollapackdense_static
                sundials_sunlinsoldense_static sundials_sunmatrixsparse_static
                sundials_sunmatrixdense_static sundials_nvecserial_static sundials_core_static
                KLU_static AMD_static COLAMD_static BTF_static SuiteSparseConfig_static lis
                ModelicaStandardTables ModelicaIO ModelicaMatIO ModelicaExternalC zlib)
  if(TARGET SimulationRuntimeFMICompat)
    list(APPEND _fmu_libs SimulationRuntimeFMICompat)
  endif()
  set(_fmu_libs_dir ${CMAKE_BINARY_DIR}/fmu-libs/${CMAKE_INSTALL_LIBDIR})
  list(TRANSFORM _fmu_libs REPLACE "(.+)" "$<TARGET_FILE:\\1>" OUTPUT_VARIABLE _fmu_lib_files)
  foreach(_f lib/libopenblas.so.0 bin/libopenblas.dll)
    if(OM_OPENBLAS_PREFIX AND EXISTS "${OM_OPENBLAS_PREFIX}/${_f}")
      list(APPEND _fmu_lib_files "${OM_OPENBLAS_PREFIX}/${_f}")
    endif()
  endforeach()

  # The FMU link has no compiler driver to add the 128-bit long double functions
  # that SUNDIALS calls. Not named libgcc.a, or -lgcc of a C compiler finds it.
  if(CMAKE_SYSTEM_NAME STREQUAL "Linux" AND CMAKE_SYSTEM_PROCESSOR MATCHES "^(aarch64|arm64)$")
    set(_libgcc_target "")
    if(CMAKE_C_COMPILER_TARGET)
      set(_libgcc_target "--target=${CMAKE_C_COMPILER_TARGET}")
    endif()
    execute_process(COMMAND ${CMAKE_C_COMPILER} ${_libgcc_target} -print-libgcc-file-name
                    OUTPUT_VARIABLE _libgcc OUTPUT_STRIP_TRAILING_WHITESPACE)
    if(NOT EXISTS "${_libgcc}")
      message(FATAL_ERROR "${CMAKE_C_COMPILER} has no libgcc: '${_libgcc}'")
    endif()
    configure_file("${_libgcc}" ${CMAKE_BINARY_DIR}/libgcc_fmu.a COPYONLY)
    install(FILES ${CMAKE_BINARY_DIR}/libgcc_fmu.a DESTINATION ${CMAKE_INSTALL_LIBDIR} COMPONENT omc)
    list(APPEND _fmu_lib_files ${CMAKE_BINARY_DIR}/libgcc_fmu.a)
  endif()
  add_custom_target(fmu_libs
    COMMAND ${CMAKE_COMMAND} -E make_directory ${_fmu_libs_dir}
    COMMAND ${CMAKE_COMMAND} -E copy ${_fmu_lib_files} ${_fmu_libs_dir}
    VERBATIM)
endif()
