cmake_minimum_required(VERSION 3.14)

set(OMC_SIMRT_DATA_RECONCILIATION_SOURCES
  "dataReconciliation.c"
)
set(OMC_SIMRT_DATA_RECONCILIATION_HEADERS
  "dataReconciliation.h"
)

# Install headers
install(
  FILES ${OMC_SIMRT_DATA_RECONCILIATION_HEADERS}
  DESTINATION ${CMAKE_INSTALL_INCLUDEDIR}/c/dataReconciliation)

if(NOT OM_OMC_ENABLE_C_RUNTIME)
  return()
endif()

add_library(OpenModelicaRuntimeCDataReconciliation OBJECT ${OMC_SIMRT_DATA_RECONCILIATION_SOURCES})
add_library(omc::simrt::simruntime::dataReconciliation ALIAS OpenModelicaRuntimeCDataReconciliation)

target_include_directories(OpenModelicaRuntimeCDataReconciliation
  PUBLIC
    $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}>
    $<INSTALL_INTERFACE:${CMAKE_INSTALL_INCLUDEDIR}/c/dataReconciliation>
)

target_link_libraries(OpenModelicaRuntimeCDataReconciliation
  PUBLIC
    omc::config
    omc::simrt::runtime::headers
    omc::result
)
