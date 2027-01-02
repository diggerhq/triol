#!/bin/sh
set -eu
cd "$(dirname "$0")"
sha256sum -c pin.sha256
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
python3 tables.py > "$tmp/tables.h"
for arch in ${1:-x86_64 aarch64}; do
    case $arch in
        x86_64) cc=gcc; run=; echo "x86_64 portable vectors" ;;
        aarch64) cc=aarch64-linux-gnu-gcc; run="qemu-aarch64 -L /usr/aarch64-linux-gnu"; echo "aarch64 NEON QEMU user (non-native)" ;;
        *) exit 2 ;;
    esac
    cc="$cc -std=c11 -O3 -Wall -Wextra -Werror -I../blend/include -I$tmp"
    $cc -DCGB_NO_SIMD -Dcgb_pixel=oracle_pixel -Dcgb_span=oracle_span \
        -Dcgb_layer_begin=oracle_begin -Dcgb_layer_end=oracle_end \
        -Dcgb_mode_name=oracle_name -Dcgb_simd=oracle_simd \
        -c ../blend/src/cgblend.c -o "$tmp/oracle.o"
    $cc -c fast.c -o "$tmp/fast.o"
    ar rcs "$tmp/libblend-simd.a" "$tmp/fast.o"
    $cc grid.c "$tmp/oracle.o" "$tmp/libblend-simd.a" -o "$tmp/grid"
    $run "$tmp/grid"
    $cc edges.c "$tmp/oracle.o" "$tmp/libblend-simd.a" -o "$tmp/edges"
    $run "$tmp/edges"
    controls=BAD_RECIP
    if [ "$arch" = aarch64 ]; then controls="$controls BAD_COVERAGE"; fi
    for bug in $controls; do
        $cc -D"$bug" grid.c fast.c "$tmp/oracle.o" -o "$tmp/mutant"
        status=0
        $run "$tmp/mutant" > "$tmp/negative" || status=$?
        cat "$tmp/negative"
        test "$status" = 1
        case $bug in
            BAD_RECIP) head -1 negative.txt | cmp - "$tmp/negative" ;;
            BAD_COVERAGE) tail -1 negative.txt | cmp - "$tmp/negative" ;;
        esac
    done
    $cc bench.c "$tmp/oracle.o" "$tmp/libblend-simd.a" -o "$tmp/bench"
    $run "$tmp/bench"
done
