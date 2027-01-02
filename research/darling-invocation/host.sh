#!/bin/sh
set -eu
cd "$(dirname "$0")"
src=$1/NSMethodSignature.m
tmp=$2
# Compile the actual pinned helpers as C, without an Objective-C runtime.
sed -n '14,18p;27,201p' "$src" > "$tmp/placement.h"
build() {
    cc -std=c11 -Wall -Wextra -Werror -I "$tmp" frame.c -o "$tmp/frame"
}
build
"$tmp/frame"
sed -i 's/unsigned hfaCount = __NSARM64DoubleHFACount(argType);/unsigned hfaCount = 0;/' "$tmp/placement.h"
build
if "$tmp/frame" > "$tmp/mutant.log" 2>&1; then
    echo "accepted wrong HFA classification" >&2
    exit 1
fi
grep -Fx 'Pair-HFA arg 2 ({Pair=dd}) expected 64 got 16' "$tmp/mutant.log"
