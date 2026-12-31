#!/bin/sh
# Builds what omc wrote for --target=wsl in WSL. Compile.bat and omc run
#   wsl.exe --cd <this directory> --exec sh wsl-build.sh make <directory> <makefile> <jobs>
#   wsl.exe --cd <this directory> --exec sh wsl-build.sh fmu <FMU sources> <jobs> <cmake arguments>
#   wsl.exe --cd <this directory> --exec sh wsl-build.sh cmake <arguments>
# with Windows paths. The makefile, the CMakeLists.txt of the FMU and the cmake
# arguments name Windows drives (C:/...); they become the directories WSL
# mounts them on. Files of WSL (//wsl.localhost/<distribution>/...) become the
# paths in it.

set -e
usersguide=$(tr -d "\r" 2>/dev/null < usersguide-url.txt) || usersguide=https://openmodelica.org/doc/OpenModelicaUsersGuide/latest
mnt=$(wslpath -u C:/)
mnt=${mnt%c/}
drives="s#(^|[^A-Za-z0-9_])([A-Za-z]):/#\\1${mnt}\\L\\2\\E/#g;s#//wsl(\\.localhost|\\$)/[^/]+/#/#gI"

need() {
  for tool in "$@"; do
    if ! command -v "$tool" >/dev/null; then
      echo "$tool not found in the WSL distribution. Install it there, in Ubuntu with: sudo apt install $*"
      echo "See $usersguide/introduction.html#c-compilers-on-windows"
      exit 1
    fi
  done
}

mode=$1
shift
case $mode in
make)
  cd "$(wslpath -u "$1")"
  cc=$(sed -n 's/^CC=//p' "$2" | head -n 1 | tr -d '\r')
  need make ${cc%% *}
  sed -i -E "$drives" "$2"
  exec make -j"${3:-1}" -f "$2"
  ;;
fmu)
  cd "$(wslpath -u "$1")"
  jobs=$2
  shift 2
  cc=cc
  for arg do
    shift
    case $arg in -DCMAKE_C_COMPILER=*) cc=${arg#-DCMAKE_C_COMPILER=} ;; esac
    set -- "$@" "$(printf '%s\n' "$arg" | sed -E "$drives")"
  done
  need cmake make "$cc"
  sed -i -E "$drives" CMakeLists.txt
  rm -rf build_cmake_wsl
  mkdir build_cmake_wsl
  cd build_cmake_wsl
  cmake "$@" ..
  cmake --build . --parallel "$jobs" --target install
  cd ..
  rm -rf build_cmake_wsl
  ;;
cmake)
  need cmake
  exec cmake "$@"
  ;;
*)
  echo "usage: wsl-build.sh make|fmu|cmake ..." >&2
  exit 2
  ;;
esac
