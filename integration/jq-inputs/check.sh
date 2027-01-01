#!/bin/sh
set -eu
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export TIROL_C06_FIXTURES="$work/images" CARGO_TARGET_DIR="$work/target"
sh ../dynamic/fixtures/build.sh "$work/images"
clang --target=arm64-apple-macos14 -O1 -ffreestanding -fstack-protector-all \
    -Wall -Wextra -Werror -Wno-unused-command-line-argument -c probe.c -o "$work/probe.o"
ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign \
    -no_function_starts -no_data_in_code_info -fixup_chains -pagezero_size 0x4000 \
    -o "$work/images/c06prog" "$work/probe.o" "$work/images/libSystem.B.dylib" "$work/images/libc06.dylib"
python3 -I ../../runtime/start/tools/round_linkedit.py "$work/images/c06prog"
python3 -I tests/guest.py "$work"
