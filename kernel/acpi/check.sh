#!/usr/bin/env bash
# AZ03 checks. Usage: kernel/acpi/check.sh [--qemu] [out-dir]   (from anywhere)
# Host: fmt, Rust host tests (synthetic tables and the captured QEMU vector),
# checker tests, host report over the vector, guest build.
# --qemu: six QEMU guest cases through check.py, graded against QEMU's own DTB.
# Needs rustup 1.90.0 with aarch64-unknown-none-softfloat, python3 and, for
# --qemu, qemu-system-aarch64 10+ listing virt-8.2. iasl (acpica-tools) is
# optional: when present, its DSDT device count must match the AML walk.
set -euo pipefail
cd "$(dirname "$0")/../.."
QEMU_RUN=0
if [ "${1:-}" = "--qemu" ]; then QEMU_RUN=1; shift; fi
OUT=${1:-build/az03-evidence}
T=aarch64-unknown-none-softfloat
M=kernel/acpi/Cargo.toml
F="--offline --locked"
mkdir -p "$OUT"

echo "== fmt"
cargo fmt --manifest-path $M -- --check
echo "== host tests"
cargo test $F --manifest-path $M --lib --target-dir build/kernel
python3 -I kernel/acpi/test_check.py -v
echo "== host report over the QEMU vector"
cargo build $F --manifest-path $M --features std --example report --target-dir build/kernel
R=build/kernel/debug/examples/report
"$R" kernel/acpi/vectors/qemu-virt-8.2.acpidump.txt > "$OUT/report-qemu-vector.txt"
grep -qx 'TIROL ACPI GIC v=3 gicd=0x8000000 gicr=0x80a0000 gicr_len=0xf60000 gicr_ranges=1 its=1 cpus=1' "$OUT/report-qemu-vector.txt" \
    || { echo "CHECK FAIL: host report over the vector"; exit 1; }
# Negative control: one flipped byte in the MADT must be refused by name.
python3 -I - kernel/acpi/vectors/qemu-virt-8.2.acpidump.txt "$OUT/damaged.acpidump.txt" <<'PY'
import sys
lines, out, in_apic = open(sys.argv[1]).read().splitlines(), [], False
for l in lines:
    if l.startswith("APIC @"):
        in_apic = True
    elif in_apic and l.strip().startswith("0030:"):
        in_apic = False
        head, hexes = l.split(": ", 1)
        b = hexes.split()
        b[0] = f"{int(b[0], 16) ^ 1:02X}"
        l = head + ": " + " ".join(b)
    out.append(l)
open(sys.argv[2], "w").write("\n".join(out) + "\n")
PY
set +e
"$R" "$OUT/damaged.acpidump.txt" > "$OUT/report-damaged.txt"; rc=$?
set -e
[ $rc = 1 ] && grep -q '^TIROL ACPI FAIL ACPI_CHECKSUM APIC ' "$OUT/report-damaged.txt" \
    || { echo "CHECK FAIL: damaged MADT not refused (rc=$rc)"; exit 1; }
echo "== guest build"
cargo build $F --manifest-path $M --target $T --target-dir build/az03
G=build/az03/$T/debug/tirol-acpi

if [ $QEMU_RUN = 1 ]; then
    echo "== QEMU guest cases"
    python3 -I kernel/acpi/check.py "$G" --out "$OUT" --report "$R"
fi
echo "CHECK PASS"
