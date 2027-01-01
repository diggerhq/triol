#!/bin/sh
# C04 shared Darwin provider for launches using C05's protected entry point.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$1
mkdir -p "$out"
clang --target=arm64-apple-macos14 -c "$here/src/libsystem.S" -o "$out/libsystem.o"
clang --target=arm64-apple-macos14 -c "$here/../stack-protector/protector.S" -o "$out/protector.o"
clang --target=arm64-apple-macos14 -O2 -ffreestanding -fstack-protector-strong -Wall -Wextra \
    -c "$here/../stdio/stdio.c" -o "$out/stdio.o"
clang --target=arm64-apple-macos14 -c "$here/../udivti3/udivti3.S" -o "$out/udivti3.o"
clang --target=arm64-apple-macos14 -c "$here/../abort/abort.S" -o "$out/abort.o"
clang --target=arm64-apple-macos14 -c "$here/../file-io/file.S" -o "$out/file.o"
clang --target=arm64-apple-macos14 -O2 -ffreestanding -fstack-protector-strong -Wall -Wextra \
    -c "$here/../c-strings/strings.c" -o "$out/strings.o"
# L01's slow path must preserve the caller's vector registers and x18.
tlv="$here/../tlv/guest"
clang --target=arm64-apple-macos14 -O2 -ffreestanding -fno-builtin -fno-stack-protector \
    -mgeneral-regs-only -ffixed-x18 -mno-outline-atomics -c "$tlv/tlv.c" -o "$out/tlv.o"
clang --target=arm64-apple-macos14 -c "$tlv/tlv_thunk.S" -o "$out/tlv_thunk.o"
ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign \
    -no_function_starts -no_data_in_code_info -dylib -compatibility_version 1.0.0 \
    -unexported_symbol _tlv_initial_tsd -unexported_symbol _tlv_slow \
    -unexported_symbol _tirol_tlv_arena_in_use \
    -current_version 1.0.0 -install_name /usr/lib/libSystem.B.dylib \
    -o "$out/libSystem.B.dylib" "$out/libsystem.o" "$out/protector.o" "$out/stdio.o" "$out/udivti3.o" "$out/abort.o" "$out/file.o" "$out/strings.o" \
    "$out/tlv.o" "$out/tlv_thunk.o"
