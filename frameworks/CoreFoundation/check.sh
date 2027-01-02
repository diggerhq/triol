#!/bin/sh
# R03 CoreFoundation: every host-side check, positives and negative controls.
# Shipped base: Darling's CoreFoundation fork (upstream/darling.json).
# Comparator only: swift-corelibs CF (upstream/swift-corelibs.json), never shipped.
# Env: R03_UPSTREAM    Darling checkout (default build/darling, fetched)
#      R03_COMPARATOR  swift-corelibs checkout (default build/swift-corelibs, fetched)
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

UP=${R03_UPSTREAM:-$B/darling}
CMP=${R03_COMPARATOR:-$B/swift-corelibs}
sh "$here/upstream/fetch.sh" "$here/upstream/darling.json" "$UP"
sh "$here/upstream/fetch.sh" "$here/upstream/swift-corelibs.json" "$CMP"
FACTS=$V/darling-facts.json

# 1. ABI facts and the toll-free table extracted from the pinned Darling source
#    match the committed vector; the comparator's facts match its vector and
#    agree with Darling's on every shared fact.
$PY "$T/extract_darling.py" check "$UP" "$FACTS"
sed 's/"CFString": 7,/"CFString": 8,/' "$FACTS" > "$B/facts-bad.json"
cmp -s "$B/facts-bad.json" "$FACTS" && fail "facts tamper did not apply"
must_fail "darling facts with CFString type id 8" $PY "$T/extract_darling.py" check "$UP" "$B/facts-bad.json"
sed 's/"__NSCFArray"/"__NSCFArrayX"/' "$FACTS" > "$B/tollfree-bad.json"
cmp -s "$B/tollfree-bad.json" "$FACTS" && fail "toll-free tamper did not apply"
must_fail "toll-free table with wrong CFArray class" $PY "$T/extract_darling.py" check "$UP" "$B/tollfree-bad.json"
$PY "$T/extract_upstream.py" check "$CMP" "$V/swift-corelibs-facts.json"
$PY "$T/compare_bases.py" "$FACTS" "$V/swift-corelibs-facts.json"
sed 's/"CFArray": 19,/"CFArray": 20,/' "$FACTS" > "$B/cmp-bad.json"
cmp -s "$B/cmp-bad.json" "$FACTS" && fail "compare tamper did not apply"
must_fail "bases disagreeing on CFArray type id" $PY "$T/compare_bases.py" "$B/cmp-bad.json" "$V/swift-corelibs-facts.json"

# 1b. Per-file licence map: regenerated from the pinned headers, must equal
#     LICENSE-MAP.json. A map entry or a header that drifts must fail.
$PY "$T/licence_map.py" check "$UP" "$here/LICENSE-MAP.json"
sed 's|"CFPasteboard.c": "GPL-3.0-or-later"|"CFPasteboard.c": "MPL-2.0"|' "$here/LICENSE-MAP.json" > "$B/map-bad.json"
cmp -s "$B/map-bad.json" "$here/LICENSE-MAP.json" && fail "licence map tamper did not apply"
must_fail "licence map calling a GPL-3.0 file MPL-2.0" $PY "$T/licence_map.py" check "$UP" "$B/map-bad.json"
rm -rf "$B/dcf-drift" && cp -a "$UP" "$B/dcf-drift"
{ sed -n '1,/\*\//p' "$UP/CFPasteboard.c"; cat "$UP/CFOnce.h"; } > "$B/dcf-drift/CFOnce.h"
must_fail "header drift: CFPasteboard.c GPL-3.0 header prepended to CFOnce.h" $PY "$T/licence_map.py" check "$B/dcf-drift" "$here/LICENSE-MAP.json"

# 2. Constant CFString layout: clang's CFSTR records match the vector.
$CLANG $RES $MAC -Wall -Werror -c "$here/tests/cases/cfstr_cases.c" -o "$B/cases.o"
$CLANG $RES $MAC -Wall -Werror -ffreestanding -Wno-incompatible-library-redeclaration -c "$here/probe/cf_probe.c" -o "$B/probe.o"
CS="$PY $T/cfstring_check.py $V/cfstring-layout.json $FACTS"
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
sed 's/"constant_string_literal_info": 1992/"constant_string_literal_info": 1993/' "$FACTS" > "$B/lit-bad.json"
cmp -s "$B/lit-bad.json" "$FACTS" && fail "literal tamper did not apply"
must_fail "darling literal info 0x7c9" $PY "$T/cfstring_check.py" "$V/cfstring-layout.json" "$B/lit-bad.json" "$B/cases.o"
must_fail "layout vector flags 0x7c9" $PY "$T/cfstring_check.py" "$B/layout-bad.json" "$FACTS" "$B/cases.o"

# 3. Probe imports only what Darling CF defines (the comparator too, info).
$NM -u "$B/probe.o" > "$B/probe.nm"
$PY "$T/check_probe.py" "$V/probe-imports.json" "$UP" "$B/probe.nm"
$PY "$T/check_probe.py" "$V/probe-imports.json" "$CMP/Sources/CoreFoundation" "$B/probe.nm" | sed 's/^R03 probe imports/R03 comparator probe imports/'
$PY -c 'import json,sys; v=json.load(open(sys.argv[1])); v["undefined_symbols"].append("_CFTirolNoSuchFunction"); json.dump(v,open(sys.argv[2],"w"))' "$V/probe-imports.json" "$B/imports-bad.json"
{ cat "$B/probe.nm"; echo _CFTirolNoSuchFunction; } > "$B/probe-bad.nm"
must_fail "probe import absent from darling" $PY "$T/check_probe.py" "$B/imports-bad.json" "$UP" "$B/probe-bad.nm"

# 4. Dispatch: Darling's own bridge block (cut from the pinned CFInternal.h)
#    messages ObjC objects and keeps CF objects on the CF path. Its plain-C
#    '#else' branch, built into the same test, must fail.
$PY "$T/cut_bridge.py" "$UP" "$B/cf_bridge_block.h" "$B/cf_bridge_stub.h"
DF="$RES -fobjc-runtime=macosx -fno-objc-arc -Werror=objc-method-access -I$here/tests/bridge -I$here/tests/bridge/fake -I$B"
$CLANG $RES -c "$here/tests/bridge/stub_objc.c" -o "$B/stub_objc.o"
for nb in 0 1; do
  $CLANG $DF -DTIROL_NO_BRIDGE=$nb -x objective-c -c "$here/tests/bridge/dispatch_test.m" -o "$B/dispatch$nb.o"
  $HOSTCC "$B/dispatch$nb.o" "$B/stub_objc.o" -o "$B/dispatch$nb"
done
"$B/dispatch0"
must_fail "dispatch with darling's non-bridge stubs" "$B/dispatch1"
echo "R03 CHECK PASS"
