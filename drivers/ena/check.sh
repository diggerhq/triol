#!/usr/bin/env bash
# EC03 checks. Usage: drivers/ena/check.sh [out-dir]   (from anywhere; host only)
# fmt, clippy (host, guest target, negative-control feature), host-model tests with serial
# transcripts, the trust-device negative control (must fail both malformed-input tests),
# and the no_std guest library build for aarch64-unknown-none-softfloat.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, clippy and rustfmt.
set -euo pipefail
cd "$(dirname "$0")/../.."
OUT=$(mkdir -p "${1:-build/ec03-evidence}" && cd "${1:-build/ec03-evidence}" && pwd)
T=aarch64-unknown-none-softfloat
M=drivers/ena/Cargo.toml
F="--offline --locked"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== clippy"
cargo clippy $F --manifest-path $M --all-targets --target-dir build/ec03-host -- -D warnings
cargo clippy $F --manifest-path $M --all-targets --features trust-device --target-dir build/ec03-host -- -D warnings
cargo clippy $F --manifest-path $M --release --target $T --target-dir build/ec03 -- -D warnings
echo "== host-model tests"
EC03_OUT="$OUT" cargo test $F --manifest-path $M --target-dir build/ec03-host
grep -q "tcp: handshake with 203.0.113.10:443 complete" "$OUT/positive-dhcp-tcp.log" || { echo "CHECK FAIL: no handshake line"; exit 1; }
grep -q "dhcp: lease 172.31.5.9" "$OUT/positive-dhcp-tcp.log" || { echo "CHECK FAIL: no lease line"; exit 1; }
echo "== negative control: trust-device must fail both malformed-input tests"
if cargo test $F --manifest-path $M --target-dir build/ec03-host --features trust-device > "$OUT/neg-trust-device.log" 2>&1; then
    echo "CHECK FAIL: malformed-input tests pass without the checks"; exit 1
fi
for t in malformed_rx_is_dropped_and_counted unknown_admin_completion_is_dropped_and_counted; do
    grep -q "^test $t ... FAILED" "$OUT/neg-trust-device.log" || { echo "CHECK FAIL: $t did not fail"; exit 1; }
done
grep -q "^test dhcp_lease_and_tcp_handshake ... ok" "$OUT/neg-trust-device.log" || { echo "CHECK FAIL: positive broke under trust-device"; exit 1; }
echo "negative control failed as required"
echo "== guest library build (no_std)"
cargo build $F --manifest-path $M --release --target $T --target-dir build/ec03
echo "CHECK PASS"
