#!/bin/sh
# Builds the makefile omc wrote for --target=wsl in WSL. Compile.bat runs
#   wsl.exe --cd <this directory> --exec sh wsl-build.sh <directory> <makefile> <jobs>
# with the Windows path of the model's directory. The makefile names Windows
# drives (C:/...); they become the directories WSL mounts them on.

set -e
cd "$(wslpath -u "$1")"
mnt=$(wslpath -u C:/)
mnt=${mnt%c/}
sed -i -E "s#(^|[^A-Za-z0-9_])([A-Za-z]):/#\\1${mnt}\\L\\2\\E/#g" "$2"
exec make -j"${3:-1}" -f "$2"
