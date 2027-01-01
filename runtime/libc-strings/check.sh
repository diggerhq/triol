#!/bin/sh
# L05-4: build the runner with clang against glibc (+libbsd) and musl, run
# every vector, grade each configuration and run the negative controls.
# Needs clang, python3, libbsd0 and musl-dev (Debian: clang libbsd-dev musl-dev).
# Usage: runtime/libc-strings/check.sh [OUT_DIR]
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=${1:-${TMPDIR:-/tmp}/l05-4}
mkdir -p "$OUT"
CC=${CC:-clang}
CFLAGS="-std=c11 -O2 -Wall -Wextra -Werror -I$HERE/src"
VEC="$HERE/vectors/conversions.tsv $HERE/vectors/strings.tsv $HERE/vectors/ctype.tsv $HERE/vectors/sort.tsv"
SRC="$HERE/src/runner.c $HERE/src/prov_libc.c"
status=0

python3 -I "$HERE/tools/gen_vectors.py" --check
# Runner exit is 1 whenever any row fails, including listed divergences;
# report.py decides whether a configuration met its expectation.
$CC --version | head -1

glibc() { # NAME SHIM
    $CC $CFLAGS -DPROV_LIBC='"glibc"' -DWITH_LIBBSD -o "$OUT/$1" $SRC "$HERE/src/prov_bsd.c" "$2" -ldl -lm
}

MUSL_ARCH=$(uname -m)-linux-musl
MUSL_LIB=/usr/lib/$MUSL_ARCH
MUSL_INC=/usr/include/$MUSL_ARCH
musl() { # NAME SHIM
    $CC $CFLAGS -DPROV_LIBC='"musl"' -DPROV_LIBC_STRLCPY -static -nostdinc -nostdlib \
        -isystem "$MUSL_INC" -isystem "$($CC -print-resource-dir)/include" \
        -o "$OUT/$1" "$MUSL_LIB/crt1.o" "$MUSL_LIB/crti.o" $SRC "$2" \
        -L"$MUSL_LIB" -lc "$($CC -print-libgcc-file-name)" "$MUSL_LIB/crtn.o"
}

run() { # BINARY BACKEND EXPECTED_EXIT GRADE_ARGS...
    bin=$1 backend=$2 want=$3
    shift 3
    echo "== $backend"
    set +e
    "$OUT/$bin" --backend "$backend" --report "$OUT/$bin.json" $VEC > "$OUT/$bin.log"
    rc=$?
    set -e
    grep -v '^PASS' "$OUT/$bin.log" || true
    if [ "$rc" != "$want" ]; then echo "FAIL $backend: runner exit $rc, expected $want"; status=1; fi
    python3 -I "$HERE/tools/report.py" "$OUT/$bin.json" "$@" || status=1
}

glibc runner-glibc "$HERE/src/shim_none.c"
DIV="--divergences $HERE/vectors/divergences.tsv"
run runner-glibc glibc+libbsd 1 --require-tags iso,posix --require-libbsd $DIV --host glibc+libbsd

if [ -f "$MUSL_LIB/libc.a" ]; then
    musl runner-musl "$HERE/src/shim_none.c"
    run runner-musl musl 1 --require-tags iso,posix $DIV --host musl
else
    echo "FAIL musl: $MUSL_LIB/libc.a missing (install musl-dev)"; status=1
fi

# Positive control for Darwin argument order (test adapter over glibc).
glibc runner-adapter "$HERE/tests/adapter_qsort_r_thunk_first.c"
run runner-adapter glibc+libbsd+thunk-first-adapter 1 --require-tags iso,posix \
    --require-ids qsort_r.thunk_first_asc,qsort_r.thunk_first_desc $DIV --host glibc+libbsd

# Negative controls: each must fail exactly its named rows.
glibc runner-neg-qsort "$HERE/tests/shim_qsort_r_thunk_last.c"
run runner-neg-qsort "negative:qsort_r-thunk-last" 1 $DIV --host glibc+libbsd \
    --expect-fail qsort_r.thunk_first_asc,qsort_r.thunk_first_desc
glibc runner-neg-strtod "$HERE/tests/shim_strtod_flush.c"
run runner-neg-strtod "negative:strtod-flush-denormal" 1 $DIV --host glibc+libbsd \
    --expect-fail strtod.erange.denormal_nearest,strtod.erange.denormal_mid,strtod.erange.above_half_min,strtod.denormal.hex_min,strtod.denormal.hex_tie_even

if [ "$status" = 0 ]; then echo "L05-4 check: OK"; else echo "L05-4 check: FAILED"; fi
exit $status
