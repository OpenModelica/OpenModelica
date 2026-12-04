# Writes the linker switches, one per line, that re-export every external
# symbol of a static library, so a cdylib that absorbs it hands them on. Script
# mode: -DLIB= -DOUT= -DNM= (llvm-nm, nm or MSVC's dumpbin). /EXPORT: switches
# rather than a .def, because rustc writes the cdylib's own .def and a second
# /DEF: would replace it instead of adding to it.
if(NOT LIB OR NOT OUT OR NOT NM)
  message(FATAL_ERROR "reexport_def.cmake needs -DLIB= -DOUT= -DNM=")
endif()

get_filename_component(_tool ${NM} NAME_WE)
string(TOLOWER "${_tool}" _tool)
if(_tool STREQUAL "dumpbin")
  set(_args /NOLOGO /SYMBOLS)
else()
  set(_args --defined-only)
endif()
execute_process(COMMAND ${NM} ${_args} ${LIB}
                OUTPUT_VARIABLE _nm RESULT_VARIABLE _rc)
if(_rc)
  message(FATAL_ERROR "${NM} ${_args} ${LIB} failed (${_rc}).")
endif()

string(REPLACE "\n" ";" _lines "${_nm}")
set(_exports "")
foreach(_line IN LISTS _lines)
  # The name pattern drops the COMDAT constants among the external symbols:
  # string literals (?_C@...) and the SSE pool (__xmm@...).
  set(_name "")
  if(_tool STREQUAL "dumpbin")
    # "<index> <value> SECT<n> notype [()] External | <name>", () for a function.
    if(_line MATCHES "^[0-9A-F]+ [0-9A-F]+ SECT[0-9A-F]+ +notype( \\(\\))? +External +\\| ([A-Za-z_][A-Za-z0-9_]*)\r?$")
      set(_name ${CMAKE_MATCH_2})
      if(CMAKE_MATCH_1)
        set(_function ON)
      else()
        set(_function OFF)
      endif()
    endif()
  # "<address> <class> <name>", upper-case class being external.
  elseif(_line MATCHES "^[0-9a-fA-F]+ ([TRDB]) ([A-Za-z_][A-Za-z0-9_]*)$")
    set(_name ${CMAKE_MATCH_2})
    if(CMAKE_MATCH_1 STREQUAL "T")
      set(_function ON)
    else()
      set(_function OFF)
    endif()
  endif()
  if(_name)
    if(_function)
      list(APPEND _exports "/EXPORT:${_name}")
    else()
      list(APPEND _exports "/EXPORT:${_name},DATA")
    endif()
  endif()
endforeach()
# Inline functions of the CRT headers (fprintf, ...) are in every object that uses them.
list(REMOVE_DUPLICATES _exports)
list(JOIN _exports "\n" _out)
file(WRITE ${OUT} "${_out}\n")
