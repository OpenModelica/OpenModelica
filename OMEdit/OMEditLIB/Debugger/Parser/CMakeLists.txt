add_library(libGDBMIParser STATIC GDBMIParser.cpp)
add_library(omedit::debugger::parser ALIAS libGDBMIParser)

target_include_directories(libGDBMIParser PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
