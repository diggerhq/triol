#!/usr/bin/env bash
# A01 checks. Usage: kernel/boot/check.sh [--qemu] [out-dir]   (from anywhere)
# Host: fmt, Rust host tests, checker tests, the two guest builds, readelf evidence.
# --qemu: device map and the six QEMU guest cases through check.py.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, readelf, python3 and,
# for --qemu, qemu-system-aarch64 10 listing virt-8.2 (dtc optional).
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU_RUN=0
if [ "${1:-}" = "--qemu" ]; then QEMU_RUN=1; shift; fi
OUT=${1:-build/a01-evidence}
T=aarch64-unknown-none-softfloat
M=kernel/boot/Cargo.toml
F="--offline --locked"
mkdir -p "$OUT"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== host tests"
cargo test $F --manifest-path $M --lib --target-dir build/kernel
python3 -I kernel/boot/test_check.py -v
echo "== guest builds"
cargo build $F --manifest-path $M --target $T --target-dir build/a01-layout --features layout-record
cargo build $F --manifest-path $M --target $T --target-dir build/a01-panic --features force-panic,layout-record
L=build/a01-layout/$T/debug/tirol-boot
P=build/a01-panic/$T/debug/tirol-boot
readelf -h -l -S -W "$L" > "$OUT/readelf-layout.txt"
readelf -s -W "$L" | grep -E ' __(kernel_start|kernel_end|bss_start|bss_end|stack_bottom|stack_top)$' > "$OUT/symbols-layout.txt"
[ "$(wc -l < "$OUT/symbols-layout.txt")" -eq 6 ] || { echo "CHECK FAIL: linker symbols missing"; exit 1; }

if [ $QEMU_RUN = 1 ]; then
    echo "== device map"
    # The DTB QEMU generates for the same board, CPU and RAM size.
    for ram in 256 512; do
        ${QEMU:-qemu-system-aarch64} -machine "${TIROL_MACHINE:-virt-8.2},gic-version=3,virtualization=off,secure=off,dumpdtb=$OUT/virt-$ram.dtb" \
            -accel tcg -cpu max -smp 1 -m ${ram}M -display none -nic none -no-reboot >/dev/null 2>&1 || true
        [ -s "$OUT/virt-$ram.dtb" ] || { echo "CHECK FAIL: QEMU wrote no DTB for $ram MiB"; exit 1; }
        if command -v dtc >/dev/null; then dtc -q -I dtb -O dts "$OUT/virt-$ram.dtb" > "$OUT/virt-$ram.dts"; fi
    done
    echo "== QEMU guest cases"
    python3 -I kernel/boot/check.py "$L" "$P" --out "$OUT"
fi
echo "CHECK PASS"
