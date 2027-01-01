#!/usr/bin/env bash
# R05 check: Objective-C runtime conformance suite, host run against R01.
#  1. coverage: the test image imports all 110 E04-ranked libobjc symbols
#  2. R01 build (its own tools/build.py), every test in its own qemu-aarch64 process,
#     statuses compared with profiles/host-r01.tsv (PASS/FAIL/FAULT/UNSUPPORTED per test)
#  3. negative control: R01 with a planted method-cache bug; every cache_* test must
#     turn from PASS to FAIL and no other test may change
# Exit 0 = all three hold. Build products go to $R05_OUT (default qa/objc/build, ignored).
# R01 source: $R01_SRC (its runtime/objc dir), else runtime/objc in this tree, else
# origin/worker/R01 fetched into the build dir (R01 is not on main yet).
# Needs: python3, clang + ld64.lld + llvm-nm (LLVM 19), libc++ headers, qemu-aarch64,
# git, and network for R01's build (it fetches objc4's llvm-*.h unless R01_NCSA_CACHE).
# Extra R01 build.py options: $R01_BUILD_ARGS (e.g. "--libcxx DIR --resource-dir DIR").
# Extra clang resource dir for the suite: $R05_RESOURCE_DIR.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(git -C "$here" rev-parse --show-toplevel)
out=${R05_OUT:-$here/build}
mkdir -p "$out"
suite=(python3 -I "$here/tools/suite.py")
rd=(); [ -n "${R05_RESOURCE_DIR:-}" ] && rd=(--resource-dir "$R05_RESOURCE_DIR")
r01args=(); [ -n "${R01_BUILD_ARGS:-}" ] && read -r -a r01args <<<"$R01_BUILD_ARGS"
[ -n "${R01_NCSA_CACHE:-}" ] && r01args+=(--ncsa-cache "$R01_NCSA_CACHE")

if [ -n "${R01_SRC:-}" ]; then src=$R01_SRC
elif [ -f "$root/runtime/objc/tools/build.py" ]; then src=$root/runtime/objc
else
  src=$out/r01-src/runtime/objc
  if [ ! -f "$src/tools/build.py" ]; then
    git -C "$root" fetch -q --depth 1 origin worker/R01
    rm -rf "$out/r01-src"; mkdir -p "$out/r01-src"
    git -C "$root" archive FETCH_HEAD runtime/objc | tar -x -C "$out/r01-src"
    git -C "$root" rev-parse FETCH_HEAD > "$out/r01-src/COMMIT"
  fi
fi
echo "R01 source: $src"

"${suite[@]}" build --out "$out/suite" "${rd[@]}"
"${suite[@]}" coverage --out "$out/suite"

rm -rf "$out/r01"; mkdir -p "$out/r01"
cp -r "$src/." "$out/r01/"; rm -rf "$out/r01/build"
python3 -I "$out/r01/tools/build.py" --out "$out/r01/build" "${r01args[@]}"
"${suite[@]}" run --out "$out/suite" --libobjc "$out/r01/build/libobjc.A.dylib" --label r01
"${suite[@]}" compare "$out/suite/results/r01/results.tsv" "$here/profiles/host-r01.tsv"

python3 -I "$here/tools/plant.py" --r01 "$src" --out "$out/planted" "${r01args[@]}"
"${suite[@]}" run --out "$out/suite" --libobjc "$out/planted/libobjc.A.dylib" --label planted
python3 -I "$here/tools/negative.py" "$out/suite/results/r01/results.tsv" "$out/suite/results/planted/results.tsv"
echo "R05 check: PASS"
