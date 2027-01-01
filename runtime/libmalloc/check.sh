#!/bin/sh
# L07 check: Mach-O dylib build + inspection, guest image build, guest kernel on K02 in
# QEMU graded against vectors/guest-transcript.txt, then the planted-bug controls.
# Needs: python3, clang + ld.lld + ld64.lld + llvm-objcopy/objdump/nm (LLVM 19+),
# cargo with aarch64-unknown-none-softfloat, qemu-system-aarch64. Exit 0 = pass.
set -eu
cd "$(dirname "$0")"
B="${L07_BUILD:-$PWD/build}"
T=aarch64-unknown-none-softfloat
rm -rf "$B"
python3 -I tools/dylib.py "$B/dylib"
tools/build_guest.sh "$B/guest"
cargo fmt --manifest-path guest/Cargo.toml -- --check
# Debug on purpose: tirol-traps' inline asm does not assemble in release (as K02, B06).
L07_GUEST_DIR="$B/guest" cargo build --locked --manifest-path guest/Cargo.toml --target $T --target-dir "$B/kernel"
K="$B/kernel/$T/debug/tirol-libmalloc-guest"
python3 -I tools/run.py "$K" --expect vectors/guest-transcript.txt --log "$B/logs/guest.txt" \
  --decoded "$B/logs/guest.decoded.txt" >/dev/null
echo "guest: transcript matches vectors/guest-transcript.txt"
# The pinned transcript must carry the evidence, not just any run: positive line present,
# both negative controls aborted with the diagnostic and SIGABRT, stub trapped, clean teardown.
python3 -I - vectors/guest-transcript.decoded.txt <<'PY'
import sys
t = open(sys.argv[1]).read()
need = ["[1:1] zones allocated=72 freed=24 live=48 in_use=48 foreign=0 each_once=1", "[1:1] zones PASS",
        "T0 EXIT 1 0", "pointer being freed was not allocated", "T0 SIGNAL 2 6",
        "T0 UNSUPPORTED 3 malloc_zone_print", "T0 FAULT 3 BREAKPOINT", "T0 SIGNAL 4 6",
        "T0 CLEAN 0 0 objects=0 exec_frames=0", "T0 END"]
miss = [n for n in need if n not in t]
assert not miss and "FAIL" not in t, miss
print("guest: evidence lines present")
PY
cmp -s vectors/guest-transcript.decoded.txt "$B/logs/guest.decoded.txt" || {
  echo "decoded view is stale: regenerate vectors/guest-transcript.decoded.txt"; exit 1; }
python3 -I tools/mutants.py "$B/mutants"
echo "L07 check: pass"
