#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
headers=$(realpath "$1")
sdk=$2
out=$(realpath -m "$3")
cd "$(dirname "$0")"
mkdir "$out"
for unit in detector test; do
    clang -target arm64-apple-macos14 -O2 -fblocks -Wall -Wextra -Werror \
        -isysroot "$headers" ${CPPFLAGS:-} -c "$unit.c" -o "$out/$unit.o"
done
llvm-nm -gUj "$out/detector.o" | LC_ALL=C sort > "$out/provider.api"
llvm-nm -uj "$out/test.o" | grep '^_DD' | LC_ALL=C sort > "$out/client.api"
diff -u exports.txt "$out/provider.api"
diff -u exports.txt "$out/client.api"
[ "$sdk" != - ] || exit 0
case "$sdk" in /*) ;; *) echo "use absolute SDK path" >&2; exit 2;; esac
link() {
    ld64.lld -arch arm64 -platform_version macos 14 27 -Z -syslibroot "$sdk" \
        -ignore_auto_link -fixup_chains -no_uuid -adhoc_codesign -undefined error \
        --error-limit=0 "$@" "$sdk/System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation" \
        "$sdk/usr/lib/libSystem.B.dylib"
}
name=DataDetectorsCore
link -dylib -install_name "/System/Library/PrivateFrameworks/$name.framework/Versions/A/$name" \
    -exported_symbols_list exports.txt "$out/detector.o" -o "$out/$name"
link "$out/test.o" "$out/$name" -o "$out/client"
if link "$out/test.o" -o "$out/omitted" 2>"$out/omitted.log"; then
    echo 'unexpected link without detector' >&2
    exit 1
fi
sed -n 's/^ld64.lld: error: undefined symbol: //p' "$out/omitted.log" | LC_ALL=C sort -u > "$out/missing"
diff -u exports.txt "$out/missing"
if grep 'error:' "$out/omitted.log" | grep -v '^ld64.lld: error: undefined symbol: '; then
    exit 1
fi
