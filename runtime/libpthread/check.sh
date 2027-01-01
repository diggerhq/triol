#!/usr/bin/env bash
# L06 check: build the libpthread dylib, inspect it, compare its numbers with the Darwin
# facts, run the test programs on the K01-based QEMU guest at two slides over 100 seeds,
# then require specific guest failures from each negative control. Exit 0 = pass.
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

# Require the specific guest diagnostic. A build error or timeout cannot pass.
negative() {
  local variant=$1 program=$2 expected=$3 output rc
  local out="build/$variant"
  rc=0
  output=$(python3 -I tools/run.py --mutant "$variant" --out "$out" \
    --slides 0x48000000 --seeds 1 --timeout 30) || rc=$?
  echo "$output"
  if [[ $rc != 1 ]] || ! grep -q "^FAIL guest_${program}_slide_" <<<"$output" ||
      grep -Eq '^FAIL (build|inspect|facts)|timeout after' <<<"$output" ||
      ! grep -Fxq "L06 s=0 $expected" "$out/guest-48000000/$program/serial.txt"; then
    echo "NEGATIVE CONTROL FAIL: $variant did not produce $expected"
    exit 1
  fi
  echo "NEGATIVE CONTROL PASS: $variant produced $expected"
}
negative trap-rdlock rwlock 'UNSUPPORTED libpthread:pthread_rwlock_rdlock'
negative global-name names 'FAIL peer-name'
negative reader rwlock 'FAIL reader-exclusion'
negative signature rwlock 'FAIL static-signature EINVAL'
