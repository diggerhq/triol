#!/usr/bin/env bash
# F10 checks. Usage: drivers/network/check.sh [--qemu] [out-dir]   (from anywhere)
# Host: fmt, clippy (host and guest target), host tests (policy, loopback, wire, segment,
# DNS, virtio-net against a fake device, fixtures on an in-memory hub, loopback sleepers on
# F03's scheduler), checker self-test,
# guest builds (pass and leak-policy), readelf W+X check.
# --qemu: the QEMU run (check.py), then the leak-policy negative control, which the guest
# and the host-side capture check must both catch.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, clippy, rustfmt, readelf, python3,
# and for --qemu qemu-system-aarch64 >= 8.2 listing virt-8.2.
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU_RUN=0
if [ "${1:-}" = "--qemu" ]; then QEMU_RUN=1; shift; fi
OUT=${1:-build/f10-evidence}
T=aarch64-unknown-none-softfloat
M=drivers/network/Cargo.toml
F="--offline --locked"
mkdir -p "$OUT"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== clippy"
cargo clippy $F --manifest-path $M --all-targets --features fixtures --target-dir build/f10-host -- -D warnings
cargo clippy $F --manifest-path $M --release --target $T --features fixtures --target-dir build/f10 -- -D warnings
echo "== host tests"
cargo test $F --manifest-path $M --features fixtures --target-dir build/f10-host
echo "== checker self-test"
python3 -I drivers/network/check.py --self-test
echo "== guest builds"
cargo build $F --manifest-path $M --release --target $T --features fixtures --target-dir build/f10
cargo build $F --manifest-path $M --release --target $T --features fixtures,leak-policy --target-dir build/f10-leak
C=build/f10/$T/release/tirol-network
readelf -h -l -W "$C" > "$OUT/readelf.txt"
if readelf -l -W "$C" | awk '$1=="LOAD" && $(NF-1) ~ /W/ && $(NF-1) ~ /E/' | grep -q .; then
    echo "CHECK FAIL: W+X load segment"; exit 1
fi

if [ $QEMU_RUN = 1 ]; then
    echo "== QEMU run"
    python3 -I drivers/network/check.py "$C" --out "$OUT"
    echo "== negative control: leak-policy must be caught"
    python3 -I drivers/network/check.py build/f10-leak/$T/release/tirol-network \
        --out "$OUT/neg-leak-policy" --expect-leak | tee "$OUT/neg-leak-policy.log"
    echo "negative control caught as required"
fi
echo "CHECK PASS"
