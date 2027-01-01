#!/bin/sh
# U07-3 layout solver check: unit tests (U07's verbatim plus the additions),
# frozen systems with live resize, RTL and pixel rounding, U07 frozen results
# in both priority modes, two mutants the vectors must catch, and (when clang,
# libobjc4 and worker/U07 c1519f9 are available) U07's own check with this
# solver dropped in. Needs a C99 compiler (CC, default cc) and sh/awk/diff.
set -eu
cd "$(dirname "$0")"
CC=${CC:-cc}
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
CFLAGS="-std=c99 -Wall -Wextra -Werror -O1 -I."

$CC $CFLAGS solver.c tests/u07_solver_test.c -lm -o "$out/u07_test"
"$out/u07_test"
$CC $CFLAGS solver.c tests/solver_test.c -lm -o "$out/solver_test"
"$out/solver_test"

$CC $CFLAGS solver.c tests/sets.c -lm -o "$out/sets"
"$out/sets" >"$out/sets.out"
diff -u tests/expected.txt "$out/sets.out"
echo "sets: $(wc -l <tests/expected.txt) frozen lines match"

# U07's frozen results, reproduced from the C re-expression in both modes.
for mode in weighted lex; do
    awk -v m="$mode" '$2 == m && $3 == "ltr" && ($1 == "FRAME" || $1 == "SIZE" || $1 == "BROKEN") {
        if ($1 == "BROKEN") { print "BROKEN " $4 " width100=0 width120=1"; next }
        what = $5
        if ($4 == "stack_fitting") what = "fittingSize"
        if ($4 == "window") what = ($5 == "root" ? "proposed_100x100" : "proposed_1000x1000")
        printf "%s %s %s", $1, $4, what
        for (i = 6; i <= NF; i++) printf " %s", $i
        printf "\n"
    }' "$out/sets.out" >"$out/u07-$mode.txt"
    diff -u tests/u07-expected.txt "$out/u07-$mode.txt"
    echo "u07 frozen sets ($mode): $(wc -l <tests/u07-expected.txt) results match"
done

# Negative controls: each mutant must fail its named vector.
mutant() { # define, expected stderr line
    $CC $CFLAGS -D"$1" solver.c tests/sets.c -lm -o "$out/$1"
    if "$out/$1" >"$out/m.out" 2>"$out/m.err"; then
        echo "mutant $1 was not caught"; exit 1
    fi
    grep -Fqx "$2" "$out/m.err" || { echo "mutant $1 failed, but not at: $2"; cat "$out/m.err"; exit 1; }
    echo "mutant $1: caught at: $2"
}
mutant TL_MUTATE_SKIP_DUAL "FAIL resize weighted ltr window: incremental != full re-solve at step 8"
mutant TL_MUTATE_RTL_LEADING_LEFT "FAIL rtl weighted pin A: ltr x=20 w=100, rtl x=20 (want 280)"

# Drop-in: U07's own check with solver.{h,c} replaced (optional here).
u07=c1519f92cdba817e3f57b85d2af1e02aa5d55a3e
if ! git cat-file -e "$u07^{commit}" 2>/dev/null; then
    git fetch -q --depth=1 origin "$u07" 2>/dev/null || true
fi
if ! command -v clang >/dev/null 2>&1 || ! ldconfig -p 2>/dev/null | grep -q 'libobjc\.so\.4'; then
    echo "u07 drop-in: skipped (needs clang and libobjc4)"
elif ! git cat-file -e "$u07^{commit}" 2>/dev/null; then
    echo "u07 drop-in: skipped (worker/U07 $u07 not reachable)"
else
    git -C "$(git rev-parse --show-toplevel)" archive "$u07" frameworks/AppKit/layout | tar -x -C "$out"
    cp solver.c solver.h "$out/frameworks/AppKit/layout/"
    "$out/frameworks/AppKit/layout/check.sh" >"$out/u07.log" 2>&1 || { cat "$out/u07.log"; exit 1; }
    echo "u07 drop-in: $(tail -1 "$out/u07.log") (worker/U07 ${u07%"${u07#???????}"} with this solver)"
fi
echo "U07-3 check: pass"
