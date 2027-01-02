#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
cd "$(dirname "$0")"
out=$1
mkdir "$out"
for src in spaces.c window.m uuid.c ../gray/gray.c guest.m; do
    base=$(basename "$src")
    clang -target arm64-apple-macos14 -ffreestanding -O2 -Wall -Wextra -Werror \
        -Iabi -c "$src" -o "$out/${base%.*}.o"
done
export LC_ALL=C
llvm-nm -uj "$out/guest.o" | sort >"$out/imports"
llvm-nm -gjU "$out/spaces.o" "$out/window.o" "$out/gray.o" "$out/uuid.o" | sort >"$out/definitions"
for names in imports definitions; do
    grep -Fxf exports.txt "$out/$names" >"$out/$names.six"
    diff -u exports.txt "$out/$names.six"
done
link() {
    ld64.lld -arch arm64 -platform_version macos 14 14 -Z -pagezero_size 0x4000 \
        -no_uuid -adhoc_codesign -fixup_chains -undefined error --error-limit=0 \
        "$out/guest.o" "$@" -o "$out/client"
}
if link 2>"$out/omitted.log"; then exit 1; fi
sed -n 's/^ld64.lld: error: undefined symbol: //p' "$out/omitted.log" | \
    grep -Fxf exports.txt | sort -u >"$out/omitted"
diff -u exports.txt "$out/omitted"
echo 'PASS arm64 providers, six client references and omitted-provider control'
if [ "$#" -gt 1 ]; then
    shift
    link -syslibroot "$@"
fi
