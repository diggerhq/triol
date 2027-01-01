#!/bin/sh
set -eu
out=$1
start=$2
sh "$start/fixtures/build.sh" "$out"
sh "$start/guest/build.sh" "$out"
clang --target=arm64-apple-macos14 -std=c11 -O1 -Wall -Wextra -Werror \
  -Wno-unused-command-line-argument -ffreestanding -fno-stack-protector \
  -mgeneral-regs-only -ffixed-x18 -c probe.c -o "$out/probe.o"
clang --target=arm64-apple-macos14 -c traps.S -o "$out/traps.o"
ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid \
  -no_adhoc_codesign -no_function_starts -no_data_in_code_info -pagezero_size 0x4000 \
  -o "$out/probe" "$out/probe.o" "$out/traps.o" "$out/libSystem.B.dylib"
python3 -I "$start/tools/round_linkedit.py" "$out/probe"
cargo build --locked --offline --manifest-path "$start/Cargo.toml" --bin tstart
"$CARGO_TARGET_DIR/debug/tstart" --main /bin/probe --out "$out" \
  --image "/bin/probe=$out/probe" --slide /bin/probe=100000000 \
  --image "/usr/lib/libSystem.B.dylib=$out/libSystem.B.dylib" \
  --slide /usr/lib/libSystem.B.dylib=200000000 \
  --interp "/usr/lib/dyld=$out/dyld" --stack-size 10000 --arg /bin/probe
