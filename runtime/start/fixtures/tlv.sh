#!/bin/sh
# Use the same protected provider as C05 launches.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$1
mkdir -p "$out"
sh "$here/../../libsystem/build-protected.sh" "$out"
CF="--target=arm64-apple-macos14 -O2 -ffreestanding -fno-builtin -fno-stack-protector -mgeneral-regs-only -ffixed-x18 -mno-outline-atomics"
LF="-arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign -no_function_starts -no_data_in_code_info"
clang $CF -DDEPENDENCY -c "$here/tlv.c" -o "$out/dep.o"
clang $CF -c "$here/tlv.c" -o "$out/main.o"
ld64.lld $LF -no_fixup_chains -dylib -install_name /usr/lib/libc05fix.dylib \
  -o "$out/libc05fix.dylib" "$out/dep.o" "$out/libSystem.B.dylib"
ld64.lld $LF -no_fixup_chains -pagezero_size 0x4000 -o "$out/c05prog" "$out/main.o" \
  "$out/libc05fix.dylib" "$out/libSystem.B.dylib"
# Re-link the protected objects with only the registration export hidden.
ld64.lld $LF -dylib -install_name /usr/lib/libSystem.B.dylib -unexported_symbol _tirol_tlv_register \
  -unexported_symbol _tlv_initial_tsd -unexported_symbol _tlv_slow \
  -unexported_symbol _tirol_tlv_arena_in_use -o "$out/no-register.dylib" \
  "$out/libsystem.o" "$out/protector.o" "$out/stdio.o" "$out/udivti3.o" "$out/abort.o" \
  "$out/file.o" "$out/strings.o" "$out/tlv.o" "$out/tlv_thunk.o"
