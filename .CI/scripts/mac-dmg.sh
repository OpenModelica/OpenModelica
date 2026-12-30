#!/usr/bin/env bash
# Wrap the macOS .app bundles of a directory in a compressed .dmg from Linux,
# where there is no hdiutil: `xorrisofs -hfsplus` writes the HFS+ filesystem,
# libdmg-hfsplus' `dmg` compresses it. Both are in the rust build-deps image.
# xorrisofs writes the data of hard-linked files once.
#
#   mac-dmg.sh <dir> <out.dmg> [volume-name]

set -eu

if [ $# -lt 2 ] || [ $# -gt 3 ]; then
  echo "usage: $0 <dir> <out.dmg> [volume-name]" >&2
  exit 2
fi

dir=$1
out=$2
vol=${3:-OpenModelica}

XORRISOFS=${XORRISOFS:-$(command -v xorrisofs || true)}
DMG=${DMG:-$(command -v dmg || true)}
for tool in "$XORRISOFS" "$DMG"; do
  if [ -z "$tool" ]; then
    echo "ERROR: xorrisofs and dmg (libdmg-hfsplus) are both needed" >&2
    exit 1
  fi
done

if ! ls -d "$dir"/*.app > /dev/null 2>&1; then
  echo "ERROR: no .app in '$dir'" >&2
  exit 1
fi

stage=$(dirname "$out")/.dmg-stage.$$
iso=$(dirname "$out")/.dmg-stage.$$.iso
trap 'rm -rf "$stage" "$iso"' EXIT
rm -rf "$stage"
mkdir -p "$stage"

# One cp for all bundles keeps the hard links between them. Linking the stage
# too, where the filesystem allows: a bundle is over a gigabyte.
if ! cp -al "$dir"/*.app "$stage/" 2> /dev/null; then
  rm -rf "$stage"
  mkdir -p "$stage"
  cp -a "$dir"/*.app "$stage/"
fi
ln -s /Applications "$stage/Applications"  # drag-to-install

"$XORRISOFS" -hfsplus -V "$vol" -D -l -no-pad -r -dir-mode 0755 -o "$iso" "$stage"
rm -f "$out"
"$DMG" "$iso" "$out"

if [ ! -s "$out" ]; then
  echo "ERROR: $out was not written" >&2
  exit 1
fi
ls -l "$out"
