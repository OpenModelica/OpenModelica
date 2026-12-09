#!/bin/bash
# Make a Linux install tree self-contained: bundle the Qt kit and every other
# non-system shared library the tree resolves outside itself.
#
#   linux-deploy.sh <install-tree> [qt-prefix]
#
# With no qt-prefix the Qt half is skipped and only the libraries are bundled,
# which is what the CLI distribution needs -- it has no GUI clients to deploy.
#
# Works on a cross-built tree too: set TRIPLE to the target's multiarch triple
# (e.g. TRIPLE=aarch64-linux-gnu). Nothing here runs a target binary -- the
# closure is read with readelf and resolved by hand, because ldd cannot load a
# foreign architecture -- and patchelf is architecture-neutral.
#
# Qt goes in under a kit-shaped lib/<triple>/omc/qt, and bin/qt.conf points Qt
# at that prefix, which is also how QtWebEngine finds resources/ and locales.
#
# qt/ is self-contained: the libraries Qt needs from the host (X11, xcb, NSS,
# fontconfig, ...) go into qt/lib, and nothing in qt/ resolves anything outside
# it. The Linux packages ship qt/ as a package of its own. The rest of the tree
# finds Qt through its RUNPATH, never through a symlink into qt/lib: ld.so takes
# $ORIGIN from the path it loaded a library through, so a Qt library loaded
# from outside qt/lib would look for its own dependencies in the wrong place.
set -euo pipefail

TREE=$(readlink -f "${1:?usage: linux-deploy.sh <install-tree> <qt-prefix>}")
QT=${2:+$(readlink -f "$2")}
TRIPLE=${TRIPLE:-x86_64-linux-gnu}
LIBDIR=$TREE/lib/$TRIPLE/omc
QTOUT=$LIBDIR/qt

# Host-provided, never bundled: the glibc family and the C++ runtime (every
# supported target has them at or above what the build host asks for), the
# GL dispatch/driver stack, which has to match the machine's graphics driver,
# and the base libraries that both halves of the tree need: the CLI half and Qt
# come from different build hosts, and a process loads only one library of a
# name, so a bundled copy would be the older one for the other half.
SYSTEM_LIBS='^(ld-linux.*|libc|libm|libdl|libpthread|librt|libresolv|libnsl|libutil|libcrypt|libmvec|libstdc\+\+|libgcc_s|libGL|libGLX|libGLdispatch|libOpenGL|libEGL|libdrm|libgbm|libz|libexpat)\.so.*$'

is_system() { [[ $(basename "$1") =~ $SYSTEM_LIBS ]]; }

# `file | grep -q` would do, but grep exiting on the first match SIGPIPEs file,
# and under `set -o pipefail` that reads as "not an ELF" -- silently skipping
# files instead of deploying them.
is_elf() { [ "$(od -An -tx1 -N4 "$1" 2>/dev/null | tr -d ' \n')" = 7f454c46 ]; }

# The rpath patching below is `|| true`, so without this a missing patchelf
# deploys a tree that looks complete and resolves nothing.
command -v patchelf >/dev/null || { echo "ERROR: patchelf not installed" >&2; exit 1; }

mkdir -p "$LIBDIR"
if [ -n "$QT" ]; then
mkdir -p "$QTOUT/lib" "$QTOUT/plugins" "$QTOUT/libexec"

# Qt plugins OMEdit loads at runtime; they are in no import table, so they seed
# the closure rather than being found by it.
# Without libqwayland.so and the three wayland-* directories below, a Wayland
# session gets `Could not find the Qt platform plugin "wayland"`.
for p in platforms/libqxcb.so platforms/libqwayland.so platforms/libqminimal.so \
         platforms/libqoffscreen.so \
         xcbglintegrations/libqxcb-glx-integration.so \
         xcbglintegrations/libqxcb-egl-integration.so \
         imageformats/libqjpeg.so imageformats/libqsvg.so imageformats/libqgif.so \
         imageformats/libqico.so iconengines/libqsvgicon.so \
         tls/libqopensslbackend.so platforminputcontexts/libqtvirtualkeyboardplugin.so \
         platforminputcontexts/libcomposeplatforminputcontextplugin.so \
         networkinformation/libqnetworkmanager.so sqldrivers/libqsqlite.so; do
  if [ -f "$QT/plugins/$p" ]; then
    mkdir -p "$QTOUT/plugins/$(dirname "$p")"
    cp -a "$QT/plugins/$p" "$QTOUT/plugins/$p"
  fi
done

for d in wayland-shell-integration wayland-decoration-client \
         wayland-graphics-integration-client; do
  if [ -d "$QT/plugins/$d" ]; then
    cp -a "$QT/plugins/$d" "$QTOUT/plugins/$d"
  fi
done

# Libraries Qt opens by name at runtime, so no import table names them and the
# closure below would never reach them. libxcb-cursor is required by the xcb
# platform plugin from Qt 6.5 on: without it the plugin fails to initialise and
# OMEdit dies before it can even report that it has no display.
for so in libxcb-cursor.so.0; do
  src=""
  for dir in "/usr/lib/$TRIPLE" "/lib/$TRIPLE" /usr/lib64 /lib64; do
    [ -e "$dir/$so" ] && { src=$dir/$so; break; }
  done
  if [ -n "$src" ]; then
    cp -aL "$src" "$QTOUT/lib/$so"
  else
    echo "WARNING: $so not installed for $TRIPLE; OMEdit will not start" >&2
  fi
done

# QML modules and the QtWebEngine runtime assets.
[ -d "$QT/qml" ] && cp -a "$QT/qml" "$QTOUT/qml"
[ -f "$QT/libexec/QtWebEngineProcess" ] && cp -a "$QT/libexec/QtWebEngineProcess" "$QTOUT/libexec/"
[ -d "$QT/resources" ] && cp -a "$QT/resources" "$QTOUT/resources"
mkdir -p "$QTOUT/translations"
[ -d "$QT/translations/qtwebengine_locales" ] &&
  cp -a "$QT/translations/qtwebengine_locales" "$QTOUT/translations/"
fi

# The target's library directories on the build host (lib64 on EL, which has
# no multiarch), and the tree's own library directories outside qt/.
HOST_DIRS=("/usr/lib/$TRIPLE" "/lib/$TRIPLE" /usr/lib64 /lib64 /usr/lib /lib)
TREE_DIRS=()
while read -r d; do TREE_DIRS+=("$d"); done < <(find "$TREE/lib" -type d \
  -not -path "$QTOUT" -not -path "$QTOUT/*" 2>/dev/null)

# The first of the directories after the name that has it, or nothing: an
# unresolvable name is a system library the target provides.
resolve() {
  local name=$1 dir
  shift
  for dir in "$@"; do
    if [ -e "$dir/$name" ]; then
      printf '%s\n' "$dir/$name"
      return 0
    fi
  done
  return 0
}

needed() {
  readelf -d "$1" 2>/dev/null | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p'
}

# A Qt library from the host would be the distribution's Qt, another version.
not_in_kit() {
  echo "ERROR: $1 needs $2, which is not in the Qt kit $QT" >&2
  exit 1
}

# One pass over qt/: what Qt needs comes from qt/lib, the kit or the host, and
# is copied into qt/lib.
deploy_qt() {
  local elf name src
  while read -r elf; do
    is_elf "$elf" || continue
    while read -r name; do
      is_system "/$name" && continue
      [ -e "$QTOUT/lib/$name" ] && continue
      [[ $name != libQt6* ]] || [ -e "$QT/lib/$name" ] || not_in_kit "$elf" "$name"
      src=$(resolve "$name" "$QT/lib" "${HOST_DIRS[@]}")
      [ -n "$src" ] || continue
      cp -aL "$src" "$QTOUT/lib/$name"
      added=1
    done < <(needed "$elf")
  done < <(find "$QTOUT" -type f)
}

# One pass over the rest of the tree. A Qt library goes into qt/lib; anything
# else from the host is copied into the RUNPATH directory.
deploy_tree() {
  local elf name src
  while read -r elf; do
    is_elf "$elf" || continue
    while read -r name; do
      is_system "/$name" && continue
      [ -n "$(resolve "$name" "${TREE_DIRS[@]}")" ] && continue
      if [ -n "$QT" ]; then
        [[ $name != libQt6* ]] || [ -e "$QTOUT/lib/$name" ] || [ -e "$QT/lib/$name" ] ||
          not_in_kit "$elf" "$name"
        if [ ! -e "$QTOUT/lib/$name" ] && [ -e "$QT/lib/$name" ]; then
          cp -aL "$QT/lib/$name" "$QTOUT/lib/$name"
          added=1
        fi
        [ -e "$QTOUT/lib/$name" ] && continue
      fi
      src=$(resolve "$name" "${HOST_DIRS[@]}")
      [ -n "$src" ] || continue
      cp -aL "$src" "$LIBDIR/$name"
      added=1
    done < <(needed "$elf")
  done < <(find "$TREE/bin" "$TREE/lib" \( -path "$QTOUT" -prune \) -o -type f -print 2>/dev/null)
}

while :; do
  added=0
  [ -n "$QT" ] && deploy_qt
  deploy_tree
  [ "$added" = 0 ] && break
done

# RUNPATHs. Not every object arrives with one that reaches the others: the Rust
# cdylib is linked without any at all, and DT_RUNPATH is not inherited from the
# executable, so a library it needs is unfindable even sitting beside it. Every
# ELF gets a RUNPATH computed from where it sits -- the qml/ tree nests to
# several depths: qt/lib for the files in qt/, the RUNPATH directory and qt/lib
# for the others.
patch_rpath() {
  local dir=$1 f rpath
  if [ -n "$QT" ] && [[ $dir == "$QTOUT" || $dir == "$QTOUT"/* ]]; then
    rpath='$ORIGIN:$ORIGIN/'$(realpath --relative-to="$dir" "$QTOUT/lib")
  else
    rpath='$ORIGIN:$ORIGIN/'$(realpath --relative-to="$dir" "$LIBDIR")
    [ -n "$QT" ] && rpath=$rpath:'$ORIGIN/'$(realpath --relative-to="$dir" "$QTOUT/lib")
  fi
  for f in "$dir"/*; do
    [ -f "$f" ] || continue
    [ -L "$f" ] && continue
    is_elf "$f" || continue
    patchelf --set-rpath "$rpath" "$f" 2>/dev/null || true
  done
}
while read -r d; do
  patch_rpath "$d"
done < <({ echo "$TREE/bin"; echo "$LIBDIR"; [ -n "$QT" ] && find "$QTOUT" -type d; } | sort -u)

# Simulating a model links the generated code against this very directory:
#   -L<tree>/lib/<triple>/omc ... -llapack -lblas
# and ld will not accept a bare .so.<n>, only the unversioned symlink a -dev
# package ships. Without these the target needs liblapack-dev installed to
# simulate anything.
for stem in lapack blas; do
  for cand in "$LIBDIR/lib$stem".so.*; do
    [ -e "$cand" ] || continue
    ln -sfn "$(basename "$cand")" "$LIBDIR/lib$stem.so"
    break
  done
done

if [ -n "$QT" ]; then
cat > "$TREE/bin/qt.conf" <<CONF
[Paths]
Prefix = ../lib/$TRIPLE/omc/qt
Libraries = lib
Plugins = plugins
Qml2Imports = qml
LibraryExecutables = libexec
Data = .
Translations = translations
CONF
fi

echo "deployed into $LIBDIR:"
du -sh "$LIBDIR" | sed 's/^/  /'
