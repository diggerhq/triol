#!/bin/sh
# R03 CoreFoundation: every host-side check, positives and negative controls.
# Env: R03_UPSTREAM  existing upstream checkout (default build/upstream, fetched)
#      CLANG         clang 19 with arm64 Mach-O + ObjC (default clang)
#      R03_CLANG_RESOURCE  clang -resource-dir, for unwrapped toolchains
#      HOSTCC        host linker driver (default cc); NM (default llvm-nm)
# Prints one line per check and "R03 CHECK PASS" last; exits non-zero on any failure.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
B=$here/build
mkdir -p "$B"
CLANG=${CLANG:-clang}
HOSTCC=${HOSTCC:-cc}
NM=${NM:-llvm-nm}
RES=${R03_CLANG_RESOURCE:+-resource-dir $R03_CLANG_RESOURCE}
PY="python3 -I"
T=$here/tools V=$here/vectors
MAC="-target arm64-apple-macos13"
fail() { echo "R03 CHECK FAIL: $*"; exit 1; }
# must_fail <label> <cmd...>: negative control, the command has to exit non-zero
must_fail() { l=$1; shift; if "$@" >"$B/neg.out" 2>&1; then cat "$B/neg.out"; fail "negative control accepted: $l"; fi; echo "R03 negative ok: $l: $(tail -n 1 "$B/neg.out")"; }

UP=${R03_UPSTREAM:-$B/upstream}
sh "$here/upstream/fetch.sh" "$UP"

# 1. ABI facts extracted from the pinned source match the committed vector.
$PY "$T/extract_upstream.py" check "$UP" "$V/upstream-facts.json"
sed 's/"CFString": 7,/"CFString": 8,/' "$V/upstream-facts.json" > "$B/facts-bad.json"
cmp -s "$B/facts-bad.json" "$V/upstream-facts.json" && fail "facts tamper did not apply"
must_fail "facts vector with CFString type id 8" $PY "$T/extract_upstream.py" check "$UP" "$B/facts-bad.json"

# 2. Constant CFString layout: clang's CFSTR records match the vector.
$CLANG $RES $MAC -Wall -Werror -c "$here/tests/cases/cfstr_cases.c" -o "$B/cases.o"
$CLANG $RES $MAC -Wall -Werror -ffreestanding -Wno-incompatible-library-redeclaration -c "$here/probe/cf_probe.c" -o "$B/probe.o"
CS="$PY $T/cfstring_check.py $V/cfstring-layout.json $V/upstream-facts.json"
$CS "$B/cases.o"
$CS "$B/probe.o"
bit=0
while [ $bit -lt 32 ]; do
  $PY "$T/mutate.py" "$B/cases.o" "$B/m.o" flip=$bit
  if $CS "$B/m.o" >"$B/neg.out" 2>&1; then cat "$B/neg.out"; fail "info word with bit $bit flipped accepted"; fi
  bit=$((bit + 1))
done
echo "R03 negative ok: all 32 single-bit flips of the CFSTR flags word rejected"
for m in info=7c0 swapenc length=+1 pad=1 isa=_cf_case_ascii; do
  $PY "$T/mutate.py" "$B/cases.o" "$B/m.o" $m
  must_fail "cfstring mutant $m" $CS "$B/m.o"
done
sed 's/"info": "0x7c8"/"info": "0x7c9"/' "$V/cfstring-layout.json" > "$B/layout-bad.json"
cmp -s "$B/layout-bad.json" "$V/cfstring-layout.json" && fail "layout tamper did not apply"
must_fail "layout vector flags 0x7c9" $PY "$T/cfstring_check.py" "$B/layout-bad.json" "$V/upstream-facts.json" "$B/cases.o"

# 3. Probe imports only what upstream CF defines.
$NM -u "$B/probe.o" > "$B/probe.nm"
$PY "$T/check_probe.py" "$V/probe-imports.json" "$UP" "$B/probe.nm"
$PY -c 'import json,sys; v=json.load(open(sys.argv[1])); v["undefined_symbols"].append("_CFTirolNoSuchFunction"); json.dump(v,open(sys.argv[2],"w"))' "$V/probe-imports.json" "$B/imports-bad.json"
{ cat "$B/probe.nm"; echo _CFTirolNoSuchFunction; } > "$B/probe-bad.nm"
must_fail "probe import absent upstream" $PY "$T/check_probe.py" "$B/imports-bad.json" "$UP" "$B/probe-bad.nm"

# 4. Toll-free table: bridge source == vector, IDs exist upstream.
$PY "$T/check_bridge.py" "$here/bridge/CFTirolBridge.c" "$V/toll-free.json" "$V/upstream-facts.json"
sed 's/"__NSCFArray"/"__NSCFArrayX"/' "$here/bridge/CFTirolBridge.c" > "$B/bridge-bad.c"
cmp -s "$B/bridge-bad.c" "$here/bridge/CFTirolBridge.c" && fail "bridge tamper did not apply"
must_fail "bridge table with wrong CFArray class" $PY "$T/check_bridge.py" "$B/bridge-bad.c" "$V/toll-free.json" "$V/upstream-facts.json"

# 5. The bridge patch applies to the pinned source.
git -C "$UP" apply --check "$here/patches/0001-tirol-objc-bridge.patch"
echo "R03 patch: applies to $(git -C "$UP" rev-parse HEAD)"

# 6. Dispatch: with the bridge, ObjC objects are messaged and CF objects are not.
#    Without it (upstream's plain-C macros), the same test must fail.
DF="$RES -fobjc-runtime=macosx -fno-objc-arc -Werror=objc-method-access -I$here/tests/bridge -I$here/bridge"
$CLANG $RES -c "$here/tests/bridge/stub_objc.c" -o "$B/stub_objc.o"
for nb in 0 1; do
  $CLANG $DF -DTIROL_NO_BRIDGE=$nb -x objective-c -c "$here/tests/bridge/dispatch_test.m" -o "$B/dispatch$nb.o"
  $HOSTCC "$B/dispatch$nb.o" "$B/stub_objc.o" -o "$B/dispatch$nb"
done
"$B/dispatch0"
must_fail "dispatch with upstream stub macros" "$B/dispatch1"
echo "R03 CHECK PASS"
