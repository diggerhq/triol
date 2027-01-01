#!/usr/bin/env bash
# R01 check: I01 import pin, build libobjc.A.dylib from objc4-951.7 + the Tirol port,
# inspect it, tagged-pointer probe (positive and swapped-slot negative), port glue tests
# (positive and negative). Exit 0 = pass. Run from anywhere.
# Needs: python3, clang + ld64.lld + llvm-nm (LLVM 19 and 21 tested), libc++ headers
# (libc++-19-dev or newer), qemu-aarch64 (user mode) unless the host is aarch64 Linux,
# and network access to raw.githubusercontent.com unless R01_NCSA_CACHE names a directory
# holding objc4's llvm-*.h (see README).
set -euo pipefail
cd "$(dirname "$0")"
root=$(git rev-parse --show-toplevel)
python3 -I "$root/policy/imports/imports.py" check runtime/objc/upstream
cache=()
if [ -n "${R01_NCSA_CACHE:-}" ]; then cache=(--ncsa-cache "$R01_NCSA_CACHE"); fi
python3 -I tools/build.py "${cache[@]}"
python3 -I tools/inspect.py
python3 -I tests/tagged/run.py build/libobjc.A.dylib
if python3 -I tests/tagged/run.py build/libobjc.A.dylib --swap 2,3; then
  echo "FAIL negative: tagged probe missed a tag table swapped by one slot" >&2; exit 1
fi
echo "PASS negative: swapped tag table slot is caught"
python3 -I tests/port/run.py build/libobjc.A.dylib --negative
echo "R01 check: PASS"
