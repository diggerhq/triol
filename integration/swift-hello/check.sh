#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
d=$(realpath "${1:?supply the absolute scratch directory from README.md}")
w=$d/runtime/swift/work
tbd=$d/runtime/tbd
core=$w/install-core/lib/swift/libswiftCore.dylib
out=$(mktemp -d "$d/hello.XXXXXX")
echo "Evidence in $out"
cd "$out"
export LD_LIBRARY_PATH="$w/hostlibs${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
swiftc=$w/tc/usr/bin/swiftc
"$swiftc" --version
"$swiftc" -target arm64-apple-macosx27.0 -sdk "$w/sysroot" -resource-dir "$w/res" \
    -Xcc "-fmodule-map-file=$w/res/shims/module.modulemap" -module-cache-path "$out/cache" \
    -Xfrontend -disable-implicit-concurrency-module-import \
    -Xfrontend -disable-implicit-string-processing-module-import \
    -O -module-name Hello -c "$here/main.swift" -o hello.o

# Explicit inputs only. No driver search of L15's bootstrap sysroot for libraries.
link() {
    ld64.lld -arch arm64 -platform_version macos 27.0 27.0 -Z -ignore_auto_link \
        -no_uuid -no_adhoc_codesign -no_function_starts -no_data_in_code_info \
        -pagezero_size 0x4000 -fixup_chains hello.o "$1" "$tbd/libSystem.B.tbd" -o "$2"
}
link "$core" hello
llvm-otool -L hello | tee loads.txt
llvm-nm -m -u hello > imports.txt
grep -F '_swift_retain (from libswiftCore)' imports.txt
if grep -F 'Concurrency' loads.txt; then exit 1; fi

python3 "$here/negative.py" "$w"
if link libswiftCore.dylib negative 2>negative.log; then
    echo "missing retain unexpectedly linked" >&2
    exit 1
fi
grep 'undefined symbol:' negative.log > errors.txt
test "$(cat errors.txt)" = 'ld64.lld: error: undefined symbol: _swift_retain'
cat errors.txt
sha256sum "$here/main.swift" hello "$core"
sh "$root/integration/dynamic/fixtures/build.sh" "$out/images"
cp hello images/c06prog
cp "$core" images/libc06.dylib
python3 -B "$here/guest.py" "$out"
