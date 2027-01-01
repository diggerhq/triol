#!/bin/bash
# Rebuild the provisional inputs in a fresh directory. Requires the pinned Git objects.
set -euo pipefail
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
l08=57c9124617d92e3b81c7e5bcbf9991f5c914ee74
r01=22f4be33a8150515243c233b4270d49c09e92fd1
l06=af357169d3d8585817ec390da8c3783804ee28ca
extract() {
    git -C ../.. archive "$1" "$2" | tar -xC "$out"
}
extract "$l08" runtime/llvm-rt
extract "$r01" runtime/objc
extract "$l06" runtime/libpthread
extract HEAD policy
python3 -IB "$out/runtime/llvm-rt/tools/build.py" --out "$out/l08" --cache "${L08_CACHE:-$out/cache}" -j 4
python3 -IB "$out/runtime/objc/tools/build.py" --out "$out/r01"
python3 -IB - "$out" <<'PY'
import runpy
import sys

out = sys.argv[1]
runpy.run_path(out + "/runtime/libpthread/tools/run.py")["build"](out + "/l06", None)
PY
verify() {
    local name
    name=$(basename "$1" .dylib)
    ./generate.py "$1" "$out/$name.tbd" --provisional "$2"
    cmp "$name.tbd" "$out/$name.tbd"
    sha256sum "$1"
}
for image in "$out"/l08/lib/*.dylib; do verify "$image" "$l08"; done
verify "$out/r01/libobjc.A.dylib" "$r01"
verify "$out/l06/libsystem_pthread.dylib" "$l06"
