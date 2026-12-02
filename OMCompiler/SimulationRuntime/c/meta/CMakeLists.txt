cmake_minimum_required(VERSION 3.14)

set(OMC_MMC_HEADERS
  "meta_modelica_string_lit.h"
  "meta_modelica_string.h"
  "meta_modelica_builtin_boxptr.h"
  "meta_modelica_builtin_boxvar.h"
  "meta_modelica_builtin.h"
  "meta_modelica_data.h"
  "meta_modelica_mk_box.h"
  "meta_modelica_segv.h"
  "meta_modelica.h"
)

# The counted runtime's headers include meta_modelica_string.h.
install(
  FILES ${OMC_MMC_HEADERS}
  DESTINATION ${CMAKE_INSTALL_INCLUDEDIR}/c/meta)
