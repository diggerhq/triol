#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Run once from the fresh compose.sh output.
set -euo pipefail
export PATH=/usr/lib/llvm-19/bin:$PATH
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=clang-19
mkdir -p controls
python3 -I runtime/start/tools/run.py --out controls/c05 | tee controls/c05.log
python3 -I runtime/libsystem_kernel/tools/run.py --out controls/l04 | tee controls/l04.log
# Isolate dependency lookup if a main is rejected before its first load.
printf '%s\n' 'int main(void) { return 0; }' | clang --target=arm64-apple-macos14 -x c -c - -o controls/probe.o
ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -no_uuid -no_adhoc_codesign \
    -no_function_starts -no_data_in_code_info -pagezero_size 0x4000 \
    -o controls/probe controls/probe.o -needed_library controls/c05/build/libSystem.B.dylib
python3 -I runtime/start/tools/round_linkedit.py controls/probe
