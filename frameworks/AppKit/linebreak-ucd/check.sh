#!/bin/sh
# U04-2-1 check. Offline by default; host only. Needs a C11 compiler and
# Python 3.10+.
#   check.sh            import lock, table reproducibility, full conformance,
#                       negative controls, U04-2 pinned core through this table
#   check.sh --online   also re-fetch UCD.zip through import/fetch.py and
#                       require the identical import tree
set -eu
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../.." && pwd)
cd "$here"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
CC=${CC:-cc}
WARN="-std=c11 -Wall -Wextra -Werror -pedantic"
TEST=third_party/ucd/auxiliary/LineBreakTest.txt
TREE=c30b0717855f6e4ef474a3264a71108b7c0e0bf5d54ffd9d8aa74687e3ddda28
fail() { echo "FAIL $*"; exit 1; }

# 1. Import lock: I01 re-verifies digests, licences and the A11 sidecar.
python3 -I "$repo/policy/imports/imports.py" --root "$repo" check \
    frameworks/AppKit/linebreak-ucd/third_party/ucd | tee "$tmp/i01"
grep -q "\"tree_sha256\": \"$TREE\"" "$tmp/i01" || fail "import tree is not $TREE"
if [ "${1:-}" = "--online" ]; then
    mkdir -p "$tmp/repo/policy" && cp -r "$repo/policy/imports" "$repo/policy/provenance" "$tmp/repo/policy/"
    mkdir -p "$tmp/repo/frameworks/AppKit/linebreak-ucd" && cp -r import "$tmp/repo/frameworks/AppKit/linebreak-ucd/"
    python3 -I "$tmp/repo/frameworks/AppKit/linebreak-ucd/import/fetch.py" | tee "$tmp/refetch"
    grep -q "\"tree_sha256\": \"$TREE\"" "$tmp/refetch" || fail "re-import tree differs from $TREE"
    diff -r third_party/ucd "$tmp/repo/frameworks/AppKit/linebreak-ucd/third_party/ucd" \
        || fail "re-import differs from the committed tree"
    echo "online re-import: identical tree $TREE"
fi

# 2. The committed table is exactly what the generator makes from the lock.
python3 -I gen/gen_table.py --out "$tmp/lb_table.c" > /dev/null
cmp lb_table.c "$tmp/lb_table.c" || fail "lb_table.c is not reproducible from third_party/ucd"
echo "table: lb_table.c reproduced byte-for-byte ($(sha256sum lb_table.c | cut -c1-16)...)"

# 3. Every line of LineBreakTest.txt.
lines=$(sed -n 's/^# Lines: \([0-9]*\)$/\1/p' "$TEST")
$CC $WARN -O2 ${CFLAGS:-} -I. lb.c lb_table.c tests/conformance.c -o "$tmp/conf"
"$tmp/conf" "$TEST" > "$tmp/conf.out" || { tail -5 "$tmp/conf.out"; fail "conformance"; }
grep -qx "RESULT PASS $lines/$lines" "$tmp/conf.out" || fail "expected RESULT PASS $lines/$lines"
echo "conformance: LineBreakTest-15.1.0 $lines/$lines lines pass (UTF-32 and UTF-16)"

# 4. Negative controls. A mutant must fail, and fail the named line.
$CC $WARN -O2 ${CFLAGS:-} -DLB_MUTANTS -I. lb.c lb_table.c tests/conformance.c -o "$tmp/confm"
"$tmp/confm" "$TEST" | grep -qx "RESULT PASS $lines/$lines" || fail "mutant build differs when idle"
neg() { # neg <name> <expected FAIL line prefix> <args...>
    name=$1 want=$2
    shift 2
    if "$tmp/confm" "$TEST" "$@" > "$tmp/neg.out"; then fail "negative $name survived"; fi
    grep -q "^$want" "$tmp/neg.out" || { head -3 "$tmp/neg.out"; fail "negative $name: no '$want'"; }
    echo "negative $name: $(tail -1 "$tmp/neg.out"), e.g. $want"
}
neg drop-LB25 "FAIL line 3333: pos 1 expected x got /" --disable LB25
neg drop-LB30a "FAIL line 7577: pos 1 expected x got /" --disable LB30a
neg drop-LB28a "FAIL line 161: pos 1 expected x got /" --disable LB28a
neg misclass-0028-AL "FAIL line 4001: pos 1 expected / got x" --override 0028=AL
neg misclass-1F1E6-AL "FAIL line 377: pos 1 expected / got x" --override 1F1E6=AL
n=0
for r in LB4 LB5 LB6 LB7 LB8 LB8a LB11 LB12 LB12a LB13 LB14 LB15a LB15b LB16 LB17 \
         LB18 LB19 LB20 LB21 LB21a LB21b LB22 LB23 LB23a LB24 LB25 LB26 LB27 LB28 \
         LB28a LB29 LB30 LB30a LB30b; do
    if "$tmp/confm" "$TEST" --disable "$r" > /dev/null; then fail "dropping $r changes nothing"; fi
    n=$((n + 1))
done
echo "negative drop-each-rule: all $n rules LB4-LB30b are load-bearing"
# A tampered input must not generate: the generator checks the lock.
cp -r third_party/ucd "$tmp/ucd"
sed 's/^0028           ; OP /0028           ; AL /' third_party/ucd/LineBreak.txt > "$tmp/ucd/LineBreak.txt"
cmp -s third_party/ucd/LineBreak.txt "$tmp/ucd/LineBreak.txt" && fail "tamper pattern not found"
if python3 -I gen/gen_table.py --ucd "$tmp/ucd" --out "$tmp/bad.c" > "$tmp/gen.out" 2>&1; then
    fail "generator accepted a LineBreak.txt that does not match the lock"
fi
grep -q "^LOCK_MISMATCH: LineBreak.txt" "$tmp/gen.out" || fail "tamper: wrong error"
echo "negative tampered-input: $(cat "$tmp/gen.out")" | cut -c1-100

# 5. U04-2's pinned core wraps its vectors through this table (adapter
# replaces its linebreak.c; nothing in frameworks/AppKit/typesetting changes).
U042=e369a4ec10a88516e39806a7e2f698bb0cec10f3
core=$tmp/u04-2
mkdir -p "$core"
if [ -f ../typesetting/layout.c ]; then
    cp -r ../typesetting/. "$core/"; src="frameworks/AppKit/typesetting (working tree)"
else
    git -C "$repo" cat-file -e "$U042^{commit}" 2>/dev/null ||
        git -C "$repo" fetch -q --depth=1 origin "$U042" 2>/dev/null || true
    if git -C "$repo" cat-file -e "$U042^{commit}" 2>/dev/null; then
        git -C "$repo" archive "$U042" frameworks/AppKit/typesetting | tar -x -C "$core" --strip-components=3
        src="U04-2 pinned $U042"
    else
        echo "BLOCKED u04-2: pinned core $U042 not available (no network, not merged)"; exit 1
    fi
fi
(cd "$core" && $CC $WARN ${CFLAGS:-} -I. -Itests -I"$here" "$here/adapter/ts_linebreak.c" \
    "$here/lb.c" "$here/lb_table.c" text.c layout.c tests/stub_metrics.c tests/run.c -o run)
(cd "$core" && ./run tests) > "$tmp/u042.out" || true
# Known divergence (reported, not papered over): U04-2's vector encodes
# Unicode 15.0 LB15 (QU SP* x OP); 15.1 replaced it with LB15a/LB15b and
# LineBreakTest-15.1.0 line 6202 requires 0022 x 0020 / 0028.
known='FAIL linebreak LB15-qu-sp-op: before scalar 2 expected x got /'
grep '^FAIL' "$tmp/u042.out" | grep -vxF "$known" > "$tmp/u042.bad" || true
if [ -s "$tmp/u042.bad" ]; then cat "$tmp/u042.bad"; fail "U04-2 core through this table"; fi
grep -q '^ok fuzz' "$tmp/u042.out" || fail "U04-2 fuzz did not run"
echo "u04-2 core ($src): $(grep -c '^ok linebreak' "$tmp/u042.out") linebreak and" \
     "$(grep -c '^ok layout' "$tmp/u042.out") layout vectors ok, fuzz ok;" \
     "$(grep -cxF "$known" "$tmp/u042.out") known 15.0-vs-15.1 divergence (LB15-qu-sp-op)"
echo "U04-2-1 linebreak-ucd: PASS"
