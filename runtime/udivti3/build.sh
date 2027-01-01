#!/bin/sh
# Stage the C04 extension locally until the coordinator wires it in.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$1
sh "$here/../libsystem/build-protected.sh" "$out"
mv "$out/libSystem.B.dylib" "$out/without.dylib"
clang --target=arm64-apple-macos14 -c "$here/udivti3.S" -o "$out/udivti3.o"
ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign \
    -no_function_starts -no_data_in_code_info -dylib -compatibility_version 1.0.0 \
    -current_version 1.0.0 -install_name /usr/lib/libSystem.B.dylib \
    -o "$out/libSystem.B.dylib" "$out/libsystem.o" "$out/protector.o" "$out/stdio.o" "$out/udivti3.o"
