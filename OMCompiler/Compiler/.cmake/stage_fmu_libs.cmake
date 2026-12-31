# cmake "-DSRC=<dir>|<dir>..." -DDST=<web>/fmu-libs -DDEFS=<windows> -P stage_fmu_libs.cmake
#
# What fmu_link.rs links into an FMU for each platform, for the browser omc:
# the runtime libraries in lib/<triple>/omc of the installations (or the trees
# of .CI/scripts/fmu-libs.py) in SRC, where a later one replaces a library of
# an earlier one, and the Windows module-definition files of DEFS
# (SimulationRuntime/c/linker/windows) as share/omc/runtime/c/windows. Writes
# index.json, the paths relative to DST, which the browser omc reads before it
# links.

string(REPLACE "|" ";" _srcs "${SRC}")
get_filename_component(DST "${DST}" ABSOLUTE)
file(REMOVE_RECURSE "${DST}")
foreach(_src IN LISTS _srcs)
  get_filename_component(_src "${_src}" ABSOLUTE)
  file(GLOB _files RELATIVE "${_src}" "${_src}/lib/*/omc/*.a" "${_src}/lib/*/omc/*.lib"
       "${_src}/lib/*/omc/libopenblas.so.0" "${_src}/lib/*/omc/libopenblas.dll")
  foreach(_f IN LISTS _files)
    get_filename_component(_name "${_f}" NAME)
    if(NOT _f MATCHES "^lib/wasm32" AND _name MATCHES
       "^(lib)?(SimulationRuntimeFMI|sundials_|klu|amd|colamd|btf|suitesparseconfig|lis[._]|Modelica|zlib|openblas[.](so|dll)|gcc_fmu[.])")
      get_filename_component(_file "${_src}/${_f}" REALPATH)
      configure_file("${_file}" "${DST}/${_f}" COPYONLY)
    endif()
  endforeach()
endforeach()
file(GLOB _runtimes "${DST}/lib/*/omc/*SimulationRuntimeFMI.*")
if(NOT _runtimes)
  message(FATAL_ERROR "No FMU runtime libraries in ${SRC}")
endif()
file(GLOB _defs "${DEFS}/*.def" "${DEFS}/oldnames.txt")
file(COPY ${_defs} DESTINATION "${DST}/share/omc/runtime/c/windows")

file(GLOB_RECURSE _all RELATIVE "${DST}" "${DST}/*")
list(SORT _all)
list(REMOVE_ITEM _all index.json)
list(JOIN _all "\",\"" _index)
file(WRITE "${DST}/index.json" "[\"${_index}\"]\n")
