#!/usr/bin/env bash

EXIT=0
for f in "$@"; do
  CONTINUE=1
  while test "$CONTINUE" = "1"; do
    CONTINUE=0
    for i in `egrep "^ *(public|protected)? *import" "$f" | grep -o "import \+[A-Za-z0-9_]\+ *;" | cut -d" " -f2 | cut -d";" -f1`; do
      if ! grep "$i" "$f" | grep -q -v "import \+$i *[;]"; then
        echo "Unused import $i in $f"
        sed -i.bak "/^ *[a-z]* *import *$i *;/d" "$f"
        rm -f "$f.bak"
        CONTINUE=1
        EXIT=1
      fi
    done
  done
done
# NOERROR=1: remove the unused imports but do not fail.
if test "$NOERROR" = "1"; then
  exit 0
fi
exit "$EXIT"
