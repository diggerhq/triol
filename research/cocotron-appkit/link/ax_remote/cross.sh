#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
headers=$(realpath "$1")
root=$(realpath "$2")
out=$(realpath -m "$3")
mkdir "$out"
cd "$(dirname "$0")"
flags=(-target arm64-apple-macos14 -O2 -isysroot "$headers" -fblocks -fno-objc-arc)
for f in "$headers"/System/Library/Frameworks/*.framework/Frameworks; do
    flags+=(-iframework "$f")
done
clang "${flags[@]}" -Wall -Werror -Wno-deprecated-declarations -c probe.m -o "$out/probe.o"
llvm-nm -uj "$out/probe.o" > "$out/imports"
ld64.lld -arch arm64 -platform_version macos 14 27 -Z -syslibroot "$root" \
    -ignore_auto_link -fixup_chains -adhoc_codesign -undefined error --error-limit=0 \
    "$out/probe.o" -F/System/Library/Frameworks -framework AppKit -framework Foundation \
    -framework ApplicationServices -framework CoreFoundation -L/usr/lib -lobjc -lSystem \
    -o "$out/probe"
