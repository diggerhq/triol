#!/usr/bin/env bash
# X02 check: tools/build.sh, then every test. Exit 0 only if all pass.
# Products/logs: $X02_OUT (default ${TMPDIR:-/tmp}/x02-build), $X02_RUN (default ${TMPDIR:-/tmp}/x02-run).
# Set X02_SKIP_MACHO=1 to skip the Mach-O build and checks.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
export X02_OUT=${X02_OUT:-${TMPDIR:-/tmp}/x02-build}
RUN=${X02_RUN:-${TMPDIR:-/tmp}/x02-run}
rm -rf "$RUN"; mkdir -p "$RUN"
cd "$HERE"
export PYTHONDONTWRITEBYTECODE=1
fails=0
ok() { echo "PASS $*"; }
bad() { echo "FAIL $*"; fails=$((fails + 1)); }

if [ "${X02_SKIP_MACHO:-0}" = 1 ]; then tools/build.sh host > "$RUN/build.log" 2>&1
else tools/build.sh all > "$RUN/build.log" 2>&1; fi || { tail -30 "$RUN/build.log"; echo "FAIL build"; exit 1; }
ok build

# imports (I01) and provenance of the two pinned trees
for d in third_party/wayland third_party/wayland-protocols; do
  (cd "$REPO" && python3 policy/imports/imports.py check "desktop/wayland-client/$d") > "$RUN/imports-$(basename $d).log" 2>&1 \
    && ok "import check $d" || bad "import check $d"
done

"$X02_OUT/host/minffi-test" > "$RUN/minffi.log" 2>&1 && ok minffi-call || bad minffi-call

# model self-check against the hand-written expectations and committed trees
python3 -m model.stacking vectors/appkit-windows.json --out "$RUN/model" > /dev/null \
  && python3 tools/check_stacking.py vectors/appkit-windows.expect.json "$RUN/model" > "$RUN/model-check.log" \
  && ok "model vs expect" || bad "model vs expect"

# run SCRIPT VARIANT OUTDIR [stub args...]: stub compositor + probe; capture to AX
run() {
  local script=$1 v=$2 out=$3; shift 3
  local rt=$out/rt; mkdir -p "$rt"
  python3 tools/script_lines.py "vectors/$script.json" > "$out/script.txt"
  python3 -m tests.stub_compositor "$rt/wl-x02" --once --log "$out/stub.log" "$@" > "$out/stub.out" 2>&1 &
  local spid=$!
  for _ in $(seq 50); do grep -q "STUB READY" "$out/stub.out" 2>/dev/null && break; sleep 0.1; done
  XDG_RUNTIME_DIR=$rt WAYLAND_DISPLAY=wl-x02 timeout 30 "$X02_OUT/host/probe-$v" "$out/script.txt" \
    > "$out/probe.out" 2> "$out/probe.err"
  local rc=$?
  wait $spid; local src=$?
  grep -q PROTOCOL_ERROR "$out/stub.out" && src=9
  python3 tools/capture_to_ax.py "vectors/$script.json" "$out/probe.out" --out "$out/cap" > /dev/null || rc=8
  return $(( rc != 0 || src != 0 ))
}

axcompare() { # EXPECTED_DIR CAPTURE_DIR
  local f r=0
  for f in "$1"/*.ax.json; do
    (cd "$REPO" && python3 -m qa.visual.axdiff "$f" "$2/$(basename "$f")") >> "$2/../axdiff.log" 2>&1 || r=1
  done
  return $r
}

for v in upstream darwin; do
  o=$RUN/positive-$v
  if run appkit-windows $v "$o"; then
    python3 tools/check_stacking.py vectors/appkit-windows.expect.json "$o/cap" > "$o/stacking.log" \
      && ok "positive stacking [$v]" || bad "positive stacking [$v]"
    axcompare "$HERE/vectors/expected" "$o/cap" && ok "positive axdiff vs vectors/expected [$v]" \
      || bad "positive axdiff [$v]"
    [ ! -s "$o/cap/t0.txt" ] && ok "positive no T0 records [$v]" || bad "positive has T0 records [$v]"
  else bad "positive run [$v] (see $o)"; fi
done

# negative control: compositor that ignores levels draws the floating panel below doc2
o=$RUN/negative-ignore-levels
if run appkit-windows darwin "$o" --ignore-levels; then
  python3 tools/check_stacking.py vectors/appkit-windows.expect.json "$o/cap" > "$o/stacking.log"
  if [ $? -ne 0 ] && grep -q "c1-panel-floats: panel (level 3) below\|c1-panel-floats: .* below panel\|c1-panel-floats: order" "$o/stacking.log"; then
    ok "negative control: ignore-levels rejected ($(grep -c ^FAIL "$o/stacking.log") findings)"
  else bad "negative control not rejected"; fi
  axcompare "$HERE/vectors/expected" "$o/cap" && bad "negative control passes axdiff" || ok "negative control fails axdiff"
else bad "negative run"; fi

# unsupported entry point -> exactly one T0 UNSUPPORTED record
o=$RUN/unsupported
if run unsupported darwin "$o"; then
  want=$(python3 -c 'import json;print("\n".join(json.load(open("vectors/unsupported.expect.json"))["t0"]))')
  [ "$(cat "$o/cap/t0.txt")" = "$want" ] && ok "unsupported -> $want" || bad "unsupported T0 records: $(cat "$o/cap/t0.txt")"
  python3 tools/check_stacking.py vectors/unsupported.expect.json "$o/cap" > "$o/stacking.log" \
    && ok "unsupported run state" || bad "unsupported run state"
else bad "unsupported run"; fi

if [ "${X02_SKIP_MACHO:-0}" != 1 ]; then
  python3 tools/check_macho.py "$X02_OUT/macho" vectors/macho-imports.json > "$RUN/macho.log" 2>&1 \
    && ok "mach-o: $(tail -1 "$RUN/macho.log")" || { cat "$RUN/macho.log"; bad "mach-o"; }
  python3 tools/check_darwin_abi.py "$X02_OUT/host/minffi-test" > "$RUN/darwin-abi.log" 2>&1 \
    && ok "darwin arm64 stack layout: $(tail -1 "$RUN/darwin-abi.log")" || { cat "$RUN/darwin-abi.log"; bad "darwin abi"; }
  # Negative control: mini-ffi with Linux-style 8-byte stack slots on Darwin must fail.
  sed 's/if (rules == X02_FFI_DARWIN_ARM64) {/if (0) {/' darwin/minffi.c > "$RUN/minffi-mutant.c"
  ${CC:-cc} -O1 -I darwin/include -o "$RUN/minffi-mutant" tests/minffi_test.c "$RUN/minffi-mutant.c" \
    && ! python3 tools/check_darwin_abi.py "$RUN/minffi-mutant" > "$RUN/darwin-abi-mutant.log" 2>&1 \
    && ok "negative control: 8-byte-slot mini-ffi rejected" || bad "darwin abi mutant not rejected"
fi

python3 tools/check_darwin_facts.py > "$RUN/facts.log" 2>&1 \
  && ok "stand-in constants: $(tail -1 "$RUN/facts.log")" || { cat "$RUN/facts.log"; bad "darwin facts"; }
rm -rf "$RUN/facts-mutant"; cp -r tests/stubs/darwin-sdk/include "$RUN/facts-mutant"
sed -i 's/#define O_CLOEXEC .*/#define O_CLOEXEC 0x80000/' "$RUN/facts-mutant/fcntl.h"
! python3 tools/check_darwin_facts.py --include "$RUN/facts-mutant" > "$RUN/facts-mutant.log" 2>&1 \
  && ok "negative control: Linux O_CLOEXEC in stand-in rejected" || bad "facts mutant not rejected"

echo "logs: $RUN"
[ $fails -eq 0 ] && echo "X02 CHECK PASS" || echo "X02 CHECK FAIL ($fails)"
exit $(( fails != 0 ))
