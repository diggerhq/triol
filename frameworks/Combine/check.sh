#!/usr/bin/env bash
# U13 Combine check. Needs swift (Debian trixie: apt swiftlang), python3, git, nm.
#  1. I01: the vendored OpenCombine matches its PROVENANCE.json.
#  2. OpenCombine's own publisher, subject, operator and scheduler tests.
#  3. combine-probe: deterministic trace must equal probe/expected/linux-opencombine.txt.
#  4. cancel-probe real: no subscriber gets a value after cancel.
#  5. Negative controls: a publisher that ignores cancel (rogue), and OpenCombine
#     with PassthroughSubject's cancel mutated (negative/*.patch), must both be caught.
#  6. ABI: corpus-bound Combine symbols exported by OpenCombine-as-Combine (abi/).
# U13_WRITE_EXPECTED=1 rewrites the expected trace instead of diffing.
# Set U13_SKIP_ABI=1 to skip step 6 (one extra release build).
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
fail=0
pass() { echo "PASS $*"; }
bad()  { echo "FAIL $*"; fail=1; }

# Copy of the pin the Debian toolchain (6.0.3) can build: only the declared
# tools version changes (6.3 -> 6.0); the vendored tree stays pristine.
prep() {
  mkdir -p "$(dirname "$1")"
  cp -r "$here/third_party/OpenCombine" "$1"
  sed -i '1s/^\/\/ swift-tools-version:6\.3/\/\/ swift-tools-version:6.0/' "$1/Package.swift"
  head -1 "$1/Package.swift" | grep -q 'tools-version:6.0' || { echo "FAIL prep: unexpected Package.swift header"; exit 1; }
}

# 1. provenance
if (cd "$repo" && python3 -I policy/imports/imports.py check frameworks/Combine/third_party/OpenCombine >"$work/i01.log" 2>&1); then
  pass "i01 import check"
else cat "$work/i01.log"; bad "i01 import check"; fi

# 2. upstream tests
prep "$work/OpenCombine"
# The whole suite (publishers, subjects, operators, schedulers, helpers).
# One known Linux failure is skipped, see README "Upstream tests".
skip="${U13_SKIP_TESTS:-PropertyListDecoderTests.testDecodingFailure}"
if (cd "$work/OpenCombine" && swift build --build-tests >"$work/build-tests.log" 2>&1); then
  (cd "$work/OpenCombine" && swift test --skip-build --skip "$skip" >"$work/tests.log" 2>&1)
  rc=$?
  summary="$(grep -E "^\s*Executed [0-9]+ tests" "$work/tests.log" | tail -1)"
  if [ $rc -eq 0 ]; then pass "opencombine tests:$summary"
  else grep -E "error:|failed \(" "$work/tests.log" | head -40; bad "opencombine tests:$summary"; fi
else tail -30 "$work/build-tests.log"; bad "opencombine test build"; fi

# 3-4. probes against the pin
cp -r "$here/probe" "$work/probe"
if (cd "$work/probe" && U13_OPENCOMBINE="$work/OpenCombine" swift build >"$work/probe-build.log" 2>&1); then
  bin="$(cd "$work/probe" && U13_OPENCOMBINE="$work/OpenCombine" swift build --show-bin-path)"
  [ "${U13_WRITE_EXPECTED:-0}" = 1 ] && { mkdir -p "$here/probe/expected"; "$bin/combine-probe" >"$here/probe/expected/linux-opencombine.txt"; }
  if "$bin/combine-probe" >"$work/trace.txt" 2>&1 && diff -u "$here/probe/expected/linux-opencombine.txt" "$work/trace.txt"; then
    pass "combine-probe trace ($(wc -l <"$work/trace.txt") lines)"
  else bad "combine-probe trace differs from probe/expected/linux-opencombine.txt"; fi
  if out="$("$bin/cancel-probe" real 2>&1)"; then pass "cancel-probe real: no value after cancel"
  else echo "$out"; bad "cancel-probe real"; fi
  out="$("$bin/cancel-probe" rogue 2>&1)"; rc=$?
  if [ $rc -eq 1 ] && grep -q '^VALUE_AFTER_CANCEL rogue ' <<<"$out"; then pass "negative control rogue publisher caught"
  else echo "$out"; bad "negative control rogue publisher not caught (exit $rc)"; fi
else tail -30 "$work/probe-build.log"; bad "probe build"; fi

# 5. mutated OpenCombine must be caught
prep "$work/mut/OpenCombine"
if (cd "$work/mut/OpenCombine" && git apply "$here/negative/passthrough-cancel-keeps-subscriber.patch"); then
  cp -r "$here/probe" "$work/mut/probe"
  if (cd "$work/mut/probe" && U13_OPENCOMBINE="$work/mut/OpenCombine" swift build >"$work/mut-build.log" 2>&1); then
    bin="$(cd "$work/mut/probe" && U13_OPENCOMBINE="$work/mut/OpenCombine" swift build --show-bin-path)"
    out="$("$bin/cancel-probe" real 2>&1)"; rc=$?
    if [ $rc -eq 1 ] && grep -q '^VALUE_AFTER_CANCEL passthrough ' <<<"$out"; then
      pass "negative control mutated PassthroughSubject.cancel caught"
    else echo "$out"; bad "negative control mutated PassthroughSubject.cancel not caught (exit $rc)"; fi
  else tail -30 "$work/mut-build.log"; bad "mutant probe build"; fi
else bad "negative patch does not apply"; fi

# 6. ABI facts
if [ "${U13_SKIP_ABI:-0}" = 1 ]; then echo "SKIP abi (U13_SKIP_ABI=1)"
elif "$here/abi/export-check.sh" "$here/third_party/OpenCombine"; then pass "abi facts hold"
else bad "abi facts"; fi

[ $fail -eq 0 ] && echo "U13 check: PASS" || echo "U13 check: FAIL"
exit $fail
