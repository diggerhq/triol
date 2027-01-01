#!/bin/sh
# Build the C06 guest images into OUT (never committed):
#   c06prog              /bin/c06prog, imports libc06 and libSystem
#   libc06.dylib         /usr/lib/libc06.dylib, one initializer, imports libSystem
#   libc06-noinit.dylib  the same library without its initializer (negative control)
#   libc06-badfixup.dylib  libc06 with its bind moved into __TEXT (tools/malform.py)
#   libSystem.B.dylib    C04's library, from runtime/libsystem/src unchanged
#   dyld                 C05's interpreter (START below), built by its own script
# Link flags follow C05 (runtime/start/fixtures/build.sh): classic dyld opcodes, because
# A12 rejects __init_offsets, and __LINKEDIT rounded to the page for C03.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
out=$1
START=${C06_START:-$here/../../../runtime/start}
mkdir -p "$out"
T=arm64-apple-macos14
BASE="-arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign -no_function_starts -no_data_in_code_info"
LF="$BASE -no_fixup_chains"
CF="--target=$T -O2 -fno-stack-protector -fno-builtin -ffreestanding"
DY="-dylib -compatibility_version 1.0.0 -current_version 1.0.0"
clang --target=$T -c "$root/runtime/libsystem/src/libsystem.S" -o "$out/libsystem.o"
ld64.lld $BASE $DY -install_name /usr/lib/libSystem.B.dylib -o "$out/libSystem.B.dylib" "$out/libsystem.o"
clang $CF -c "$here/libc06.c" -o "$out/libc06.o"
clang $CF -DC06_NO_INIT -c "$here/libc06.c" -o "$out/libc06-noinit.o"
for v in libc06 libc06-noinit; do
  ld64.lld $LF $DY -install_name /usr/lib/libc06.dylib -o "$out/$v.dylib" "$out/$v.o" "$out/libSystem.B.dylib"
done
clang $CF -c "$here/c06prog.c" -o "$out/c06prog.o"
ld64.lld $LF -pagezero_size 0x4000 -o "$out/c06prog" "$out/c06prog.o" \
  "$out/libSystem.B.dylib" "$out/libc06.dylib"
python3 -I "$START/tools/round_linkedit.py" "$out/libSystem.B.dylib" "$out/libc06.dylib" \
  "$out/libc06-noinit.dylib" "$out/c06prog"
[ -n "${C06_NO_MALFORM:-}" ] || python3 -I "$here/../tools/malform.py" "$out/libc06.dylib" "$out/libc06-badfixup.dylib"
sh "$START/guest/build.sh" "$out"
rm -f "$out"/*.o
