#!/usr/bin/env bash
# Install the .deb (with apt) or .rpm (with dnf) packages of a Linux nightly on
# a bare distribution, with what they recommend, check them, and remove them
# again. Runs as root.
#
#   linux-packages-check.sh <dir with the packages>...
set -euo pipefail

[ $# -gt 0 ] || { echo "usage: linux-packages-check.sh <package-dir>..." >&2; exit 1; }
HERE=$(dirname "$(readlink -f "$0")")
shopt -s nullglob
pkgs=()

if command -v apt-get >/dev/null; then
  export DEBIAN_FRONTEND=noninteractive
  for d in "$@"; do pkgs+=("$(readlink -f "$d")"/*.deb); done
  apt-get update -qq
  apt-get install -y -qq --install-recommends "${pkgs[@]}" >/dev/null
  names=$(for p in "${pkgs[@]}"; do dpkg-deb -f "$p" Package; done)
  remove() { apt-get remove -y -qq "$@" >/dev/null; }
else
  for d in "$@"; do pkgs+=("$(readlink -f "$d")"/*.rpm); done
  dnf install -y -q --setopt=install_weak_deps=True "${pkgs[@]}"
  names=$(for p in "${pkgs[@]}"; do rpm -qp --qf '%{NAME}\n' "$p"; done)
  remove() { dnf remove -y -q "$@"; }
fi
[ ${#pkgs[@]} -gt 0 ] || { echo "ERROR: no packages in $*" >&2; exit 1; }
echo "installed: $names"

nightly=$(grep -e '^openmodelica-nightly' <<<"$names" || true)
if [ -n "$nightly" ]; then
  remove $nightly
  names=$(grep -v -e '^openmodelica-nightly' <<<"$names")
fi
cli=$(grep -v -e '-gui$' -e '^openmodelica-qt-' <<<"$names")
gui=$(grep -e '-gui$' <<<"$names" || true)
prefix=/opt/$cli
suffix=${cli#openmodelica-}

update-alternatives --display openmodelica
[ "$(readlink -f /usr/bin/omc)" = "$prefix/bin/omc" ] ||
  { echo "ERROR: /usr/bin/omc is not $prefix/bin/omc" >&2; exit 1; }
"/usr/bin/omc-$suffix" --version
/usr/bin/omgendoc --help >/dev/null

"$HERE/linux-tarball-check.sh" "$prefix"

if [ -n "$gui" ]; then
  [ "$(readlink -f /usr/bin/OMEdit)" = "$prefix/bin/OMEdit" ] ||
    { echo "ERROR: /usr/bin/OMEdit is not $prefix/bin/OMEdit" >&2; exit 1; }
  fail=0
  for elf in "$prefix"/bin/OM* "$prefix"/lib/*/omc/qt/plugins/platforms/*.so; do
    [ "$(od -An -tx1 -N4 "$elf" | tr -d ' \n')" = 7f454c46 ] || continue
    if ldd "$elf" | grep 'not found'; then
      echo "ERROR: $elf has unresolved libraries" >&2
      fail=1
    fi
  done
  entries=(/usr/share/applications/"$cli"-*.desktop)
  [ ${#entries[@]} -gt 0 ] || { echo "ERROR: $gui has no menu entries" >&2; exit 1; }
  for f in "${entries[@]}"; do
    for key in TryExec Icon; do
      path=$(sed -n "s/^$key=//p" "$f")
      [ -f "$path" ] || { echo "ERROR: $f: $key $path does not exist" >&2; fail=1; }
    done
  done
  [ $fail = 0 ] || exit 1
  # Without a display, the xcb plugin is the last thing to load: reaching it
  # means Qt and its plugins resolved from the Qt package.
  out=$(env -u DISPLAY -u WAYLAND_DISPLAY QT_QPA_PLATFORM=xcb timeout 60 "$prefix/bin/OMEdit" 2>&1 || true)
  grep -q 'could not connect to display' <<<"$out" ||
    { echo "ERROR: OMEdit did not get to the display:" >&2; echo "$out" >&2; exit 1; }
  remove "$gui"
  [ ! -e /usr/bin/OMEdit ] || { echo "ERROR: /usr/bin/OMEdit is left after removing $gui" >&2; exit 1; }
  entries=(/usr/share/applications/"$cli"-*.desktop)
  [ ${#entries[@]} = 0 ] || { echo "ERROR: ${entries[*]} are left after removing $gui" >&2; exit 1; }
  "/usr/bin/omc-$suffix" --version
  names=$(grep -v -x -F "$gui" <<<"$names")
fi

remove $names
if update-alternatives --display openmodelica >/dev/null 2>&1; then
  echo "ERROR: the openmodelica alternatives are left after removing $names" >&2
  exit 1
fi
[ ! -e "$prefix" ] || { echo "ERROR: $prefix is left after removing $names" >&2; exit 1; }
echo "OK: $names"
