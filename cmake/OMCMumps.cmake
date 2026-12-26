# moo's Ipopt.cmake downloads MUMPS from mumps-solver.org, which is often down.
# FETCHCONTENT_SOURCE_DIR_MUMPS replaces that download.
# The version is moo's; a new one needs its hash here and in the mumps kit of
# apt-build's dep-kits.sh, which fills the mirror.
set(_mumps_sha256 e91b6dcd93597a34c0d433b862cf303835e1ea05f12af073b06c32f652f3edd8)

set(_mumps_ipopt "${CMAKE_SOURCE_DIR}/OMCompiler/3rdParty/moo/third-party/Ipopt.cmake/ThirdParty")
file(STRINGS "${_mumps_ipopt}/CMakeLists.txt" _mumps_version REGEX "set\\(MUMPS_VERSION \"")
string(REGEX REPLACE ".*\"(.*)\".*" "\\1" _mumps_version "${_mumps_version}")

set(_mumps_file "MUMPS_${_mumps_version}.tar.gz")
omc_download(
  "https://build.openmodelica.org/build-deps/mumps/${_mumps_version}/${_mumps_file};https://mumps-solver.org/${_mumps_file}"
  "${OM_DOWNLOADS_DIR}/${_mumps_file}" "${_mumps_sha256}" _mumps_error)
if(_mumps_error)
  message(FATAL_ERROR "Failed to download MUMPS (${_mumps_error})")
endif()

# Extracted here, because distributions set FETCHCONTENT_FULLY_DISCONNECTED: FetchContent
# then only looks for the sources, and without them the link fails with -lseq.
set(_mumps_dir "${CMAKE_BINARY_DIR}/mumps")
set(FETCHCONTENT_SOURCE_DIR_MUMPS "${_mumps_dir}/MUMPS_${_mumps_version}" CACHE INTERNAL "")
if(NOT EXISTS "${FETCHCONTENT_SOURCE_DIR_MUMPS}")
  file(ARCHIVE_EXTRACT INPUT "${OM_DOWNLOADS_DIR}/${_mumps_file}" DESTINATION "${_mumps_dir}")
endif()
configure_file("${_mumps_ipopt}/MUMPS/CMakeLists_mumps.cmake" "${FETCHCONTENT_SOURCE_DIR_MUMPS}/CMakeLists.txt" COPYONLY)
