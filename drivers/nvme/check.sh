#!/usr/bin/env bash
# EC02 checks. Usage: drivers/nvme/check.sh [--no-qemu] [out-dir]   (from anywhere)
# Host: fmt, clippy (host and guest target), host tests against the model controller, the
# trust-completion negative control (must fail the rejection tests), guest build, W+X check.
# QEMU (default): six cases in check.py on QEMU virt-8.2 with -device nvme.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, clippy, rustfmt, readelf, python3,
# qemu-system-aarch64 listing virt-8.2; fsck.fat (dosfstools) is used when present.
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU_RUN=1
if [ "${1:-}" = "--no-qemu" ]; then QEMU_RUN=0; shift; fi
OUT=${1:-build/ec02-evidence}
T=aarch64-unknown-none-softfloat
M=drivers/nvme/Cargo.toml
F="--offline --locked"
mkdir -p "$OUT"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== clippy"
cargo clippy $F --manifest-path $M --all-targets --target-dir build/ec02-host -- -D warnings
cargo clippy $F --manifest-path $M --release --target $T --target-dir build/ec02 -- -D warnings
echo "== host tests"
cargo test $F --manifest-path $M --target-dir build/ec02-host
echo "== negative control: trust-completion must fail the wrong-id and stale-phase tests"
if cargo test $F --manifest-path $M --target-dir build/ec02-host --features trust-completion \
    > "$OUT/neg-trust-completion.log" 2>&1; then
    echo "CHECK FAIL: rejection tests pass without the command id and phase checks"; exit 1
fi
for t in completion_with_wrong_command_id_is_rejected completion_with_stale_phase_is_rejected \
         completion_with_wrong_queue_id_is_rejected; do
    grep -q "^test $t ... FAILED" "$OUT/neg-trust-completion.log" \
        || { echo "CHECK FAIL: $t did not fail under trust-completion"; exit 1; }
done
grep -q "^test short_read_is_an_error_not_data ... ok" "$OUT/neg-trust-completion.log" \
    || { echo "CHECK FAIL: unrelated test broke under trust-completion"; exit 1; }
grep -E "^test .* FAILED$" "$OUT/neg-trust-completion.log"
echo "negative control failed as required"
echo "== guest build"
cargo build $F --manifest-path $M --release --target $T --target-dir build/ec02
C=build/ec02/$T/release/tirol-nvme
readelf -h -l -W "$C" > "$OUT/readelf.txt"
if readelf -l -W "$C" | awk '$1=="LOAD" && $(NF-1) ~ /W/ && $(NF-1) ~ /E/' | grep -q .; then
    echo "CHECK FAIL: W+X load segment"; exit 1
fi

if [ $QEMU_RUN = 1 ]; then
    echo "== QEMU cases"
    python3 -I drivers/nvme/check.py "$C" --out "$OUT"
fi
echo "CHECK PASS"
