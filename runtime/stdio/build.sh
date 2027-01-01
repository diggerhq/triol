#!/bin/sh
# Test composition of the protected C04 provider, leaving shared wiring untouched.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$1
sh "$here/../libsystem/build-protected.sh" "$out"
clang --target=arm64-apple-macos14 -O2 -ffreestanding -fstack-protector-strong \
    -Wall -Wextra -c "$here/stdio.c" -o "$out/stdio.o"
ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign \
    -no_function_starts -no_data_in_code_info -dylib -compatibility_version 1.0.0 \
    -current_version 1.0.0 -install_name /usr/lib/libSystem.B.dylib \
    -o "$out/libSystem.B.dylib" "$out/libsystem.o" "$out/protector.o" "$out/stdio.o"
