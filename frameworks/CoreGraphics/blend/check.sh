#!/usr/bin/env bash
# Q01-2 gate: build, exhaustive grid against the double oracle, frozen
# vectors, negative controls (mutants), SIMD == scalar, layers, pixman
# (host-only, when installed), freestanding compiles. Optional: --bench
# rewrites evidence/bench.json. Temporary products go to build/.
set -euo pipefail
cd "$(dirname "$0")"
B=build
mkdir -p "$B" evidence
CC=${CC:-cc}
CFLAGS="-O2 -std=c11 -Wall -Wextra -Werror -Iinclude -Itests"
LIB=src/cgblend.c
step() { printf '\n== %s\n' "$*"; }

step build
$CC $CFLAGS $LIB tests/ref.c tests/grid.c -lm -o $B/grid
$CC $CFLAGS $LIB tests/vectors.c -o $B/vectors
$CC $CFLAGS $LIB tests/ref.c tests/vecgen.c -lm -o $B/vecgen
$CC $CFLAGS $LIB tests/simd.c -o $B/simd
$CC $CFLAGS $LIB tests/ref.c tests/layer.c -lm -o $B/layer
$CC $CFLAGS -DCGB_NO_SIMD -c $LIB -o $B/nosimd.o

step "grid: 28 modes, exhaustive s/d per alpha pair, against the double oracle"
$B/grid evidence/grid.json | tee $B/grid.log

step "vectors: oracle regenerates the frozen file; library passes it"
$B/vecgen > $B/modes.jsonl
cmp $B/modes.jsonl vectors/modes.jsonl
sha256sum vectors/modes.jsonl
$B/vectors vectors/modes.jsonl | tail -1

step "negative controls: each mutant must fail exactly its named modes"
SEP="Multiply Screen Overlay Darken Lighten ColorDodge ColorBurn SoftLight HardLight Difference Exclusion Hue Saturation Color Luminosity"
declare -A WANT=([1]="Overlay HardLight" [2]="$SEP" [3]="PlusDarker")
declare -A WHAT=([1]="Overlay and HardLight operands swapped" [2]="blend applied to premultiplied values as if unpremultiplied" [3]="PlusDarker implemented as PlusLighter")
neg='{\n "v": 0,\n "mutants": ['
for k in 1 2 3; do
    $CC $CFLAGS -DCGB_MUTANT=$k $LIB tests/vectors.c -o $B/vectors_m$k
    $CC $CFLAGS -DCGB_MUTANT=$k $LIB tests/ref.c tests/grid.c -lm -o $B/grid_m$k
    set +e
    vout=$($B/vectors_m$k vectors/modes.jsonl | tail -1); vrc=$?
    gout=$($B/grid_m$k | grep ' FAIL ' | awk '{print $1}' | xargs); grc=$?
    set -e
    vfail=${vout#*failed: }
    echo "mutant $k (${WHAT[$k]}): vectors fail [$vfail], grid fails [$gout]"
    if [[ "$vfail" != "${WANT[$k]}" || "$gout" != "${WANT[$k]}" ]]; then
        echo "FAIL: mutant $k expected to fail exactly [${WANT[$k]}]"; exit 1
    fi
    [[ $k -gt 1 ]] && neg+=','
    neg+="\n  {\"mutant\": $k, \"bug\": \"${WHAT[$k]}\", \"vectors_failed\": \"$vfail\", \"grid_failed\": \"$gout\", \"expected\": \"${WANT[$k]}\", \"caught\": true}"
done
printf "$neg\n ]\n}\n" > evidence/negative.json

step "SIMD path == scalar path"
$B/simd

step "transparency layers"
$B/layer

step "sanitizers (ASan + UBSan) on vectors, layers, SIMD"
if $CC $CFLAGS -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all $LIB tests/ref.c tests/layer.c -lm -o $B/layer_san 2>/dev/null; then
    $CC $CFLAGS -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all $LIB tests/vectors.c -o $B/vectors_san
    $CC $CFLAGS -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all $LIB tests/simd.c -o $B/simd_san
    $B/vectors_san vectors/modes.jsonl | tail -1 && $B/layer_san | tail -1 && $B/simd_san
else
    echo "UNSUPPORTED: compiler has no sanitizer runtime"
fi

step "pixman (host-only comparison tool)"
if pkg-config --exists pixman-1 2>/dev/null; then
    $CC $CFLAGS $(pkg-config --cflags pixman-1) $LIB tests/pixman_cmp.c $(pkg-config --libs pixman-1) \
        -Wl,-rpath,"$(pkg-config --variable=libdir pixman-1)" -o $B/pixman_cmp
    $B/pixman_cmp evidence/pixman.json | tail -1
elif [[ "${CGB_REQUIRE_PIXMAN:-0}" == 1 ]]; then
    echo "FAIL: pixman-1 not found and CGB_REQUIRE_PIXMAN=1"; exit 1
else
    echo "UNSUPPORTED: pixman-1 not installed (evidence/pixman.json kept from the last run)"
fi

step "freestanding compiles (AArch64 NEON, AArch64 scalar)"
if command -v clang >/dev/null; then
    for t in aarch64-unknown-none; do
        clang --target=$t -O2 -std=c11 -ffreestanding -Wno-unused-command-line-argument -Wall -Wextra -Werror -Iinclude -c $LIB -o $B/a64_neon.o
        clang --target=$t -O2 -std=c11 -ffreestanding -Wno-unused-command-line-argument -Wall -Wextra -Werror -Iinclude -DCGB_NO_SIMD -c $LIB -o $B/a64_scalar.o
    done
    echo "aarch64 freestanding: neon and scalar objects built"
    nm $B/a64_neon.o | grep -q ' U ' && { echo "FAIL: undefined symbols in freestanding object"; nm $B/a64_neon.o | grep ' U '; exit 1; }
    echo "no undefined symbols"
else
    echo "UNSUPPORTED: clang not installed"
fi

if [[ "${1:-}" == --bench ]]; then
    step "bench 512x512"
    $CC $CFLAGS $LIB tests/ref.c tests/bench.c -lm -o $B/bench
    $B/bench evidence/bench.json
fi

step "PASS"
