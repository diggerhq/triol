#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:?provide a build directory}
mkdir -p "$out"
for unit in trust key probe; do
    clang --target=arm64-apple-macos13 -O2 -fno-omit-frame-pointer -mno-omit-leaf-frame-pointer -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -Wno-unused-command-line-argument -c "$here/$unit.c" -o "$out/$unit.o"
done
cf=${2:-$here/CoreFoundation.tbd}
set -- "$out/trust.o" "$out/key.o"
if [ "${C05_LAUNCHER:-0}" = 1 ]; then
    clang --target=arm64-apple-macos13 -O2 -ffreestanding -fno-stack-protector \
        -Wall -Wextra -Werror -Wno-unused-command-line-argument \
        -c "$here/../../../runtime/start/tools/launcher/core_dock.c" -o "$out/core_dock.o"
    set -- "$@" "$out/core_dock.o"
fi
ld64.lld -arch arm64 -platform_version macos 13 13 -no_uuid -adhoc_codesign \
    -no_function_starts -no_data_in_code_info -no_fixup_chains -dylib \
    -install_name /System/Library/Frameworks/ApplicationServices.framework/Versions/A/ApplicationServices \
    -compatibility_version 1.0 -current_version 1.0 -o "$out/ApplicationServices" \
    "$@" "$cf"
