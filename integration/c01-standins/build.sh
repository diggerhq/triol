#!/bin/sh
# Usage: build.sh OUTPUT_DIRECTORY PATH_TO_C04_PROVIDER
set -eu
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1"
lib="$1/libtirol_c01_standin.dylib"
clang --target=arm64-apple-macos14 -O2 -ffreestanding -fno-stack-protector \
    -Wall -Wextra -Werror -Wno-unused-command-line-argument -c "$here/standin.c" -o "$1/standin.o"
ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign \
    -no_function_starts -no_data_in_code_info -fixup_chains -dylib \
    -compatibility_version 1.0.0 -current_version 1.0.0 \
    -install_name @rpath/libtirol_c01_standin.dylib -o "$lib" "$1/standin.o" "$2"
python3 -I "$here/../../runtime/start/tools/round_linkedit.py" "$lib"
