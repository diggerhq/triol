#!/bin/sh
# Only for an independently configured disposable Darling source/build pair.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
scratch=$(realpath "$1")
src="$scratch/darling"
build="$scratch/build"
out="$scratch/sandbox-review"
unit="$src/src/sandbox/sandbox.c"
target=src/sandbox/libsystem_sandbox.dylib
test "$(realpath "$unit")" = "$unit"
test "$(realpath "$build")" = "$build"
grep -Fxq "CMAKE_HOME_DIRECTORY:INTERNAL=$src" "$build/CMakeCache.txt"
grep -Fxq "CMAKE_CACHEFILE_DIR:INTERNAL=$build" "$build/CMakeCache.txt"
mkdir "$out"
python3 -B "$here/fix.py" "$unit" "$out/fixed.c"
cp "$unit" "$out/original.c"
ninja -C "$build" -t commands "$target" > "$out/commands.txt"
grep -F "sandbox/sandbox.c" "$out/commands.txt" > "$out/compile.txt"
replay() {
    ninja -C "$build" -d keeprsp -v "$target" > "$out/$1.log" 2>&1 || {
        tail -40 "$out/$1.log" >&2
        exit 1
    }
    grep -Fq "sandbox/sandbox.c" "$out/$1.log"
    cp "$build/$target" "$out/$1.dylib"
}
# Replace the scratch entry with a new inode, even if the original was hardlinked.
replace_unit() {
    cp "$1" "$out/next.c"
    mv "$out/next.c" "$unit"
}
trap 'replace_unit "$out/original.c"' EXIT
replace_unit "$out/original.c"
replay stock
python3 -B "$here/sdk.py" "$2" "$3" "$out/stock.dylib"
replace_unit "$out/fixed.c"
replay candidate
python3 -B "$here/sdk.py" "$2" "$3" "$out/stock.dylib" --replacement "$out/candidate.dylib"
