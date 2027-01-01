#!/usr/bin/env bash
# L06 check: build the libpthread dylib, inspect it, compare its numbers with the Darwin
# facts, run the test programs on the K01-based QEMU guest at two slides over 100 seeds,
# then the negative control (wrong static mutex signature) must FAIL. Exit 0 = pass.
# Needs: python3, clang + ld64.lld + ld.lld + llvm-objdump + llvm-nm (LLVM 19 tested),
# qemu-system-aarch64, rustup toolchain 1.90.0 with target aarch64-unknown-none-softfloat.
set -euo pipefail
cd "$(dirname "$0")"
# Debug profile, as kernel/pthread/check.sh does: tirol-traps' size assertions fail in release.
(cd qemu && cargo +1.90.0 build --locked --offline --target aarch64-unknown-none-softfloat \
  --target-dir ../build/qemu)
python3 -I tools/run.py --out build/run
set +e
mut=$(python3 -I tools/run.py --mutant mutex-sig --out build/mutant --seeds 3 --timeout 120)
rc=$?
set -e
echo "$mut"
if [ "$rc" -eq 0 ] || ! grep -q '^FAIL guest_prog_slide_' <<<"$mut" || grep -q '^FAIL \(build\|inspect\|facts\)' <<<"$mut"; then
  echo "NEGATIVE CONTROL FAIL: mutex-sig mutant did not fail the guest vector (and only it)"
  exit 1
fi
echo "NEGATIVE CONTROL PASS: mutex-sig mutant fails the guest vector"
