# OMCPThreads::OMCPThreads: pthreads, and the define OM_HAVE_PTHREADS. With MSVC
# the runtime has its own pthread keys (util/omc_msvc.c), so there is no
# library to link.

add_library(OMCPThreads INTERFACE)
if(NOT MSVC)
  find_package(Threads)
  target_link_libraries(OMCPThreads INTERFACE Threads::Threads)
  target_link_libraries(OMCPThreads INTERFACE ${CMAKE_DL_LIBS})
endif()

target_compile_definitions(OMCPThreads INTERFACE OM_HAVE_PTHREADS)

add_library(OMCPThreads::OMCPThreads ALIAS OMCPThreads)
