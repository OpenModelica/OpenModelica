# Mirror the hand-written Rust sources (MANIFEST, relative to SRC) into the
# per-build copy DST, so concurrent builds don't share one in-source tree.
# file(COPY) preserves timestamps and skips up-to-date files. The transpile
# regenerates every other *.rs into DST; only committed inputs are listed (read
# as a plain file, not git, so tarball builds work).
#   cmake -DSRC=<src> -DDST=<dst> -DMANIFEST=<file> [-DBUILTINS=ON] -P rust_src_sync.cmake

if(NOT SRC OR NOT DST OR NOT MANIFEST)
  message(FATAL_ERROR "rust_src_sync: SRC, DST and MANIFEST must all be set.")
endif()

file(STRINGS ${MANIFEST} _lines)
foreach(_rel ${_lines})
  string(STRIP "${_rel}" _rel)
  if(_rel STREQUAL "" OR _rel MATCHES "^#")
    continue()
  endif()
  if(NOT EXISTS ${SRC}/${_rel})
    message(FATAL_ERROR "rust_src_sync: listed source missing: ${SRC}/${_rel}")
  endif()
  get_filename_component(_dir ${_rel} DIRECTORY)
  file(COPY ${SRC}/${_rel} DESTINATION ${DST}/${_dir})
endforeach()

# Clean up files removed from the source tree (so cargo doesn't pick up stale build.rs).
# Also remove the directories that this leaves empty: wasmtime's bindgen! reads
# every directory below wit/deps as a WIT package and fails on an empty one.
get_filename_component(_dst ${DST} ABSOLUTE)
string(LENGTH "${_dst}/" _dst_len)
get_filename_component(MANIFEST_DIR ${MANIFEST} DIRECTORY)
set(_removed_file ${MANIFEST_DIR}/rust_src_removed.txt)
if(EXISTS ${_removed_file})
  file(STRINGS ${_removed_file} _removed_lines)
  foreach(_rel ${_removed_lines})
    string(STRIP "${_rel}" _rel)
    if(_rel STREQUAL "" OR _rel MATCHES "^#")
      continue()
    endif()
    if(EXISTS ${DST}/${_rel})
      file(REMOVE ${DST}/${_rel})
    endif()
    get_filename_component(_dir "${_dst}/${_rel}" DIRECTORY)
    while(IS_DIRECTORY "${_dir}")
      string(SUBSTRING "${_dir}/" 0 ${_dst_len} _prefix)
      if(_dir STREQUAL _dst OR NOT _prefix STREQUAL "${_dst}/")
        break()
      endif()
      file(GLOB _entries LIST_DIRECTORIES true "${_dir}/*")
      if(_entries)
        break()
      endif()
      file(REMOVE_RECURSE "${_dir}")
      get_filename_component(_dir "${_dir}" DIRECTORY)
    endwhile()
  endforeach()
endif()

# Builtin .mo that openmodelica_wasi include_str!s via ../../../{FrontEnd,NFFrontEnd}
# (paths reaching past the crate tree into Compiler/); mirror them beside the copy
# at the same relative depth. Keep in sync with openmodelica_wasi/src/lib.rs.
if(NOT BUILTINS)
  return()
endif()
get_filename_component(_src_parent ${SRC} DIRECTORY)
get_filename_component(_dst_parent ${DST} DIRECTORY)
foreach(_rel
    FrontEnd/AnnotationsBuiltin_1_x.mo FrontEnd/AnnotationsBuiltin_2_x.mo
    FrontEnd/AnnotationsBuiltin_3_x.mo NFFrontEnd/NFModelicaBuiltin.mo)
  get_filename_component(_dir ${_rel} DIRECTORY)
  file(COPY ${_src_parent}/${_rel} DESTINATION ${_dst_parent}/${_dir})
endforeach()
# The C runtime flag tables that openmodelica_util/build.rs reads.
foreach(_file simulation_options.h simulation_options.c omc_error.c)
  file(COPY ${_src_parent}/../SimulationRuntime/c/util/${_file}
       DESTINATION ${_dst_parent}/../SimulationRuntime/c/util)
endforeach()
