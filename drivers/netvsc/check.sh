#!/usr/bin/env bash
# AZ07 checks. Usage: drivers/netvsc/check.sh [--qemu] [out-dir]   (from anywhere)
# Host: fmt, clippy (host and guest target), host-model tests, three negative-control builds
# that must fail exactly their tests, guest build, readelf W+X check.
# --qemu: boot the harness on QEMU virt (no Hyper-V) and grade the transcript against
# vectors/qemu-probe.expected.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, clippy, rustfmt, readelf, and for
# --qemu qemu-system-aarch64 >= 8.2 listing virt-8.2.
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU_RUN=0
if [ "${1:-}" = "--qemu" ]; then QEMU_RUN=1; shift; fi
OUT=${1:-build/az07-evidence}
T=aarch64-unknown-none-softfloat
M=drivers/netvsc/Cargo.toml
F="--offline --locked"
HOST_TESTS=34
mkdir -p "$OUT"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== clippy"
cargo clippy $F --manifest-path $M --all-targets --target-dir build/az07-host -- -D warnings
cargo clippy $F --manifest-path $M --release --target $T --target-dir build/az07 -- -D warnings
echo "== host tests (driver and probe stack against the host model)"
cargo test $F --manifest-path $M --target-dir build/az07-host -- --test-threads=1 2>&1 | tee "$OUT/host-tests.log"
grep -q "test result: ok. $HOST_TESTS passed" "$OUT/host-tests.log" || { echo "CHECK FAIL: expected $HOST_TESTS host tests"; exit 1; }
cargo test $F --manifest-path $M --target-dir build/az07-host --test host probe_transcript_matches_vector \
    2>&1 | grep -q "test result: ok. 1 passed"
cp drivers/netvsc/vectors/model-transcript.expected "$OUT/model-transcript.txt"

neg() { # feature, test names that must fail (and only they)
    local feat=$1; shift
    echo "== negative control: $feat must fail $*"
    if cargo test $F --manifest-path $M --target-dir build/az07-host --features "$feat" \
        > "$OUT/neg-$feat.log" 2>&1; then
        echo "CHECK FAIL: tests pass with $feat"; exit 1
    fi
    local failed
    failed=$(sed -n '/^failures:$/,/^test result/p' "$OUT/neg-$feat.log" | grep -E '^    [a-z0-9_]+$' | sort -u | tr -d ' ' | tr '\n' ' ')
    [ "$failed" = "$* " ] || { echo "CHECK FAIL: $feat failed [$failed], want [$* ]"; exit 1; }
    echo "failed as required: $failed"
}
neg no-rndis-check malformed_rndis_data_inside_header_is_dropped \
    malformed_rndis_data_length_past_end_is_dropped malformed_rndis_data_offset_past_end_is_dropped \
    malformed_rndis_msg_len_past_range_is_dropped malformed_rndis_oversized_frame_is_dropped
neg no-xid-check foreign_dhcp_offer_is_ignored
neg no-ack-check wrong_ack_synack_is_not_a_handshake wrong_ack_then_right_synack_completes

echo "== guest build"
cargo build $F --manifest-path $M --release --target $T --target-dir build/az07
B=build/az07/$T/release/tirol-netvsc
READELF=$(command -v readelf || command -v llvm-readelf)
"$READELF" -lW "$B" > "$OUT/readelf.txt"
if grep -E '^\s+LOAD' "$OUT/readelf.txt" | grep -q 'RWE'; then
    echo "CHECK FAIL: W+X load segment"; exit 1
fi

if [ $QEMU_RUN = 1 ]; then
    echo "== QEMU harness (no Hyper-V present)"
    timeout 60 qemu-system-aarch64 -M virt-8.2 -cpu cortex-a72 -accel tcg -m 256 -smp 1 \
        -nodefaults -nographic -monitor none -serial stdio -nic none -kernel "$B" \
        > "$OUT/qemu-probe.serial" 2>&1 || { echo "CHECK FAIL: QEMU exit $?"; cat "$OUT/qemu-probe.serial"; exit 1; }
    tr -d '\r' < "$OUT/qemu-probe.serial" | grep -E '^(NETVSC|T0) ' > "$OUT/qemu-probe.lines" || true
    if ! diff -u drivers/netvsc/vectors/qemu-probe.expected "$OUT/qemu-probe.lines"; then
        echo "CHECK FAIL: QEMU transcript differs from vectors/qemu-probe.expected"; exit 1
    fi
    echo "QEMU transcript matches"
fi
echo "CHECK PASS"
