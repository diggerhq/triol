#!/usr/bin/env bash
# Tirol L16-1 gates. Run after tools/build.sh (same $WORK).
#   ./check.sh            all gates, including two clean rebuilds (about 25 min)
#   REBUILD=0 ./check.sh  skip the rebuilds; grade the existing $WORK/out
# Every gate prints PASS/FAIL; the exit status is the number of failures.
set -euo pipefail
export LC_ALL=C
here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
WORK=${WORK:-$here/work}
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
fails=0
pass() { echo "PASS $*"; }
fail() { echo "FAIL $*"; fails=$((fails + 1)); }
LD64=$(command -v ld64.lld)
NM=llvm-nm
SWIFT=$WORK/l15/swift
out=$WORK/out/libswift_Concurrency.dylib
L16=$WORK/refs/L16/runtime/swift-overlays
R02J=$WORK/refs/R02/runtime/dispatch/vectors/interfaces.json
dest_base=${WORK#"$repo"/}

# 1. Reproducibility: two clean builds, same sha256.
if [ "${REBUILD:-1}" = 1 ]; then
  shas=()
  for i in 1 2; do
    CLEAN=1 WORK=$WORK "$here/tools/build.sh" > "$T/build$i.log" 2>&1 || { tail -20 "$T/build$i.log"; fail "clean build $i"; exit 1; }
    shas+=("$(sha256sum "$out" | cut -d' ' -f1)")
  done
  [ "${shas[0]}" = "${shas[1]}" ] && pass "repro: two clean builds sha256 ${shas[0]}" \
    || fail "repro: ${shas[0]} != ${shas[1]}"
fi
[ -f "$out" ] || { fail "no $out (run tools/build.sh)"; exit "$fails"; }
echo "artifact sha256 $(sha256sum "$out" | cut -d' ' -f1)"

# 2. Exports == recorded public list (upstream test/abi baseline + Added - Removed
#    at the pinned tag), and the required names are all there.
base=$SWIFT/test/abi/Inputs/macOS/arm64/concurrency/baseline
abi=$SWIFT/test/abi/macOS/arm64/concurrency.swift
grep -v '^\s*$' "$base" | sort -u > "$T/base"
sed -n 's/^Added: //p' "$abi" | sort -u > "$T/added"
sed -n 's/^Removed: //p' "$abi" | sort -u > "$T/removed"
sort -u "$T/base" "$T/added" | comm -23 - "$T/removed" > "$T/want"
$NM -g -U -j "$out" | sort -u > "$T/have"
missing=$(comm -23 "$T/want" "$T/have"); extra=$(comm -13 "$T/want" "$T/have")
if [ -z "$missing" ] && [ -z "$extra" ]; then
  pass "exports: $(wc -l < "$T/have") == recorded list ($(wc -l < "$T/base") baseline + $(wc -l < "$T/added") added - $(wc -l < "$T/removed") removed)"
else
  fail "exports: missing [$(echo $missing | head -c 400)] extra [$(echo $extra | head -c 400)]"
fi
req_missing=$(grep -v '^\s*\(#\|$\)' "$here/tests/required-exports.txt" | sort -u | comm -23 - "$T/have")
[ -z "$req_missing" ] && pass "required exports: all $(grep -vc '^\s*\(#\|$\)' "$here/tests/required-exports.txt") present" \
  || fail "required exports missing: $req_missing"

# 3. Load commands: install name, dispatch executor linked, Core from /usr/lib/swift.
llvm-otool -L "$out" | tail -n +2 | awk '{print $1}' > "$T/deps"
want_deps='/usr/lib/swift/libswift_Concurrency.dylib
/usr/lib/libobjc.A.dylib
/usr/lib/system/libdispatch.dylib
/usr/lib/swift/libswiftCore.dylib
/usr/lib/libc++.1.dylib
/usr/lib/libSystem.B.dylib'
[ "$(sort "$T/deps")" = "$(echo "$want_deps" | sort)" ] && pass "load commands: $(tr '\n' ' ' < "$T/deps")" \
  || fail "load commands: $(tr '\n' ' ' < "$T/deps")"

llvm-nm -uj "$out" > "$T/imports"
grep -Fxq _dispatch_async_f "$T/imports" || fail "missing dispatch fallback"
if grep -Fxq _dispatch_async_swift_job "$T/imports"; then fail "requires unavailable Swift job SPI"; fi

# 4. Committed link stubs regenerate from the Concurrency objects and the pins,
#    and the R02 dispatch gap is exactly tests/stubs/dispatch-gap.txt.
objs=$(tr ' ' '\n' < "$WORK/logs/link.cmd" | grep '\.o$')
if (cd "$WORK/build-conc" && python3 -I "$here/tools/tbd.py" system "$T/stubs" $NM "$WORK/tbd/libswiftCore.tbd" \
      "$R02J" "$here/tests/stubs/dispatch-gap.txt" "$WORK/refs/L15/runtime/swift/tests/stubs/tbd" $objs) > "$T/stubs.log" 2>&1 \
   && diff -r "$T/stubs" "$here/tests/stubs/tbd" > "$T/stubs.diff"; then
  pass "stubs regenerate identically; dispatch gap = $(grep -vc '^\s*\(#\|$\)' "$here/tests/stubs/dispatch-gap.txt") names"
else
  cat "$T/stubs.log" "$T/stubs.diff" 2>/dev/null | head -20; fail "stubs"
fi

# 5. L16's pinned minimal link (its executor.c, its commands) against this
#    dylib's TBD and R02's libdispatch exports.
python3 -I "$here/tools/tbd.py" dylib $NM "$out" "$T/conc.tbd"
python3 -I "$here/tools/tbd.py" list /usr/lib/system/libdispatch.dylib "$R02J" "$T/dispatch.tbd"
(cd "$L16" && clang -target arm64-apple-macos13 -ffreestanding -O2 -Itests/include -c executor.c -o "$T/l16.o")
l16link() { "$LD64" -arch arm64 -platform_version macos 13 13 -dylib "$T/l16.o" "$1" "$T/dispatch.tbd" -o "$T/l16.dylib" > "$T/l16.log" 2>&1; }
conc_names=$($NM -u -j "$T/l16.o" | grep '^_swift' | tr '\n' ' ')
# R02 must still lack the fast path recorded in dispatch-gap.txt.
clang -target arm64-apple-macos27 -ffreestanding -I"$WORK/refs/R02/runtime/dispatch/include" \
    -c "$here/tests/job.c" -o "$T/job.o"
if "$LD64" -arch arm64 -platform_version macos 27 27 -dylib "$T/job.o" "$T/dispatch.tbd" \
    -o "$T/job.dylib" > "$T/job.log" 2>&1; then
  fail "dispatch fast path now links; revisit dispatch-gap.txt"
elif grep -q 'undefined symbol: _dispatch_async_swift_job$' "$T/job.log"; then
  pass "reproduced R02 gap: _dispatch_async_swift_job"
else cat "$T/job.log"; fail "unexpected dispatch probe failure"; fi
if l16link "$T/conc.tbd"; then pass "L16 minimal link resolves its Concurrency names: $conc_names"
else cat "$T/l16.log"; fail "L16 minimal link"; fi
for n in $conc_names; do
  python3 -I "$here/tools/tbd.py" drop "$T/conc.tbd" "$n" "$T/drop.tbd"
  if l16link "$T/drop.tbd"; then fail "negative: L16 link still succeeds without $n"
  elif grep -q "undefined symbol: $n\$" "$T/l16.log"; then pass "negative: without $n the L16 link fails: $(grep -m1 'undefined symbol' "$T/l16.log")"
  else cat "$T/l16.log"; fail "negative: link failed without naming $n"; fi
done

# 6. Import through I01: passes with the runtime exception recorded (policy
#    stub), rejected when the spec drops it, and (documenting the open gap)
#    rejected by the unstubbed A11 allowlist.
spec=$here/import/swift-concurrency.json
python3 -I - "$spec" "$T/noexc.json" <<'EOF'
import json, sys
s = json.load(open(sys.argv[1])); s["overrides"] = []
json.dump(s, open(sys.argv[2], "w"), indent=1)
EOF
imp() { python3 -I "$here/tools/import.py" "$1" "$SWIFT" "$dest_base/$2" "${@:3}" > "$T/imp.log" 2>&1; }
if imp "$spec" import-chk --policy-stub; then pass "import: $(tail -1 "$T/imp.log")"
else tail -5 "$T/imp.log"; fail "import with runtime exception"; fi
if imp "$T/noexc.json" import-neg --policy-stub; then fail "negative: spec without the runtime exception was accepted"
elif grep -q MISSING_RUNTIME_EXCEPTION "$T/imp.log"; then pass "negative: spec without the runtime exception rejected: $(grep -m1 MISSING_RUNTIME_EXCEPTION "$T/imp.log")"
else cat "$T/imp.log"; fail "wrong exception rejection"; fi
if imp "$spec" import-real; then pass "policy gap closed: A11 allowlist accepts Swift-exception (drop the --policy-stub stub)"
elif grep -q LICENSE_NOT_ALLOWED "$T/imp.log"; then echo "KNOWN GAP (stub): unstubbed A11 allowlist rejects it: $(grep -m1 LICENSE_NOT_ALLOWED "$T/imp.log")"
else cat "$T/imp.log"; fail "unexpected I01 failure"; fi
rm -rf "${repo:?}/$dest_base/import-chk" "${repo:?}/$dest_base/import-neg" "${repo:?}/$dest_base/import-real"

echo "failures: $fails"
exit "$fails"
