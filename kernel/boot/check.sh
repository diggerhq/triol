#!/bin/sh
# A01 checks. Run from the repository root: sh kernel/boot/check.sh [out-dir]
# Host tests, two extra guest builds, QEMU cases, readelf and device map evidence.
set -eu
OUT=${1:-build/a01-evidence}
T=aarch64-unknown-none-softfloat
M=kernel/boot/Cargo.toml
mkdir -p "$OUT"
cargo fmt --manifest-path $M -- --check
cargo test --offline --locked --manifest-path $M --lib --target-dir build/kernel
python3 -I kernel/boot/test_check.py -v
cargo build --offline --locked --manifest-path $M --target $T --target-dir build/a01-layout --features layout-record
cargo build --offline --locked --manifest-path $M --target $T --target-dir build/a01-panic --features force-panic,layout-record
L=build/a01-layout/$T/debug/tirol-boot
P=build/a01-panic/$T/debug/tirol-boot
readelf -h -l -S -W "$L" > "$OUT/readelf-layout.txt"
readelf -s -W "$L" | grep -E ' __(kernel_start|kernel_end|bss_start|bss_end|stack_bottom|stack_top)$' > "$OUT/symbols-layout.txt"
# Device map: the DTB QEMU generates for the same board, CPU and RAM size.
for ram in 256 512; do
    ${QEMU:-qemu-system-aarch64} -machine "${TIROL_MACHINE:-virt-8.2},gic-version=3,virtualization=off,secure=off,dumpdtb=$OUT/virt-$ram.dtb" \
        -accel tcg -cpu max -smp 1 -m ${ram}M -display none -nic none >/dev/null 2>&1 || true
    if command -v dtc >/dev/null; then dtc -q -I dtb -O dts "$OUT/virt-$ram.dtb" > "$OUT/virt-$ram.dts"; fi
done
python3 -I kernel/boot/check.py "$L" "$P" --out "$OUT"
