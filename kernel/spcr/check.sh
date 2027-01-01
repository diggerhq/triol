#!/usr/bin/env bash
# AZ04 checks. Usage: kernel/spcr/check.sh [--qemu] [out-dir]   (from anywhere)
# Host: fmt, Rust host tests, checker self-tests, guest build.
# --qemu: the eight QEMU cases in check.py (3 positive, 5 negative).
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, python3 and, for
# --qemu, qemu-system-aarch64 >= 8.2 (virt-8.2 with ACPI over fw_cfg).
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU_RUN=0
if [ "${1:-}" = "--qemu" ]; then QEMU_RUN=1; shift; fi
OUT=${1:-build/az04-evidence}
T=aarch64-unknown-none-softfloat
M=kernel/spcr/Cargo.toml
F="--offline --locked"
mkdir -p "$OUT"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== host tests"
cargo test $F --manifest-path $M --lib --target-dir build/spcr-host
python3 -I kernel/spcr/test_check.py -v
echo "== guest build"
cargo build $F --manifest-path $M --target $T --target-dir build/spcr
ELF=build/spcr/$T/debug/tirol-spcr-probe
sha256sum "$ELF" > "$OUT/probe.sha256"

if [ $QEMU_RUN = 1 ]; then
    echo "== QEMU cases"
    python3 -I kernel/spcr/check.py "$ELF" --out "$OUT"
fi
echo "CHECK PASS"
