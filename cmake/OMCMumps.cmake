# moo's Ipopt.cmake downloads MUMPS from mumps-solver.org, which is often down.
# FetchContent uses the first declaration of a name, so this one replaces it.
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

include(FetchContent)
if(POLICY CMP0135)
  cmake_policy(SET CMP0135 NEW)
endif()
FetchContent_Declare(Mumps
  URL "${OM_DOWNLOADS_DIR}/${_mumps_file}"
  URL_HASH SHA256=${_mumps_sha256}
  PATCH_COMMAND ${CMAKE_COMMAND} -E copy "${_mumps_ipopt}/MUMPS/CMakeLists_mumps.cmake" CMakeLists.txt)
