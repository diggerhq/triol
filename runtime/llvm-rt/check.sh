#!/bin/sh
set -eu
cd "$(dirname "$0")"
out=${L08_OUT:-$(mktemp -d)}
echo "L08 build directory $out"
python3 -IBu tools/build.py --out "$out" --cache "${L08_CACHE:-$out/cache}" -j "${JOBS:-4}"
python3 -IB tools/check_abi.py "$out/lib" "$out/third_party/llvm-runtimes"
python3 -IBu tests/check.py "$out"
