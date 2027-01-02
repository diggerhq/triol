#!/bin/sh
set -eu
kernel=${1:?path to libsystem_kernel.dylib}
out=${2:?output directory}
mkdir -p "$out"
clang --target=arm64-apple-macos14 -c "$(dirname "$0")/compat.S" \
    ${DROP_SLEEP:+-DDROP_SLEEP} -o "$out/compat.o"
ld64.lld -arch arm64 -platform_version macos 14 14 -dylib \
    -install_name /usr/lib/system/libdarling_compat.dylib \
    -o "$out/libdarling_compat.dylib" "$out/compat.o" "$kernel"
