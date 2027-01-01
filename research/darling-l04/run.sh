#!/bin/sh
# Run inside Debian trixie, with a dedicated scratch directory.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
export OUT=$(mkdir -p "${1:?scratch directory}" && cd "$1" && pwd)
export PATH=/usr/lib/llvm-19/bin:$PATH
if [ ! -f "$OUT/inventory.json" ]; then
    unset DARLING_REV COMPONENTS SRC
    PATH="$here/tools:$PATH" sh "$here/../darling-userland/build.sh"
fi
python3 -I "$here/relink.py" "$OUT"
python3 -I "$here/verify.py" "$OUT"
