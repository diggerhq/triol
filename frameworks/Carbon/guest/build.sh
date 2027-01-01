#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=${1:?provide an output directory}
mkdir -p "$out"
python3 -I "$here/layout.py" >"$out/layout.inc"
clang --target=arm64-apple-macos13 -ffreestanding -fno-stack-protector -O2 -Wall -Wextra -Werror \
    -I"$out" -c "$here/carbon.c" -o "$out/carbon.o"
ld64.lld -arch arm64 -platform_version macos 13 13 -no_uuid -no_function_starts \
    -no_data_in_code_info -no_fixup_chains -adhoc_codesign -dylib \
    -install_name /System/Library/Frameworks/Carbon.framework/Versions/A/Carbon \
    -compatibility_version 1.0 -current_version 1.0 -o "$out/Carbon" \
    "$out/carbon.o" "$here/CoreFoundation.tbd"
