#!/bin/sh
# Build the C05 fixtures into OUT: libc05fix.dylib, c05prog, and C04's libSystem.B.dylib
# (from runtime/libsystem/src, unchanged). Classic dyld opcodes (-no_fixup_chains): with
# chained fixups ld64.lld emits __init_offsets, which A12 rejects (init_func_offsets).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
out=$1
T=arm64-apple-macos14
BASE="-arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign -no_function_starts -no_data_in_code_info"
LF="$BASE -no_fixup_chains"
clang --target=$T -c "$root/runtime/libsystem/src/libsystem.S" -o "$out/libsystem.o"
# libSystem keeps chained fixups (as C04 links it): it has no fixups, and A12 reads an
# empty classic bind stream (bind_size 0) as "bind stream without DONE".
ld64.lld $BASE -dylib -install_name /usr/lib/libSystem.B.dylib -compatibility_version 1.0.0 \
  -current_version 1.0.0 -o "$out/libSystem.B.dylib" "$out/libsystem.o"
clang --target=$T -O2 -fno-stack-protector -fno-builtin -ffreestanding -c "$here/fix.c" -o "$out/fix.o"
ld64.lld $LF -dylib -install_name /usr/lib/libc05fix.dylib -compatibility_version 1.0.0 \
  -current_version 1.0.0 -o "$out/libc05fix.dylib" "$out/fix.o" \
  "$out/libSystem.B.dylib"
clang --target=$T -O2 -fno-stack-protector -fno-builtin -ffreestanding -c "$here/prog.c" -o "$out/prog.o"
clang --target=$T -c "$here/prog.S" -o "$out/prog_s.o"
ld64.lld $LF -pagezero_size 0x4000 -o "$out/c05prog" "$out/prog_s.o" "$out/prog.o" \
  "$out/libSystem.B.dylib" "$out/libc05fix.dylib"
python3 -I "$here/../tools/round_linkedit.py" "$out/libSystem.B.dylib" "$out/libc05fix.dylib" "$out/c05prog"
