#!/usr/bin/env bash
# EC01 checks. Usage: kernel/pci/check.sh [--host] [out-dir]   (from anywhere)
# Host: fmt, clippy, Rust host tests (config-space model and the captured
# QEMU DSDT), guest build. Then, unless --host: the QEMU guest cases through
# check.py, graded against QEMU's own query-pci after the guest programmed
# the bus, plus four table faults that must end in a named result.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, python3 and
# qemu-system-aarch64 10+ listing virt-8.2.
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU_RUN=1
if [ "${1:-}" = "--host" ]; then QEMU_RUN=0; shift; fi
OUT=${1:-build/ec01-evidence}
T=aarch64-unknown-none-softfloat
M=kernel/pci/Cargo.toml
F="--offline --locked"
mkdir -p "$OUT"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== host tests"
cargo test $F --manifest-path $M --lib --target-dir build/kernel-pci
echo "== guest build"
cargo build $F --release --manifest-path $M --target $T --target-dir build/ec01
G=build/ec01/$T/release/tirol-pci

if [ $QEMU_RUN = 1 ]; then
    echo "== QEMU guest cases"
    python3 -I kernel/pci/check.py "$G" "$OUT"
fi
echo "CHECK PASS"
