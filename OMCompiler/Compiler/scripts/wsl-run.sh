#!/bin/sh
# Runs a simulation executable that omc built for --target=wsl, in WSL:
#   wsl.exe --cd <this directory> --exec sh wsl-run.sh <directory> <executable> <arguments>
# with the Windows path of the directory to run in. The Windows paths among the
# arguments (C:/..., C:\... or //wsl.localhost/<distribution>/...) become WSL paths.

cd "$(wslpath -u "$1")" || exit 1
shift
for arg; do
  shift
  case $arg in
    *[A-Za-z]:[/\\]*)
      pre=${arg%%[A-Za-z]:[/\\]*}
      arg=$pre$(wslpath -u "${arg#"$pre"}")
      ;;
  esac
  arg=$(printf '%s\n' "$arg" | sed -E 's#//wsl(\.localhost|\$)/[^/]+/#/#gI')
  set -- "$@" "$arg"
done
exec "$@"
