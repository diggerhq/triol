#!/usr/bin/env bash
# AZ05 checks. Usage: drivers/vmbus/check.sh [--qemu] [out-dir]   (from anywhere)
# Host: fmt, clippy (host and guest target), host-model tests, two negative-control builds
# that must fail their tests, guest build, readelf W+X check.
# --qemu: boot the probe harness on QEMU virt (no Hyper-V) and grade the transcript against
# vectors/qemu-probe.expected.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, clippy, rustfmt, readelf, and for
# --qemu qemu-system-aarch64 >= 8.2 listing virt-8.2.
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU_RUN=0
if [ "${1:-}" = "--qemu" ]; then QEMU_RUN=1; shift; fi
OUT=${1:-build/az05-evidence}
T=aarch64-unknown-none-softfloat
M=drivers/vmbus/Cargo.toml
F="--offline --locked"
mkdir -p "$OUT"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== clippy"
cargo clippy $F --manifest-path $M --all-targets --target-dir build/az05-host -- -D warnings
cargo clippy $F --manifest-path $M --release --target $T --target-dir build/az05 -- -D warnings
echo "== host tests (driver against the host model)"
cargo test $F --manifest-path $M --target-dir build/az05-host -- --test-threads=1 2>&1 | tee "$OUT/host-tests.log"
grep -q "test result: ok. 26 passed" "$OUT/host-tests.log" || { echo "CHECK FAIL: expected 26 host tests"; exit 1; }
cargo test $F --manifest-path $M --target-dir build/az05-host --test host positive_initiate_contact_and_offers \
    -- --nocapture 2>&1 | grep '^VMBUS offer' | tee "$OUT/model-offers.txt"
grep -q '^VMBUS offer storage ' "$OUT/model-offers.txt"
grep -q '^VMBUS offer network ' "$OUT/model-offers.txt"

neg() { # feature, test names that must fail (and only they)
    local feat=$1; shift
    echo "== negative control: $feat must fail $*"
    if cargo test $F --manifest-path $M --target-dir build/az05-host --features "$feat" \
        > "$OUT/neg-$feat.log" 2>&1; then
        echo "CHECK FAIL: tests pass with $feat"; exit 1
    fi
    local failed
    failed=$(sed -n '/^failures:$/,/^test result/p' "$OUT/neg-$feat.log" | grep -E '^    [a-z_]+$' | sort -u | tr -d ' ' | tr '\n' ' ')
    [ "$failed" = "$* " ] || { echo "CHECK FAIL: $feat failed [$failed], want [$* ]"; exit 1; }
    echo "failed as required: $failed"
}
neg no-index-check negative_write_index_past_end negative_write_index_unaligned
neg no-type-check negative_unknown_hv_message_type
neg no-pfn-check negative_gpa_direct_wrong_pfn_count

echo "== guest build"
cargo build $F --manifest-path $M --release --target $T --target-dir build/az05
B=build/az05/$T/release/tirol-vmbus
READELF=$(command -v readelf || command -v llvm-readelf)
"$READELF" -lW "$B" > "$OUT/readelf.txt"
if grep -E '^\s+LOAD' "$OUT/readelf.txt" | grep -q 'RWE'; then
    echo "CHECK FAIL: W+X load segment"; exit 1
fi

if [ $QEMU_RUN = 1 ]; then
    echo "== QEMU probe (no Hyper-V present)"
    timeout 60 qemu-system-aarch64 -M virt-8.2 -cpu cortex-a72 -accel tcg -m 256 -smp 1 \
        -nodefaults -nographic -monitor none -serial stdio -nic none -kernel "$B" \
        > "$OUT/qemu-probe.serial" 2>&1 || { echo "CHECK FAIL: QEMU exit $?"; cat "$OUT/qemu-probe.serial"; exit 1; }
    tr -d '\r' < "$OUT/qemu-probe.serial" | grep -E '^(VMBUS|T0) ' > "$OUT/qemu-probe.lines" || true
    if ! diff -u drivers/vmbus/vectors/qemu-probe.expected "$OUT/qemu-probe.lines"; then
        echo "CHECK FAIL: QEMU transcript differs from vectors/qemu-probe.expected"; exit 1
    fi
    echo "QEMU transcript matches"
fi
echo "CHECK PASS"
