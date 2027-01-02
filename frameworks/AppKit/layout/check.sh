#!/bin/sh
# U07 Auto Layout check: solver unit tests, frozen constraint sets, expected
# traps and two mutants that the frozen sets must catch. Needs clang, libobjc4.
set -eu
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
CFLAGS="-Wall -Wextra -Werror -O1"

clang $CFLAGS -std=c11 -I. solver.c tests/solver_test.c -lm -o "$out/solver_test"
"$out/solver_test"

build() { # name [defines...]
    name=$1; shift
    clang $CFLAGS "$@" -Itests -I. solver.c Layout.m tests/root.m tests/layout.m \
        -l:libobjc.so.4 -lm -o "$out/$name"
}

build layout
"$out/layout" >"$out/stdout" 2>"$out/stderr"
diff -u tests/expected.txt "$out/stdout"
diff -u tests/expected-log.txt "$out/stderr"
echo "layout: $(wc -l <tests/expected.txt) frozen results match"

for t in baseline mixed_axes leading_left proportional; do
    rc=0
    "$out/layout" "$t" 2>"$out/trap" >/dev/null || rc=$?
    test "$rc" = 77 || { echo "trap $t: exit $rc, want 77"; exit 1; }
    grep -Eq '^T0 UNSUPPORTED 0 [0-9a-z_]{1,32}$' "$out/trap"
    echo "trap $t: $(cat "$out/trap")"
done

# Negative controls: each mutant must be caught by the frozen sets.
for m in U07_MUTATE_FLAT_PRIORITY U07_MUTATE_REVERSE_USER; do
    build "$m" "-D$m"
    "$out/$m" >"$out/m.out" 2>"$out/m.err" || true
    if cmp -s tests/expected.txt "$out/m.out" && cmp -s tests/expected-log.txt "$out/m.err"; then
        echo "mutant $m was not caught"
        exit 1
    fi
    echo "mutant $m: caught"
done
echo "U07 check: pass"
