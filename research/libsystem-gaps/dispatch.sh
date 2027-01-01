#!/usr/bin/env bash
# Reproduce #437 diagnostic links only. Never run the dynamic-lookup images.
set -euo pipefail
d=integration/dispatch-guest
tests=third_party/libdispatch/tests
if [[ ! -d $tests ]]; then
    python3 -I policy/imports/imports.py --root "$PWD" import "$d/import.json" --dest third_party/libdispatch
fi
python3 -I policy/imports/imports.py --root "$PWD" check third_party/libdispatch |
    grep 3e0d12b2ef7f061dfebde770dcfa71e92fe07492c3596093d05a9f76ff62e6d2
mkdir control
sh runtime/start/fixtures/build.sh "$PWD/control"
for h in stdio.h unistd.h stdlib.h assert.h libkern/OSAtomic.h Block.h errno.h \
    mach/error.h CoreFoundation/CoreFoundation.h string.h sys/types.h fcntl.h dispatch/private.h mach/mach.h; do
    mkdir -p "include/$(dirname "$h")"
    touch "include/$h"
done
for test in dispatch_{after,timer,read,deadname}; do
    clang --target=arm64-apple-macos14 -ffreestanding -nostdinc -isystem "$(clang -print-resource-dir)/include" \
        -fblocks -I runtime/dispatch/include -I "$tests" -I include -include "$d/probe.h" -c "$tests/$test.c" -o test.o
    ld64.lld -arch arm64 -platform_version macos 14.0 14.0 -pagezero_size 0x4000 -o "images/$test" \
        test.o control/libSystem.B.dylib libdispatch.dylib libpthread/libsystem_pthread.dylib -undefined dynamic_lookup
done
