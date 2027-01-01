#!/bin/sh
# U11-2 host check: builds the AX setter/observer library with its test, runs
# the named checks (under ASan+UBSan when the compiler has them), then builds
# each mutant in tests/vectors.json and requires its named check to fail first.
# No network, no QEMU, no Objective-C runtime.
#   CC       C compiler (default cc)
#   U11_2_OUT  keep build products and logs here (default: temp dir)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${U11_2_OUT:-$(mktemp -d)}
[ -n "${U11_2_OUT:-}" ] || trap 'rm -rf "$out"' EXIT
mkdir -p "$out"
cc=${CC:-cc}
cflags="-std=c99 -Wall -Wextra -Werror -pedantic -D_POSIX_C_SOURCE=200809L -g"
src="$here/axobserver.c $here/tests/observer_test.c"

san=""
if echo 'int main(void){return 0;}' | $cc -x c - -fsanitize=address,undefined -o "$out/probe" 2>/dev/null \
   && "$out/probe"; then
    san="-fsanitize=address,undefined -fno-sanitize-recover=all"
fi

echo "== checks (${san:-no sanitizers})"
# shellcheck disable=SC2086
$cc $cflags $san $src -o "$out/observer_test"
"$out/observer_test" | tee "$out/checks.log"
want=$(python3 -c 'import json,sys; print(len(json.load(open(sys.argv[1]))["checks"]))' "$here/tests/vectors.json")
got=$(grep -c '^ok ' "$out/checks.log")
test "$got" = "$want" || { echo "FAIL: $got of $want checks reported ok"; exit 1; }

echo "== mutants"
python3 -c 'import json,sys
for m in json.load(open(sys.argv[1]))["mutants"]: print(m["define"], m["first_fail"])' "$here/tests/vectors.json" |
while read -r def name; do
    # shellcheck disable=SC2086
    $cc $cflags -D"$def" $src -o "$out/mutant"
    rc=0
    "$out/mutant" >"$out/$def.log" 2>&1 || rc=$?
    first=$(grep -m1 '^FAIL ' "$out/$def.log" || true)
    case "$rc:$first" in
        1:"FAIL $name: "*) echo "mutant $def: caught at: $first" ;;
        *) echo "mutant $def: NOT caught as $name (exit $rc, first: ${first:-none})"; exit 1 ;;
    esac
done
echo "PASS U11-2 host check"
