#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
set -eu
headers=$(realpath "$1")
out=$(realpath -m "$2")
cd "$(dirname "$0")"
mkdir -p "$out"
for unit in LayerHost test; do
    clang -target arm64-apple-macos11 -isysroot "$headers" -O2 -Wall -Werror \
        -fno-objc-arc -fexceptions -fobjc-exceptions \
        -Xclang -fno-objc-convert-messages-to-runtime-calls \
        -c "$unit.m" -o "$out/$unit.o"
done
llvm-nm -uj "$out/LayerHost.o" > "$out/LayerHost.imports"
llvm-nm -gUj "$out/LayerHost.o" > "$out/LayerHost.defs"
llvm-nm -uj "$out/test.o" > "$out/test.imports"
llvm-objdump --macho --objc-meta-data "$out/LayerHost.o" > "$out/LayerHost.meta"
for type in CLASS METACLASS; do
    grep -Fxq "_OBJC_${type}_\$_CALayer" "$out/LayerHost.imports"
    for name in CALayerHost CAContext; do
        grep -Fxq "_OBJC_${type}_\$_$name" "$out/LayerHost.defs"
    done
done
grep -Fxq '_OBJC_CLASS_$_CALayerHost' "$out/test.imports"
for method in contextId setContextId: preservesFlip setPreservesFlip: _renderContentsInContext:; do
    grep -Fq -- "-[CALayerHost $method]" "$out/LayerHost.meta"
done
if grep -Ei 'cairo|test_adapter|bootstrap_|IOSurface|OpenGL' "$out/LayerHost.imports"; then
    exit 1
fi
echo 'PASS arm64 client demand, superclass imports, class definitions and host methods'
