#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
cd "$(dirname "$0")"
out=$1
shift
clang -target arm64-apple-macos14 -O2 -ffreestanding -Wall -Wextra -Werror -c probe.c -o "$out/probe.o"
llvm-nm -uj "$out/probe.o" | LC_ALL=C sort > "$out/imports"
diff -u exports.txt "$out/imports"
link() {
    ld64.lld -arch arm64 -platform_version macos 14 27 -Z -no_uuid -adhoc_codesign \
        -fixup_chains -undefined error --error-limit=0 "$out/probe.o" "$@"
}
missing() {
    label=$1
    shift
    if link -dylib -o "$out/$label" "$@" 2>"$out/$label.log"; then
        echo "unexpected standalone link" >&2
        exit 1
    fi
    sed -n 's/^ld64.lld: error: undefined symbol: //p' "$out/$label.log" |
        LC_ALL=C sort -u > "$out/$label.missing"
    if grep 'error:' "$out/$label.log" | grep -v '^ld64.lld: error: undefined symbol: '; then
        exit 1
    fi
}
missing absent
diff -u exports.txt "$out/absent.missing"
if [ -n "${ZIGINC:-}" ]; then
    clang -target arm64-apple-macos14 -O2 -fblocks -I"$out" -DDEPLOYMENT_RUNTIME_SWIFT=0 \
        -isystem "$SWIFT" -isystem "$ZIGINC" -c arm.c -o "$out/arm.o"
    llvm-nm -gUj "$out/arm.o" | grep -Fx -f exports.txt | LC_ALL=C sort > "$out/api"
    diff -u exports.txt "$out/api"
    llvm-nm -uj "$out/arm.o" | LC_ALL=C sort -u > "$out/deps"
    missing subset "$out/arm.o"
    diff -u "$out/deps" "$out/subset.missing"
fi
if [ "$#" -gt 0 ]; then
    link -o "$out/probe" "$@"
    llvm-objdump --macho --dylibs-used "$out/probe"
fi
