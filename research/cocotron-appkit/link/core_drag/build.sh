#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# Strict SDK link only. No test doubles or guest build.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cg=$(realpath "$1")
mkdir "$2"
cd "$2"
for src in provider.c probe.cpp; do
    clang --target=arm64-apple-macos14 -ffreestanding -fno-stack-protector -O2 \
        -Wall -Wextra -Werror -c "$here/$src"
done
link() {
    ld64.lld -arch arm64 -platform_version macos 14 14 -Z -undefined error \
        --error-limit=0 -adhoc_codesign -no_uuid -fixup_chains -dylib "$@"
}
link -install_name /usr/lib/libTirolCoreDrag.dylib provider.o "$cg" -o libTirolCoreDrag.dylib
printf '%s\n' _CoreDragGetCurrentDrag _CoreDragSetImage > expected
llvm-nm -gjU libTirolCoreDrag.dylib > exports
diff -u expected exports
if link probe.o "$cg" -o omitted.dylib 2> omitted.log; then exit 1; fi
sed -n 's/^.*undefined symbol: //p' omitted.log | LC_ALL=C sort > missing
diff -u expected missing
link probe.o "$cg" libTirolCoreDrag.dylib -o probe.dylib
link probe.o provider.o "$cg" -o embedded.dylib
