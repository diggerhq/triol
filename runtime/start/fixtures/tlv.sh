#!/bin/sh
# Synthetic libSystem exports L01 alongside C04. No changes to the normal C05 fixtures.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$1
mkdir -p "$out"
tlv="$here/../../tlv/guest"
CF="--target=arm64-apple-macos14 -O2 -ffreestanding -fno-builtin -fno-stack-protector -mgeneral-regs-only -ffixed-x18 -mno-outline-atomics"
LF="-arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign -no_function_starts -no_data_in_code_info"
clang $CF -c "$tlv/tlv.c" -o "$out/l01.o"
clang $CF -c "$tlv/tlv_thunk.S" -o "$out/thunk.o"
clang $CF -c "$here/../../libsystem/src/libsystem.S" -o "$out/system.o"
ld64.lld $LF -dylib -install_name /usr/lib/libSystem.B.dylib -o "$out/libSystem.B.dylib" \
  "$out/system.o" "$out/l01.o" "$out/thunk.o"
clang $CF -DDEPENDENCY -c "$here/tlv.c" -o "$out/dep.o"
clang $CF -c "$here/tlv.c" -o "$out/main.o"
ld64.lld $LF -no_fixup_chains -dylib -install_name /usr/lib/libc05fix.dylib \
  -o "$out/libc05fix.dylib" "$out/dep.o" "$out/libSystem.B.dylib"
ld64.lld $LF -no_fixup_chains -pagezero_size 0x4000 -o "$out/c05prog" "$out/main.o" \
  "$out/libc05fix.dylib" "$out/libSystem.B.dylib"
python3 -I "$here/../tools/round_linkedit.py" "$out/libSystem.B.dylib" "$out/libc05fix.dylib" "$out/c05prog"
# Keep bootstrap intact but hide the registration export.
ld64.lld $LF -dylib -install_name /usr/lib/libSystem.B.dylib -unexported_symbol _tirol_tlv_register \
  -o "$out/no-register.dylib" "$out/system.o" "$out/l01.o" "$out/thunk.o"
python3 -I "$here/../tools/round_linkedit.py" "$out/no-register.dylib"
