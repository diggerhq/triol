#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
headers=$(realpath "$1")
sdk=$(realpath "$2")
out=$(realpath -m "$3")
cd "$(dirname "$0")"
mkdir -p "$out"
units="network test"
feature=
if [ "${TIROL_NETWORK_CONNECTIONS:-0}" = 1 ]; then
    units="$units nine"
    feature=-DTIROL_NETWORK_CONNECTIONS
    LC_ALL=C sort exports.txt connection.exports > "$out/exports.txt"
else
    cp exports.txt "$out/exports.txt"
fi
for unit in $units; do
    clang -target arm64-apple-macos14 -O2 -fblocks -fno-objc-arc -fno-exceptions -fno-objc-exceptions -Wall -Werror \
        -isysroot "$headers" -DDARLING $feature -c "$unit.m" -o "$out/$unit.o"
done
llvm-nm -gUj "$out/network.o" | grep -E '^_(nw_|NW_|tirol_nw_)' | LC_ALL=C sort > "$out/provider.api"
diff -u "$out/exports.txt" "$out/provider.api"
llvm-nm -uj "$out/test.o" | grep -E '^_(nw_|NW_|tirol_nw_)' | LC_ALL=C sort > "$out/client.api"
diff -u "$out/exports.txt" "$out/client.api"
if [ "$2" = "-" ]; then
    if [ -n "$feature" ]; then sh omissions.sh "$out"; fi
    exit 0
fi
link() {
    "${LD64:-ld64.lld}" -arch arm64 -platform_version macos 14 27 -Z -syslibroot "$sdk" \
        -ignore_auto_link -fixup_chains -no_uuid -adhoc_codesign -undefined error \
        "$@" "$sdk/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation" \
        "$sdk/usr/lib/libobjc.A.dylib" "$sdk/usr/lib/libSystem.B.dylib"
}
link -dylib -install_name /System/Library/Frameworks/Network.framework/Versions/A/Network \
    -exported_symbols_list "$out/exports.txt" "$out/network.o" -o "$out/Network"
link "$out/test.o" "$out/Network" -o "$out/client"
if [ -n "$feature" ]; then sh omissions.sh "$out" "$out/Network" "$sdk"; fi
