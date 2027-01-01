#!/bin/sh
# U10-4 host check: symbol table, NSImageSymbolConfiguration combining and
# weight mapping, rendered metrics and frozen hashes, plus two negative
# controls. Needs clang and python3. TIROL_U10_4_CORPUS=1 also rescans the
# pinned E01 corpus (network or TIROL_V2_CACHE, 7zip, bzip2) and fails on DRIFT.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cc=${CC:-clang}
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
flags="-std=c11 -O2 -Wall -Wextra -Werror -ffp-contract=off -I$here"
src="$here/trsym.c $here/tests/check.c"
args="$here/names.tsv $here/vectors.tsv $here/hashes.tsv"

python3 "$here/tools/glyphs.py" --check
python3 "$here/tools/names.py" lint

echo "== positive"
$cc $flags $src -lm -o "$out/check"
"$out/check" $args

# Negative 1: a combiner where the base configuration overrides the applied one.
echo "== negative: base configuration wins"
$cc $flags -DTRSYM_FAULT_BASE_WINS $src -lm -o "$out/check_base"
if "$out/check_base" $args >"$out/base.log"; then
    echo "NEGATIVE_PASSED: base-wins combiner was accepted"; exit 1
fi
grep -q '^VECTOR_FAIL apply_overrides_point_size' "$out/base.log" || {
    cat "$out/base.log"; echo "NEGATIVE_WRONG: expected VECTOR_FAIL apply_overrides_point_size"; exit 1; }
grep '^VECTOR_FAIL' "$out/base.log"

# Negative 2: a weight table where bold renders thinner than regular.
echo "== negative: bold thinner than regular"
$cc $flags -DTRSYM_FAULT_BOLD_THIN $src -lm -o "$out/check_bold"
if "$out/check_bold" $args >"$out/bold.log"; then
    echo "NEGATIVE_PASSED: thin bold was accepted"; exit 1
fi
grep -q '^STROKE_ORDER gearshape 18pt medium: light' "$out/bold.log" || {
    head -20 "$out/bold.log"; echo "NEGATIVE_WRONG: expected STROKE_ORDER gearshape"; exit 1; }
grep -c '^STROKE_ORDER' "$out/bold.log" | sed 's/^/STROKE_ORDER lines: /'
grep '^STROKE_ORDER gearshape 18pt medium: light' "$out/bold.log"

if [ "${TIROL_U10_4_CORPUS:-0}" = 1 ]; then
    echo "== corpus drift"
    python3 "$here/tools/names.py" check
fi
echo "U10-4 symbols: PASS"
