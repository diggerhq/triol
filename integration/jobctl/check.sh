#!/bin/sh
set -eu
cd "$(dirname "$0")"
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
start=../../runtime/start
for part in fixtures guest harness; do
    sh "$start/$part/build.sh" "$d"
done
cargo build --offline --locked --manifest-path "$start/Cargo.toml" --target-dir "$d" --bin tstart
clang --target=arm64-apple-macos14 -std=c11 -O1 -Wall -Wextra -Werror -Wno-unused-command-line-argument     -ffreestanding -fno-stack-protector -c probe.c -o "$d/probe.o"
ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign     -no_function_starts -no_data_in_code_info -pagezero_size 0x4000     -o "$d/probe" "$d/probe.o" "$d/libSystem.B.dylib"
python3 -I "$start/tools/round_linkedit.py" "$d/probe"
sha256sum probe.c
(cd "$d" && sha256sum probe kernel.elf dyld libSystem.B.dylib)
python3 -I check.py "$d"
