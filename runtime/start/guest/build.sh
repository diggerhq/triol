#!/bin/sh
# Build the guest interpreter image: OUT/dyld (MH_DYLIB, install name /usr/lib/dyld).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$1
T=arm64-apple-macos14
CF="--target=$T -O1 -ffreestanding -fno-builtin -nostdlib -mgeneral-regs-only -ffixed-x18 -fno-stack-protector -fno-unwind-tables -fno-asynchronous-unwind-tables"
clang --target=$T -c "$here/start.S" -o "$out/start_s.o"
images="dyld dyld-lookup"
if [ "${C05_CPU_INIT:-0}" = 1 ]; then images="$images dyld-lookup-cpu"; fi
for image in $images; do
  flags=""
  if [ "$image" = dyld-lookup ]; then flags=-DC05_LOOKUP; fi
  if [ "$image" = dyld-lookup-cpu ]; then flags="-DC05_LOOKUP -DC05_CPU_INIT"; fi
  clang $CF $flags -c "$here/start.c" -o "$out/$image.o"
  ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -dylib -install_name /usr/lib/dyld \
    -compatibility_version 1.0.0 -current_version 1.0.0 -no_uuid -no_adhoc_codesign \
    -no_function_starts -no_data_in_code_info -no_fixup_chains -exported_symbol __tirol_start \
    -o "$out/$image" "$out/start_s.o" "$out/$image.o"
  python3 -I "$here/../tools/round_linkedit.py" "$out/$image"
done
