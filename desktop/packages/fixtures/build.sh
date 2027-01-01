#!/bin/sh
# Build the H03 fixtures into OUT (original, Apache-2.0):
#   libSystem.B.dylib  C04's libSystem, built exactly as runtime/start/fixtures/build.sh does
#   hello.arm64        the arm64 program (C05 flags, __LINKEDIT page-rounded before packaging)
#   Hello              universal file: x86_64 decoy, arm64e decoy, arm64 hello (in that order)
#   app/               Hello.app tree, README.txt and an Applications -> /Applications link
#   Hello.hfs          HFSX volume of app/ (tools/h03img.py), checked by fsck.hfsplus
#   Hello.dmg          UDIF image of Hello.hfs, checked by 7-Zip
set -eu
here=$(cd "$(dirname "$0")" && pwd)
pkg=$(cd "$here/.." && pwd)
root=$(cd "$pkg/../.." && pwd)
out=$1
mkdir -p "$out"
T=arm64-apple-macos14
BASE="-platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign -no_function_starts -no_data_in_code_info"
clang --target=$T -c "$root/runtime/libsystem/src/libsystem.S" -o "$out/libsystem.o"
ld64.lld -arch arm64 $BASE -dylib -install_name /usr/lib/libSystem.B.dylib \
  -compatibility_version 1.0.0 -current_version 1.0.0 -o "$out/libSystem.B.dylib" "$out/libsystem.o"
clang --target=$T -O2 -fno-stack-protector -fno-builtin -ffreestanding -c "$here/hello.c" -o "$out/hello.o"
ld64.lld -arch arm64 $BASE -no_fixup_chains -pagezero_size 0x4000 -o "$out/hello.arm64" \
  "$out/hello.o" "$out/libSystem.B.dylib"
python3 -I "$root/runtime/start/tools/round_linkedit.py" "$out/libSystem.B.dylib" "$out/hello.arm64"
# Decoys: static programs that exit 99. A launch that picks either one fails the T0 run.
clang --target=arm64e-apple-macos14 -c "$here/decoy_arm64.S" -o "$out/decoy_arm64e.o"
ld64.lld -arch arm64e $BASE -static -e _main -o "$out/decoy.arm64e" "$out/decoy_arm64e.o" 2>/dev/null
clang --target=x86_64-apple-macos14 -c "$here/decoy_x86_64.S" -o "$out/decoy_x86_64.o"
ld64.lld -arch x86_64 $BASE -static -e _main -o "$out/decoy.x86_64" "$out/decoy_x86_64.o" 2>/dev/null
python3 -I "$pkg/tools/fixtures.py" "$here" "$out"
