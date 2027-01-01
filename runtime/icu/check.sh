#!/bin/sh
# R04 runtime/icu: build libicucore, check it, run the probe, run the negative controls.
# Needs: python3, clang, ld64.lld, llvm-nm, llvm-objdump, libc++ headers, a host cc/c++.
# Network: the pinned ICU 78.3 tarball and ICU 79.1 data zip (sha256-checked).
set -eu
cd "$(dirname "$0")"
PY="python3 -I"
step() { printf '\n== %s\n' "$*"; }

step "CoreFoundation export (optionally check the full pinned surface)"
$PY tests/surface.py ${TIROL_ICU_SURFACE:+"$TIROL_ICU_SURFACE"}

step "unit tests (synthetic archives)"
$PY tests/test_dat.py

step "build (arm64 Mach-O + host archive + negative data)"
$PY tools/build.py --host --negative-data

D=build/root/usr/share/icu/icudt78l.dat
UP=build/src/icu/source/data/in/icudt78l.dat
step "data: version probe on the shipped archive"
$PY tools/dat.py version $D --expect-unicode 17.0 --expect-package icudt78l --deny brkitr/cjdict.dict
$PY tools/dat.py roundtrip $UP

step "data negative: ICU 79.1 data (Unicode 18.0) is rejected"
if $PY tools/dat.py version build/neg/icudt79l.dat --expect-unicode 17.0 --expect-package icudt78l; then
  echo "FAIL: 79.1 data accepted"; exit 1; fi
if $PY tools/dat.py version build/neg/as78/icudt78l.dat --expect-unicode 17.0 --expect-package icudt78l; then
  echo "FAIL: renamed 79.1 data accepted"; exit 1; fi
step "data negative: the unfiltered upstream archive (with the IPADIC dictionary) is rejected"
if $PY tools/dat.py version $UP --deny brkitr/cjdict.dict; then
  echo "FAIL: cjdict accepted"; exit 1; fi

step "Mach-O: install name, dependencies, exports, traps (+ mutants)"
$PY tools/macho.py --mutants

step "ubrk_safeClone: independent cursors and shared-state negative control"
clone_test() {
  "${TIROL_HOST_CC:-cc}" -DU_DISABLE_RENAMING=1 -Wno-deprecated-declarations \
    -Ibuild/src/icu/source/common "$@" tests/clone.c build/host/libicucore-host.a \
    -lstdc++ -lm -lpthread -ldl -o build/clone-test
}
clone_test
ICU_DATA="$PWD/build/root/usr/share/icu" build/clone-test
clone_test -DTEST_SHARED_CURSOR
rc=0
ICU_DATA="$PWD/build/root/usr/share/icu" build/clone-test || rc=$?
[ "$rc" = 2 ] || { echo "FAIL: shared cursor returned $rc"; exit 1; }

step "probe: arm64 Mach-O links against libicucore"
$PY tools/probe.py link

step "probe: host build of the same sources with the shipped data"
$PY tools/probe.py host > build/probe-host.tsv
$PY tools/probe.py grade build/probe-host.tsv

step "probe negative: renamed 79.1 data fails at run time"
if $PY tools/probe.py host --data build/neg/as78 > build/probe-neg.tsv; then
  echo "FAIL: probe passed on 79.1 data"; exit 1; fi
if $PY tools/probe.py grade build/probe-neg.tsv > build/probe-neg.grade; then
  echo "FAIL: grade accepted 79.1 output"; exit 1; fi
tail -1 build/probe-neg.grade

if [ -f vectors/probe-mac.tsv ]; then
  step "probe: graded against the Mac reference"
  $PY tools/probe.py grade build/probe-host.tsv --expect vectors/probe-mac.tsv
else
  step "probe: Mac reference BLOCKED (vectors/probe-mac.tsv not recorded; see README)"
fi
printf '\nR04 runtime/icu: all checks passed\n'
